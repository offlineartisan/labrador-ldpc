# Downstream Demo: `labrador_ldpc` → `ham-cats`

**Headline:** Swapping only `labrador-ldpc` (`1.2.1`) via `[patch.crates-io]` inside unmodified [`ham-cats`](https://crates.io/crates/ham-cats) (`0.3.1`, the CATS amateur radio packet protocol) accelerates end-to-end packet processing by **`14.67×` on noisy `i16` soft-decision decoding**, **`8.84×` on mixed TX+RX soft roundtrip across all 5 CATS LDPC codes**, **`6.82×` on noisy hard-decision bit-flipping decoding**, and **`2.75×` on over-the-air packet encoding** using our formally proved 0-axiom Rattle AVX2 kernels (**`3.10×` / `3.03×` / `5.98×` / `2.61×`** via the zero-Rattle, zero-`unsafe` pure-Rust Bucket-A backport) — with **exact Regime A (`0` differing bytes)** parity against stock `--release` `labrador-ldpc` and **`51/51` `ham-cats` tests + `12/12` `labrador-ldpc` tests passing on every arm**.

## 1. Injection, Code Coverage & Isolation

`ham-cats` `0.3.1` (`sha256: b5d86250c2bcf4f6...`, fetched from crates.io since `https://gitlab.scd31.com/cats/ham_cats` requires authentication) calls `labrador-ldpc` `1.2.1` in `src/ldpc.rs` across **five** CCSDS codes (`TM8192`, `TM2048`, `TC512`, `TC256`, `TC128`) via three hot entry points:
- `LDPCCode::encode(&mut [u8])` (`EncodeInto for u8`) in `Packet::fully_encode`
- `LDPCCode::decode_bf` (`maxiters = 16`) in `Packet::fully_decode`
- `LDPCCode::decode_ms<T: DecodeFrom>` (`maxiters = 16`) in `Packet::fully_decode_soft`

All five codes are 100% covered by our proved `liblabrador_ldpc_rattle.so` (`0` axioms, `0` `ud2` in hot kernels, `2,530` `%ymm`) and our pure-Rust Bucket-A backport. Zero lines of `ham-cats` were modified, and `dsp_flow/labrador_ldpc/upstream/` remains untouched. All four arms compile the identical `ham-cats` `0.3.1` crate with `--release` and swap only `[patch.crates-io] labrador-ldpc`:

| Arm | `labrador-ldpc` Implementation | Replaced Methods | Dispatch & Safety |
|---|---|---|---|
| **Arm A (Stock)** | Unmodified `labrador-ldpc` `1.2.1` (`--release`) | None | Stock scalar Rust |
| **Arm B1 (Rattle Opt)** | `adapter_rattle.rs` → proved `liblabrador_ldpc_rattle.so` | `encode` (`u8`), `decode_bf`, `decode_ms` (`i16`) | `is_x86_feature_detected!("avx2")` + stock fallback |
| **Arm B2 (Backport)** | `adapter_backport.rs` (pure-Rust Bucket A, zero Rattle dep) | `encode` (`u8`), `decode_bf`, `decode_ms` (`i16`) | 100% safe Rust (`0` `unsafe`), `OnceLock` run graph |
| **Arm P (Profile)** | `adapter_profile.rs` (stock + nanosecond timers) | None (timing wrapper only) | Stock scalar Rust |

Every worker process verifies `/proc/<pid>/maps` (confirming `liblabrador_ldpc_rattle.so` is mapped **only** in Arm B1) and saves `cargo tree -i labrador-ldpc` provenance in `work/cargo_tree_<arm>.txt`.

## 2. Correctness & Parity

- **`labrador-ldpc` upstream test suite (`cargo test --release`):** **`12 passed, 0 failed`** (`10` unit + `2` doc-tests) on **Stock**, **Rattle Opt**, **Backport**, and **Profile**.
- **Unmodified `ham-cats` test suite (`cargo test --release`):** **`51 passed, 0 failed`** on **Stock**, **Rattle Opt**, **Backport**, and **Profile**.
- **Exact Regime A parity (Stock vs Rattle Opt vs Backport):** Across all 6 Gate R and all 5 Gate M workloads (total `839,552` bytes dumped across encoded frames, decoded packets, and iteration counts): **`diff_bytes = 0`** on every workload for both Rattle Opt and Backport.
- **Untouched control (`cats_semi_crc_only`):** CRC-16/X.25 + whisker parsing/UTF-8 validation (`0` LDPC calls) measures **`1.00×`** (`[1.00..1.00]`) with identical instruction counts (`188.90M`).

## 3. Benchmark Results (Gates R, P, and M)

**Host:** AMD Ryzen 9 7900X3D (governor: `performance`), Linux `7.3.6-11-omarchy`, `rustc 1.100.1 (20ddd0171 2026-11-25)`.  
**Protocol:** 3 persistent process-isolated workers (`bench_stock`, `bench_rattle`, `bench_backport`), pinned to CPU 0 (`taskset -c 0`), 2 warmups + 15 seeded-shuffled interleaved rounds (`seed=20261221`). Bootstrap 95% CIs (`10,000` resamples). Hardware counters via Linux user-space `perf_event_open` (`cycles`, `instructions`, `exclude_kernel=1`, `exclude_hv=1`).

### Gate R (Direct `labrador-ldpc` API vs Stock `--release`, CPU 0)

| Workload | Stock Median (ms) | Rattle Opt Median (95% CI) | Backport Median (95% CI) |
|---|---:|---:|---:|
| `gate_r_encode_tm2048` (200 cw) | 7.567 | **1.330 ms · 5.69×** `[5.60..5.73]` | **1.555 ms · 4.87×** `[4.81..4.92]` |
| `gate_r_encode_tm8192` (50 cw) | 24.794 | **2.570 ms · 9.65×** `[9.41..10.52]` | **3.143 ms · 7.89×** `[7.77..8.58]` |
| `gate_r_decode_bf_tm2048` (100 cw, 16 it) | 39.979 | **1.211 ms · 33.01×** `[32.24..37.62]` | **2.048 ms · 19.52×** `[19.12..22.31]` |
| `gate_r_decode_bf_tm8192` (50 cw, 16 it) | 102.691 | **1.739 ms · 59.05×** `[58.43..60.09]` | **3.918 ms · 26.21×** `[25.93..26.62]` |
| `gate_r_decode_ms_tm2048` (50 cw, `i16`, 16 it) | 63.890 | **2.143 ms · 29.82×** `[29.51..30.23]` | **16.996 ms · 3.76×** `[3.71..3.79]` |
| `gate_r_decode_ms_tm8192` (20 cw, `i16`, 16 it) | 116.035 | **2.468 ms · 47.02×** `[46.35..47.94]` | **31.105 ms · 3.73×** `[3.69..3.79]` |

### Gate P (Profiled Kernel Share `f` & Amdahl Prediction)

| `ham-cats` Workload | LDPC Calls | Gate P Share `f` (enc / bf / ms) | Amdahl Pred (Rattle / Backport) |
|---|---:|---:|---:|
| `cats_encode_large` (32 × ~1.6 KB) | 256 enc | **71.0%** (71.0% / 0% / 0%) | `2.75×` / `2.63×` |
| `cats_decode_hard_noisy` (32 × ~1.6 KB) | 256 bf | **84.0%** (0% / 84.0% / 0%) | `5.73×` / `5.20×` |
| `cats_decode_soft_i16_noisy` (32 × ~1.6 KB) | 256 ms | **96.3%** (0% / 0% / 96.3%) | `17.42×` / `3.39×` |
| `cats_roundtrip_mixed_soft` (32 pkts, all 5 codes) | 172 enc + 172 ms | **92.5%** (10.0% / 0% / 82.5%) | `9.72×` / `3.24×` |
| *Control:* `cats_semi_crc_only` (256 pkts) | 0 | **0.0%** | `1.00×` / `1.00×` |

### Gate M (End-to-End Unmodified `ham-cats` API, CPU 0)

| `ham-cats` Pipeline | Stock Median (pkt/s) | Rattle Opt Median (95% CI, pkt/s) | Backport Median (95% CI, pkt/s) | Instructions (Stock → Rattle) | IPC (Stock → Rattle) |
|---|---:|---:|---:|---:|---:|
| `Packet::fully_decode_soft::<i16>` (noisy ~1.6 KB) | 380.28 ms (84.1 pkt/s) | **25.92 ms · 14.67×** `[11.93..20.03]` (1,234.6 pkt/s) | **122.77 ms · 3.10×** `[2.53..4.33]` (260.7 pkt/s) | 3.93B → **297.0M** (`13.24×` fewer) | 2.54 → 2.54 |
| Mixed TX+RX soft `i16` (32 pkts, all 5 codes) | 107.28 ms (298.3 pkt/s) | **12.14 ms · 8.84×** `[8.75..8.90]` (2,635.1 pkt/s) | **35.41 ms · 3.03×** `[3.00..3.05]` (903.7 pkt/s) | 1.48B → **191.0M** (`7.72×` fewer) | 2.85 → **3.26** |
| `Packet::fully_decode` hard BF (noisy ~1.6 KB) | 151.34 ms (211.4 pkt/s) | **22.19 ms · 6.82×** `[6.74..7.04]` (1,442.0 pkt/s) | **25.31 ms · 5.98×** `[5.93..6.20]` (1,264.5 pkt/s) | 1.65B → **243.6M** (`6.77×` fewer) | 2.47 → 2.48 |
| `Packet::fully_encode` (~1.6 KB) | 70.08 ms (456.6 pkt/s) | **25.48 ms · 2.75×** `[2.67..2.83]` (1,256.1 pkt/s) | **26.90 ms · 2.61×** `[2.55..2.68]` (1,189.7 pkt/s) | 898.3M → **287.8M** (`3.12×` fewer) | 2.91 → 2.58 |
| *Control:* `semi_encode` + `semi_decode` (CRC only) | 10.55 ms (24,258.9 pkt/s) | 10.56 ms · **1.00×** `[1.00..1.00]` (24,237.1 pkt/s) | 10.57 ms · **1.00×** `[1.00..1.00]` (24,215.9 pkt/s) | 188.9M → 188.9M (`1.00×`) | 3.68 → 3.68 |

**Prediction vs. measurement:** Gate M speedups closely track Gate P Amdahl predictions across all workloads:
- `cats_encode_large`: predicted `2.75×` / `2.63×`, measured **`2.75×`** / **`2.61×`** (exact match). Remaining ~29% wall time is `ham-cats` bit-level interleaving, LFSR whitening, and CRC-16.
- `cats_decode_hard_noisy`: predicted `5.73×` / `5.20×`, measured **`6.82×`** / **`5.98×`** (slightly above single-code TM8192 Amdahl prediction because `ham-cats` also runs `TC512`/`TC256`/`TC128` chunks and stack-array initialization overhead is smaller than profiled `Instant::now()` wrapper overhead on 256 calls).
- `cats_decode_soft_i16_noisy`: predicted `17.42×` / `3.39×`, measured **`14.67×`** / **`3.10×`** (within ~15%; the remaining ~4% uninterleave_soft + ~1% per-call working-buffer zeroing in `ham-cats` `ldpc::decode_soft` bounds the ceiling). The `4.74×` gap between Rattle Opt (`14.67×`) and the safe pure-Rust backport (`3.10×`) is the Bucket-B explicit 256-bit AVX2 `i16x16` (`vpaddsw`/`vpsubsw`/`vpminsw`/`vpmaxsw`) SIMD win.
- `cats_roundtrip_mixed_soft`: predicted `9.72×` / `3.24×`, measured **`8.84×`** / **`3.03×`** (within ~9%, reflecting the mix of shorter `TC128`/`TC256`/`TC512`/`TM2048` chunks alongside `TM8192`).

## 4. Caveats & Scope

- **Soft-decision LLR type:** Our proved AVX2 min-sum kernel (`labrador_ldpc_rattle_decode_ms_i16_opt`) and backport specialize `T = i16` (the standard fixed-point LLR type recommended in `labrador-ldpc`'s crate docs). Callers passing `i8`, `i32`, `f32`, or `f64` to `Packet::fully_decode_soft` transparently execute the stock generic path with zero change in behavior.
- **Host `std` usage:** Stock `labrador-ldpc` is `#![no_std]`. The x86-64 host adapters use `std::sync::OnceLock` (to cache the quasi-cyclic run graph once per `LDPCCode`) and `std::is_x86_feature_detected!("avx2")`. For embedded `#![no_std]` targets, the Bucket-A word-level encoder and static run tables apply without `std`.
- **Source provenance:** `ham-cats` `0.3.1` was fetched from crates.io (`sha256: b5d86250c2bcf4f6...`) because `https://gitlab.scd31.com/cats/ham_cats` prompts for authentication.

## 5. Reproduce

```bash
./dsp_flow/labrador_ldpc/downstream/ham-cats/build
./dsp_flow/labrador_ldpc/downstream/ham-cats/run --rounds 15
```

Full machine-readable measurements: [`results.json`](results.json).
