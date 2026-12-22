#!/usr/bin/env python3
"""
ham-cats Downstream Benchmark Harness (Gates R, P, and M).

Runs unmodified `ham-cats` 0.3.1 against 4 `[patch.crates-io]` variants of `labrador-ldpc` 1.2.1:
  - stock:    unmodified `labrador-ldpc` 1.2.1 (`--release`)
  - rattle:   proved 0-axiom Rattle AVX2 kernels (`liblabrador_ldpc_rattle.so`, runtime AVX2 dispatch)
  - backport: safe pure-Rust Bucket-A backport (zero Rattle dep, zero `unsafe`)
  - profile:  stock + nanosecond kernel timers for Gate P Amdahl share `f`

Uses 3 persistent process-isolated workers pinned to CPU 0 (`taskset -c 0`),
warmed once and interleaved in seeded-shuffled order across rounds, with Linux
user-space `perf_event_open` hardware PMU counters (`cycles`, `instructions`)
and 10,000-resample bootstrap 95% CIs.
"""

import argparse
import hashlib
import json
import os
import platform
import random
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

GATE_R_WORKLOADS = [
    {"id": "gate_r_encode_tm2048",    "label": "TM2048 encode (200 cw)",      "op": "encode"},
    {"id": "gate_r_encode_tm8192",    "label": "TM8192 encode (50 cw)",       "op": "encode"},
    {"id": "gate_r_decode_bf_tm2048", "label": "TM2048 decode_bf (100 cw)",   "op": "decode_bf"},
    {"id": "gate_r_decode_bf_tm8192", "label": "TM8192 decode_bf (50 cw)",    "op": "decode_bf"},
    {"id": "gate_r_decode_ms_tm2048", "label": "TM2048 decode_ms i16 (50 cw)","op": "decode_ms"},
    {"id": "gate_r_decode_ms_tm8192", "label": "TM8192 decode_ms i16 (20 cw)","op": "decode_ms"},
]

GATE_M_WORKLOADS = [
    {
        "id": "cats_encode_large",
        "label": "Packet::fully_encode (32 x ~1.6 KB)",
        "gate_r_ref": "gate_r_encode_tm8192",
        "is_control": False,
    },
    {
        "id": "cats_decode_hard_noisy",
        "label": "Packet::fully_decode hard BF (32 x ~1.6 KB)",
        "gate_r_ref": "gate_r_decode_bf_tm8192",
        "is_control": False,
    },
    {
        "id": "cats_decode_soft_i16_noisy",
        "label": "Packet::fully_decode_soft i16 (32 x ~1.6 KB)",
        "gate_r_ref": "gate_r_decode_ms_tm8192",
        "is_control": False,
    },
    {
        "id": "cats_roundtrip_mixed_soft",
        "label": "Mixed TX+RX soft i16 (32 pkts, all 5 codes)",
        "gate_r_ref": "mixed",
        "is_control": False,
    },
    {
        "id": "cats_semi_crc_only",
        "label": "Control: semi_encode + semi_decode (CRC only)",
        "gate_r_ref": None,
        "is_control": True,
    },
]


class Worker:
    def __init__(self, arm: str, bin_path: Path, cpu: int):
        self.arm = arm
        self.bin_path = bin_path
        cmd = ["taskset", "-c", str(cpu), str(bin_path)]
        self.proc = subprocess.Popen(
            cmd,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            bufsize=1,
        )
        info = self.cmd("INFO")
        assert info["arm"] == arm, f"Expected arm {arm}, got {info}"
        self.pid = info["pid"]
        self.mapped_rattle = self._check_maps()

    def _check_maps(self):
        maps_path = Path(f"/proc/{self.pid}/maps")
        if not maps_path.exists():
            return []
        libs = sorted(
            {
                line.strip().split()[-1]
                for line in maps_path.read_text().splitlines()
                if "liblabrador_ldpc_rattle.so" in line
            }
        )
        if self.arm == "rattle":
            assert len(libs) >= 1, f"rattle worker missing liblabrador_ldpc_rattle.so in /proc/{self.pid}/maps"
        else:
            assert len(libs) == 0, f"{self.arm} worker unexpectedly mapped {libs}"
        return libs

    def cmd(self, line: str) -> dict:
        assert self.proc.stdin is not None and self.proc.stdout is not None
        self.proc.stdin.write(line + "\n")
        self.proc.stdin.flush()
        resp = self.proc.stdout.readline()
        if not resp:
            err = self.proc.stderr.read() if self.proc.stderr else ""
            raise RuntimeError(f"Worker {self.arm} exited prematurely on '{line}': {err}")
        return json.loads(resp)

    def close(self):
        if self.proc.poll() is None:
            try:
                self.proc.stdin.write("QUIT\n")
                self.proc.stdin.flush()
            except Exception:
                pass
            self.proc.wait(timeout=5)


def bootstrap_ratio_ci(base_samples, arm_samples, n_resamples=10000, seed=20261221):
    rng = random.Random(seed)
    n_b = len(base_samples)
    n_a = len(arm_samples)
    ratios = []
    for _ in range(n_resamples):
        mb = statistics.median(base_samples[rng.randrange(n_b)] for _ in range(n_b))
        ma = statistics.median(arm_samples[rng.randrange(n_a)] for _ in range(n_a))
        ratios.append(mb / ma)
    ratios.sort()
    lo = ratios[int(0.025 * n_resamples)]
    hi = ratios[int(0.975 * n_resamples)]
    return [round(lo, 4), round(hi, 4)]


def summarize_samples(samples):
    times_ms = [s["elapsed_ns"] / 1e6 for s in samples]
    med_ms = statistics.median(times_ms)
    cycs = [s["cycles"] for s in samples if s["cycles"] is not None]
    inss = [s["instructions"] for s in samples if s["instructions"] is not None]
    med_cyc = int(statistics.median(cycs)) if cycs else None
    med_ins = int(statistics.median(inss)) if inss else None
    ipc = round(med_ins / med_cyc, 3) if (med_cyc and med_ins) else None
    packets = samples[0]["packets"]
    payload_bytes = samples[0]["payload_bytes"]
    pkt_per_s = packets / (med_ms / 1e3)
    mb_per_s = (payload_bytes / 1e6) / (med_ms / 1e3)
    return {
        "median_ms": round(med_ms, 4),
        "min_ms": round(min(times_ms), 4),
        "max_ms": round(max(times_ms), 4),
        "samples_ms": [round(t, 4) for t in times_ms],
        "packets": packets,
        "payload_bytes": payload_bytes,
        "packets_per_s": round(pkt_per_s, 1),
        "payload_mb_per_s": round(mb_per_s, 2),
        "median_cycles": med_cyc,
        "median_instructions": med_ins,
        "ipc": ipc,
        "checksum": samples[0]["checksum"],
    }


def get_host_info():
    cpu_model = "unknown"
    try:
        for line in Path("/proc/cpuinfo").read_text().splitlines():
            if line.startswith("model name"):
                cpu_model = line.split(":", 1)[1].strip()
                break
    except Exception:
        pass
    governor = "unknown"
    try:
        governor = Path("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor").read_text().strip()
    except Exception:
        pass
    rustc = subprocess.check_output(["rustc", "--version"], text=True).strip()
    return {
        "cpu_model": cpu_model,
        "governor": governor,
        "kernel": platform.release(),
        "rustc": rustc,
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--rounds", type=int, default=15)
    ap.add_argument("--warmup", type=int, default=2)
    ap.add_argument("--cpu", type=int, default=0)
    ap.add_argument("--seed", type=int, default=20261221)
    ap.add_argument("--out", type=Path, required=True)
    args = ap.parse_args()

    demo_dir = Path(__file__).resolve().parent
    work = demo_dir / "work"
    bin_dir = work / "bin"

    arms = ["stock", "rattle", "backport"]
    workers = {arm: Worker(arm, bin_dir / f"bench_{arm}", args.cpu) for arm in arms}
    prof_worker = Worker("profile", bin_dir / "bench_profile", args.cpu)

    try:
        all_workloads = [w["id"] for w in GATE_R_WORKLOADS + GATE_M_WORKLOADS]

        # -------------------------------------------------------------------
        # 1. Exact Regime A byte-for-byte parity across all arms
        # -------------------------------------------------------------------
        print("=== Verifying exact Regime A byte-for-byte parity ===")
        parity_report = {}
        with tempfile.TemporaryDirectory() as td:
            td_path = Path(td)
            for wl in all_workloads:
                dumps = {}
                metas = {}
                for arm in arms:
                    out_f = td_path / f"{wl}_{arm}.bin"
                    metas[arm] = workers[arm].cmd(f"PARITY {wl} {out_f}")
                    dumps[arm] = out_f.read_bytes()

                stock_b = dumps["stock"]
                stock_sha = hashlib.sha256(stock_b).hexdigest()
                diff_rattle = sum(a != b for a, b in zip(stock_b, dumps["rattle"])) + abs(len(stock_b) - len(dumps["rattle"]))
                diff_backport = sum(a != b for a, b in zip(stock_b, dumps["backport"])) + abs(len(stock_b) - len(dumps["backport"]))
                assert diff_rattle == 0, f"Parity mismatch (rattle) on {wl}: {diff_rattle} diff bytes"
                assert diff_backport == 0, f"Parity mismatch (backport) on {wl}: {diff_backport} diff bytes"
                parity_report[wl] = {
                    "bytes": len(stock_b),
                    "sha256": stock_sha,
                    "checksum": metas["stock"]["checksum"],
                    "diff_bytes_rattle": diff_rattle,
                    "diff_bytes_backport": diff_backport,
                }
                print(f"  [OK] {wl:28s}: {len(stock_b):8d} B, 0 diff bytes (sha256 {stock_sha[:12]}...)")

        # -------------------------------------------------------------------
        # 2. Gate R: Direct labrador-ldpc API benchmark (interleaved)
        # -------------------------------------------------------------------
        print(f"\n=== Gate R: Direct labrador-ldpc API ({args.rounds} interleaved rounds, CPU {args.cpu}) ===")
        rng = random.Random(args.seed)
        gate_r_results = {}
        for w in GATE_R_WORKLOADS:
            wl = w["id"]
            for _ in range(args.warmup):
                for arm in arms:
                    workers[arm].cmd(f"RUN {wl}")

            samples = {arm: [] for arm in arms}
            for _ in range(args.rounds):
                order = list(arms)
                rng.shuffle(order)
                for arm in order:
                    samples[arm].append(workers[arm].cmd(f"RUN {wl}"))

            stock_sum = summarize_samples(samples["stock"])
            rattle_sum = summarize_samples(samples["rattle"])
            backport_sum = summarize_samples(samples["backport"])
            rattle_sp = stock_sum["median_ms"] / rattle_sum["median_ms"]
            backport_sp = stock_sum["median_ms"] / backport_sum["median_ms"]
            rattle_ci = bootstrap_ratio_ci(stock_sum["samples_ms"], rattle_sum["samples_ms"], seed=args.seed)
            backport_ci = bootstrap_ratio_ci(stock_sum["samples_ms"], backport_sum["samples_ms"], seed=args.seed + 1)

            gate_r_results[wl] = {
                "label": w["label"],
                "op": w["op"],
                "stock": stock_sum,
                "rattle": rattle_sum,
                "backport": backport_sum,
                "speedup_rattle": round(rattle_sp, 3),
                "speedup_rattle_ci95": rattle_ci,
                "speedup_backport": round(backport_sp, 3),
                "speedup_backport_ci95": backport_ci,
            }
            print(
                f"  {wl:26s} | stock {stock_sum['median_ms']:7.3f} ms | "
                f"rattle {rattle_sum['median_ms']:6.3f} ms ({rattle_sp:5.2f}x {rattle_ci}) | "
                f"backport {backport_sum['median_ms']:6.3f} ms ({backport_sp:5.2f}x {backport_ci})"
            )

        # -------------------------------------------------------------------
        # 3. Gate P: Profiled kernel share f + Amdahl prediction
        # -------------------------------------------------------------------
        print(f"\n=== Gate P: Profiled kernel share f & Amdahl prediction (CPU {args.cpu}) ===")
        gate_p_results = {}
        for w in GATE_M_WORKLOADS:
            wl = w["id"]
            for _ in range(2):
                prof_worker.cmd(f"PROFILE {wl}")
            profs = [prof_worker.cmd(f"PROFILE {wl}") for _ in range(5)]
            med_tot = statistics.median(p["elapsed_ns"] for p in profs)
            med_enc = statistics.median(p["encode_ns"] for p in profs)
            med_bf = statistics.median(p["bf_ns"] for p in profs)
            med_ms = statistics.median(p["ms_ns"] for p in profs)
            med_kern = med_enc + med_bf + med_ms
            f_total = min(1.0, med_kern / med_tot) if med_tot > 0 else 0.0
            f_enc = min(1.0, med_enc / med_tot) if med_tot > 0 else 0.0
            f_bf = min(1.0, med_bf / med_tot) if med_tot > 0 else 0.0
            f_ms = min(1.0, med_ms / med_tot) if med_tot > 0 else 0.0

            if w["is_control"]:
                pred_rattle = 1.0
                pred_backport = 1.0
            elif w["gate_r_ref"] == "mixed":
                # Multi-kernel Amdahl using observed encode and decode_ms fractions
                s_enc_r = gate_r_results["gate_r_encode_tm8192"]["speedup_rattle"]
                s_ms_r = gate_r_results["gate_r_decode_ms_tm8192"]["speedup_rattle"]
                s_enc_b = gate_r_results["gate_r_encode_tm8192"]["speedup_backport"]
                s_ms_b = gate_r_results["gate_r_decode_ms_tm8192"]["speedup_backport"]
                f_other = max(0.0, 1.0 - f_enc - f_ms)
                pred_rattle = 1.0 / (f_other + f_enc / s_enc_r + f_ms / s_ms_r)
                pred_backport = 1.0 / (f_other + f_enc / s_enc_b + f_ms / s_ms_b)
            else:
                ref = gate_r_results[w["gate_r_ref"]]
                pred_rattle = 1.0 / ((1.0 - f_total) + f_total / ref["speedup_rattle"])
                pred_backport = 1.0 / ((1.0 - f_total) + f_total / ref["speedup_backport"])

            gate_p_results[wl] = {
                "elapsed_ns": int(med_tot),
                "encode_ns": int(med_enc),
                "encode_calls": profs[0]["encode_calls"],
                "bf_ns": int(med_bf),
                "bf_calls": profs[0]["bf_calls"],
                "ms_ns": int(med_ms),
                "ms_calls": profs[0]["ms_calls"],
                "f_total": round(f_total, 4),
                "f_encode": round(f_enc, 4),
                "f_bf": round(f_bf, 4),
                "f_ms": round(f_ms, 4),
                "amdahl_pred_rattle": round(pred_rattle, 3),
                "amdahl_pred_backport": round(pred_backport, 3),
            }
            print(
                f"  {wl:28s} | f={f_total*100:5.1f}% (enc {f_enc*100:4.1f}%, bf {f_bf*100:4.1f}%, ms {f_ms*100:4.1f}%) | "
                f"pred rattle={pred_rattle:5.2f}x, backport={pred_backport:5.2f}x"
            )

        # -------------------------------------------------------------------
        # 4. Gate M: End-to-End Unmodified ham-cats API (interleaved)
        # -------------------------------------------------------------------
        print(f"\n=== Gate M: End-to-End Unmodified ham-cats ({args.rounds} interleaved rounds, CPU {args.cpu}) ===")
        gate_m_results = {}
        for w in GATE_M_WORKLOADS:
            wl = w["id"]
            for _ in range(args.warmup):
                for arm in arms:
                    workers[arm].cmd(f"RUN {wl}")

            samples = {arm: [] for arm in arms}
            for _ in range(args.rounds):
                order = list(arms)
                rng.shuffle(order)
                for arm in order:
                    samples[arm].append(workers[arm].cmd(f"RUN {wl}"))

            stock_sum = summarize_samples(samples["stock"])
            rattle_sum = summarize_samples(samples["rattle"])
            backport_sum = summarize_samples(samples["backport"])
            rattle_sp = stock_sum["median_ms"] / rattle_sum["median_ms"]
            backport_sp = stock_sum["median_ms"] / backport_sum["median_ms"]
            rattle_ci = bootstrap_ratio_ci(stock_sum["samples_ms"], rattle_sum["samples_ms"], seed=args.seed)
            backport_ci = bootstrap_ratio_ci(stock_sum["samples_ms"], backport_sum["samples_ms"], seed=args.seed + 1)
            insn_ratio_rattle = (
                round(stock_sum["median_instructions"] / rattle_sum["median_instructions"], 2)
                if (stock_sum["median_instructions"] and rattle_sum["median_instructions"])
                else None
            )

            gate_m_results[wl] = {
                "label": w["label"],
                "is_control": w["is_control"],
                "stock": stock_sum,
                "rattle": rattle_sum,
                "backport": backport_sum,
                "speedup_rattle": round(rattle_sp, 3),
                "speedup_rattle_ci95": rattle_ci,
                "speedup_backport": round(backport_sp, 3),
                "speedup_backport_ci95": backport_ci,
                "insn_reduction_rattle": insn_ratio_rattle,
                "amdahl_pred_rattle": gate_p_results[wl]["amdahl_pred_rattle"],
                "amdahl_pred_backport": gate_p_results[wl]["amdahl_pred_backport"],
            }
            print(
                f"  {wl:28s} | stock {stock_sum['median_ms']:7.3f} ms ({stock_sum['packets_per_s']:7.1f} pkt/s) | "
                f"rattle {rattle_sum['median_ms']:6.3f} ms ({rattle_sp:5.2f}x {rattle_ci}, {rattle_sum['packets_per_s']:8.1f} pkt/s) | "
                f"backport {backport_sum['median_ms']:6.3f} ms ({backport_sp:5.2f}x {backport_ci})"
            )

        out_doc = {
            "demo": "labrador_ldpc -> ham-cats",
            "ham_cats_version": "0.3.1",
            "ham_cats_crate_sha256": "b5d86250c2bcf4f60005aee361b4959f60684abcd6fb5cfe0912469c22094f32",
            "labrador_ldpc_version": "1.2.1",
            "host": get_host_info(),
            "protocol": {
                "rounds": args.rounds,
                "warmup": args.warmup,
                "cpu": args.cpu,
                "seed": args.seed,
                "bootstrap_resamples": 10000,
                "interleaved": True,
            },
            "provenance": {
                arm: {
                    "mapped_rattle_libs": workers[arm].mapped_rattle,
                    "cargo_tree": (work / f"cargo_tree_{arm}.txt").read_text().strip(),
                }
                for arm in arms
            },
            "parity": parity_report,
            "gate_r": gate_r_results,
            "gate_p": gate_p_results,
            "gate_m": gate_m_results,
        }
        args.out.write_text(json.dumps(out_doc, indent=2) + "\n")
        print(f"\nWrote {args.out}")

    finally:
        for w in workers.values():
            w.close()
        prof_worker.close()


if __name__ == "__main__":
    main()
