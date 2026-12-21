# Rattle DSP Flow Ledger — `labrador_ldpc`

- **Upstream:** `adamgreig/labrador-ldpc` (v1.2.1, commit `61be8c0794a62ea24b8dd8df426b8d5550dfde3b`), MIT
- **Target hardware:** `x86_64-linux`
- **Locked numerical contract:** **Regime A (`0` differing bytes)** on systematic CCSDS LDPC encode, hard-decision bit-flipping decode (`decode_bf`), and soft-decision modified min-sum decode (`decode_ms`, `i16` LLRs) across all 9 CCSDS codes (`TC128`, `TC256`, `TC512`, `TM1280`, `TM1536`, `TM2048`, `TM5120`, `TM6144`, `TM8192`).

## Stage 1 — Oracle Freeze
- **Status:** `done` (Lead)
- **Upstream tests:** `12/12` passed (`10` unit + `2` doc-tests).
- **Fixtures:** 59/59 SHA-256 verified (`manifest.json` + 29 inputs + 29 goldens across all 9 CCSDS codes + 2 all-zero edge cases, verified byte-identical across 2 independent runs).

## Stage 2 — GEDK Pure-Rust Port
- **Status:** `done` (Lead)
- **Parity:** `12/12` tests passed (`10` unit + `2` integration, `0` warnings in `labrador_ldpc_gedk`), **`0` differing bytes** across all 9 CCSDS codes and zero-edge cases.
- **Snapshot:** `gedk_app/orig_snapshot/{dsp.rs,ldpc_core/}` preserved untouched.
- **Pinned baseline (`taskset -c 0`, 35 rounds):** `encode_tm2048 = 23.41 us`, `encode_tm8192 = 360.40 us`, `decode_bf_tm2048 = 270.94 us`, `decode_bf_tm8192 = 1140.43 us`, `decode_ms_i16_tm2048 = 552.58 us`, `decode_ms_i16_tm8192 = 2882.31 us`, `sum_medians = 5230.07 us`.

## Stage 3 — Proved Rattle Baseline
- **Status:** `done` (delegated to [rattle-dsp-flow: labrador\_ldpc (Stages 3-6, Wave 4 #36)](t3-thread://v2/1b5c15e2-c8bc-4fd4-a262-ad855a7ed409/thread:delegated-task:command%3Amcp%3A96770c81-b5c7-41b6-8bb0-f05d99b43fa3%3Adelegate-task%3A3ab40939-d2fa-4cbb-bc87-8607d677cc02))
- **Crates (`3` total, `#![total]`, `proved = True`, `0` axioms / `0` unproved):**
  - `//labrador_ldpc/base:labrador_ldpc_base`: scalar proved kernels + 11 mechanized AnTT theorems (`LdpcTheorems.antt`: GF(2) XOR involution/commutativity/associativity/zero, circulant rotation bounds & bijectivity, min-sum sign involution/exclusion/saturation bounds, BF max monotonicity).
  - `//labrador_ldpc:labrador_ldpc_bridge` + `liblabrador_ldpc_rattle.so` (`o3 = True, whole_program = True`, `-fuse-ld=bfd`).
- **Parity:** `13/13` tests (`0` differing bytes, exact `(bool, usize)` iteration counts for `max_iters ∈ {0, 1, 50}` across all 9 CCSDS codes & 59 fixtures) pass across `LABRADOR_LDPC_RATTLE=rust|base|opt|all`.

## Stage 4 — Proved Rattle Optimization
- **Status:** `done`
- **Crate:** `//labrador_ldpc/opt:labrador_ldpc_opt` — `encode_parity_u64_opt` (8-crow/4-crow fused branchless `u64x4` AVX2 XOR + circulant rotation), `decode_ms_i16_opt` (16-wide `i16x16` AVX2 over quasi-cyclic contiguous runs, `iter==0` elision, branchless min1/min2), `decode_bf_full_opt` (32-wide `u8x32` AVX2 over contiguous runs for erasure & bit-flipping).
- **Planted bugs (2/2 rejected & cleanly restored):** `labrador_ldpc_base::sat_abs_i16` removed `32767` clamp (`exit 1`); `labrador_ldpc_opt::decode_ms_pass1_i16_opt` `k + 16 <= len -> k <= len` (`exit 1`).
- **`objdump -d` audit:** `2,530` `%ymm`, `657` `%xmm`, `0` `ud2` in hot kernels (only standard `_overflow`/`_panic` runtime stubs).

## Stage 5 — Backport & 3-Way Benchmark
- **Status:** `done`
- **Bucket A backported (`gedk_app/src/fast_rust.rs`, `orig_snapshot/` untouched):** 64-bit word encoder with 8-crow/4-crow branchless XOR + circulant left-rotate, `OnceLock`-cached quasi-cyclic contiguous run graph, `iter==0` elision, unpacked `sgn_par`/`bits`, branchless min1/min2.
- **Bucket B (Rattle-only gap):** Explicit verified 256-bit AVX2 `i16x16`/`u8x32`/`u64x4` SIMD (`2,530 %ymm`, including `vpaddsw`/`vpsubsw`/`vpminsw`/`vpmaxsw` giving `11.4x` over safe Rust on `decode_ms_i16_tm8192` and `2.5x` on `decode_bf_tm8192`), proof-discharged bounds-check elision (`0 ud2`), and `#![total]` AnTT proofs.
- **Pinned 3-way benchmark (`taskset -c 0`, 15 seeded-shuffled rounds, `bench/{run.json,timings.csv}`):**
  - `encode_tm2048`: `23.05 -> 3.33 -> 4.11 us` (**`6.93x`** Rattle, **`5.60x`** backport, `96.0%` cap)
  - `encode_tm8192`: `358.48 -> 33.16 -> 43.91 us` (**`10.81x`** Rattle, **`8.16x`** backport, `96.7%` cap)
  - `decode_bf_tm2048`: `294.30 -> 8.36 -> 15.26 us` (**`35.22x`** Rattle, **`19.29x`** backport, `97.6%` cap)
  - `decode_bf_tm8192`: `1170.60 -> 17.26 -> 42.76 us` (**`67.83x`** Rattle, **`27.38x`** backport, `97.8%` cap)
  - `decode_ms_i16_tm2048`: `571.83 -> 17.79 -> 60.34 us` (**`32.15x`** Rattle, **`9.48x`** backport, `92.3%` cap)
  - `decode_ms_i16_tm8192`: `2900.40 -> 66.77 -> 760.70 us` (**`43.44x`** Rattle, **`3.81x`** backport, `75.5%` cap)
  - `sum_medians`: `5350.85 -> 147.90 -> 927.08 us` (**`36.18x`** Rattle, **`5.77x`** backport, `85.0%` cap)

## Stage 6 — Final Check
- **Status:** `done` — `./dsp_flow/labrador_ldpc/check` exited `0`, `0` axioms, zero-Rattle default build green, `/home/offlineartisan/.t3/projects/gedk/` untouched.
