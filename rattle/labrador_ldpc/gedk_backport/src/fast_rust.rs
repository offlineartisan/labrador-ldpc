//! Safe pure-Rust Bucket A backport for `labrador_ldpc` (CCSDS LDPC FEC).
//!
//! Transfers all portable algorithmic, data-layout, and auto-vectorizable optimizations
//! discovered during Rattle optimization without any `unsafe` or Rattle/Bazel coupling:
//! - Word-level `u64` systematic encoder with fused 8-crow/4-crow branchless XOR & circulant rotate.
//! - Cached quasi-cyclic contiguous run graph (`OnceLock`) preserving exact `iter_paritychecks()` order.
//! - Slice-zipped contiguous-run min-sum (`i16`) with iter-0 Pass-1 elision and byte/i16-per-check signs.
//! - Slice-zipped contiguous-run bit-flipping + erasure decoder with unpacked bit planes.

use crate::ldpc_core::codes::LDPCCode;
use std::sync::OnceLock;

struct RunGraph {
    runs: Vec<(usize, usize, usize, usize)>, // (c0, v0, e0, len)
}

fn build_run_graph(code: LDPCCode) -> RunGraph {
    let mut runs: Vec<(usize, usize, usize, usize)> = Vec::new();
    for (edge_idx, (c, v)) in code.iter_paritychecks().enumerate() {
        if let Some(last) = runs.last_mut() {
            if last.0 + last.3 == c && last.1 + last.3 == v {
                last.3 += 1;
                continue;
            }
        }
        runs.push((c, v, edge_idx, 1));
    }
    RunGraph { runs }
}

fn run_graph(code: LDPCCode) -> &'static RunGraph {
    static GRAPHS: [OnceLock<RunGraph>; 9] = [
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
    ];
    GRAPHS[code as usize].get_or_init(|| build_run_graph(code))
}

/// Safe pure-Rust word-level `u64` systematic CCSDS LDPC encoder (Regime A exact).
pub fn encode_bytes_fast<'a>(code: LDPCCode, msg: &[u8], codeword: &'a mut [u8]) -> &'a mut [u8] {
    let k = code.k();
    let n = code.n();
    assert_eq!(msg.len() * 8, k, "data must be k bits long");
    assert_eq!(codeword.len() * 8, n, "codeword must be n bits long");

    codeword[..k / 8].copy_from_slice(msg);
    let parity_out = &mut codeword[k / 8..];

    let r = n - k;
    let b = code.circulant_size();
    let num_crows = k / b;
    let row_len = r / 64;
    let num_blocks = r / b;
    let b_bytes = b / 8;
    let gc = code.compact_generator();

    let mut parity_buf = [0u64; 64];
    let parity = &mut parity_buf[..row_len];

    for offset in 0..b {
        let off_byte = offset >> 3;
        let off_shift = 7 - (offset & 7);

        let mut crow = 0usize;
        while crow + 8 <= num_crows {
            let m0 = 0u64.wrapping_sub(((msg[crow * b_bytes + off_byte] >> off_shift) & 1) as u64);
            let m1 =
                0u64.wrapping_sub(((msg[(crow + 1) * b_bytes + off_byte] >> off_shift) & 1) as u64);
            let m2 =
                0u64.wrapping_sub(((msg[(crow + 2) * b_bytes + off_byte] >> off_shift) & 1) as u64);
            let m3 =
                0u64.wrapping_sub(((msg[(crow + 3) * b_bytes + off_byte] >> off_shift) & 1) as u64);
            let m4 =
                0u64.wrapping_sub(((msg[(crow + 4) * b_bytes + off_byte] >> off_shift) & 1) as u64);
            let m5 =
                0u64.wrapping_sub(((msg[(crow + 5) * b_bytes + off_byte] >> off_shift) & 1) as u64);
            let m6 =
                0u64.wrapping_sub(((msg[(crow + 6) * b_bytes + off_byte] >> off_shift) & 1) as u64);
            let m7 =
                0u64.wrapping_sub(((msg[(crow + 7) * b_bytes + off_byte] >> off_shift) & 1) as u64);

            let g0 = &gc[crow * row_len..(crow + 1) * row_len];
            let g1 = &gc[(crow + 1) * row_len..(crow + 2) * row_len];
            let g2 = &gc[(crow + 2) * row_len..(crow + 3) * row_len];
            let g3 = &gc[(crow + 3) * row_len..(crow + 4) * row_len];
            let g4 = &gc[(crow + 4) * row_len..(crow + 5) * row_len];
            let g5 = &gc[(crow + 5) * row_len..(crow + 6) * row_len];
            let g6 = &gc[(crow + 6) * row_len..(crow + 7) * row_len];
            let g7 = &gc[(crow + 7) * row_len..(crow + 8) * row_len];

            for idx in 0..row_len {
                let a0 = (g0[idx] & m0) ^ (g1[idx] & m1) ^ (g2[idx] & m2) ^ (g3[idx] & m3);
                let a1 = (g4[idx] & m4) ^ (g5[idx] & m5) ^ (g6[idx] & m6) ^ (g7[idx] & m7);
                parity[idx] ^= a0 ^ a1;
            }
            crow += 8;
        }
        while crow + 4 <= num_crows {
            let m0 = 0u64.wrapping_sub(((msg[crow * b_bytes + off_byte] >> off_shift) & 1) as u64);
            let m1 =
                0u64.wrapping_sub(((msg[(crow + 1) * b_bytes + off_byte] >> off_shift) & 1) as u64);
            let m2 =
                0u64.wrapping_sub(((msg[(crow + 2) * b_bytes + off_byte] >> off_shift) & 1) as u64);
            let m3 =
                0u64.wrapping_sub(((msg[(crow + 3) * b_bytes + off_byte] >> off_shift) & 1) as u64);

            let g0 = &gc[crow * row_len..(crow + 1) * row_len];
            let g1 = &gc[(crow + 1) * row_len..(crow + 2) * row_len];
            let g2 = &gc[(crow + 2) * row_len..(crow + 3) * row_len];
            let g3 = &gc[(crow + 3) * row_len..(crow + 4) * row_len];

            for idx in 0..row_len {
                parity[idx] ^= (g0[idx] & m0) ^ (g1[idx] & m1) ^ (g2[idx] & m2) ^ (g3[idx] & m3);
            }
            crow += 4;
        }
        while crow < num_crows {
            let m0 = 0u64.wrapping_sub(((msg[crow * b_bytes + off_byte] >> off_shift) & 1) as u64);
            let g0 = &gc[crow * row_len..(crow + 1) * row_len];
            for idx in 0..row_len {
                parity[idx] ^= g0[idx] & m0;
            }
            crow += 1;
        }

        if b >= 64 {
            let block_words = b / 64;
            for block in 0..num_blocks {
                let pb = &mut parity[block * block_words..(block + 1) * block_words];
                let first_msb = pb[0] >> 63;
                for j in 0..block_words - 1 {
                    pb[j] = (pb[j] << 1) | (pb[j + 1] >> 63);
                }
                pb[block_words - 1] = (pb[block_words - 1] << 1) | first_msb;
            }
        } else if b == 32 {
            for x in parity.iter_mut() {
                let hi = *x & 0xFFFF_FFFF_0000_0000_u64;
                let lo = *x & 0x0000_0000_FFFF_FFFF_u64;
                *x = (((hi << 1) | (hi >> 31)) & 0xFFFF_FFFF_0000_0000_u64)
                    | (((lo << 1) | (lo >> 31)) & 0x0000_0000_FFFF_FFFF_u64);
            }
        } else {
            for x in parity.iter_mut() {
                let b1 = *x & 0xFFFF_0000_0000_0000_u64;
                let b2 = *x & 0x0000_FFFF_0000_0000_u64;
                let b3 = *x & 0x0000_0000_FFFF_0000_u64;
                let b4 = *x & 0x0000_0000_0000_FFFF_u64;
                *x = (((b1 << 1) | (b1 >> 15)) & 0xFFFF_0000_0000_0000_u64)
                    | (((b2 << 1) | (b2 >> 15)) & 0x0000_FFFF_0000_0000_u64)
                    | (((b3 << 1) | (b3 >> 15)) & 0x0000_0000_FFFF_0000_u64)
                    | (((b4 << 1) | (b4 >> 15)) & 0x0000_0000_0000_FFFF_u64);
            }
        }
    }

    for (w, chunk) in parity.iter().zip(parity_out.chunks_exact_mut(8)) {
        chunk.copy_from_slice(&w.to_be_bytes());
    }
    codeword
}

#[inline(always)]
fn pack_hard_bits_i16(va: &[i16], output: &mut [u8]) {
    for (out_byte, chunk) in output.iter_mut().zip(va.chunks_exact(8)) {
        let b0 = if chunk[0] < 0 { 0x80u8 } else { 0 };
        let b1 = if chunk[1] < 0 { 0x40u8 } else { 0 };
        let b2 = if chunk[2] < 0 { 0x20u8 } else { 0 };
        let b3 = if chunk[3] < 0 { 0x10u8 } else { 0 };
        let b4 = if chunk[4] < 0 { 0x08u8 } else { 0 };
        let b5 = if chunk[5] < 0 { 0x04u8 } else { 0 };
        let b6 = if chunk[6] < 0 { 0x02u8 } else { 0 };
        let b7 = if chunk[7] < 0 { 0x01u8 } else { 0 };
        *out_byte = b0 | b1 | b2 | b3 | b4 | b5 | b6 | b7;
    }
}

/// Safe pure-Rust contiguous-run modified min-sum decoder for `i16` LLRs (Regime A exact).
pub fn decode_ms_i16_fast(
    code: LDPCCode,
    llrs: &[i16],
    output: &mut [u8],
    working: &mut [i16],
    working_u8: &mut [u8],
    max_iters: usize,
) -> (bool, usize) {
    let n = code.n();
    let k = code.k();
    let p = code.punctured_bits();
    let num_edges = code.paritycheck_sum() as usize;
    let num_vars = n + p;
    let num_checks = n + p - k;

    assert_eq!(llrs.len(), n, "llrs.len() != n");
    assert_eq!(output.len(), code.output_len(), "output.len() != (n+p)/8");
    assert_eq!(
        working.len(),
        code.decode_ms_working_len(),
        "working.len() incorrect"
    );
    assert_eq!(
        working_u8.len(),
        code.decode_ms_working_u8_len(),
        "working_u8 != (n+p-k)/8"
    );

    let (u, rest) = working.split_at_mut(num_edges);
    let (v, rest) = rest.split_at_mut(num_edges);
    let (va, rest) = rest.split_at_mut(num_vars);
    let (ui_min1, ui_min2) = rest.split_at_mut(num_checks);

    if max_iters == 0 {
        va.fill(0);
        pack_hard_bits_i16(va, output);
        return (false, 0);
    }

    let graph = run_graph(code);
    let mut sgn_par_buf = [0i16; 6144];
    let sgn_par = &mut sgn_par_buf[..num_checks];

    for iter in 0..max_iters {
        va[..n].copy_from_slice(llrs);
        va[n..].fill(0);

        if iter > 0 {
            for &(c0, v0, e0, len) in &graph.runs {
                let vs = &v[e0..e0 + len];
                let m1s = &ui_min1[c0..c0 + len];
                let m2s = &ui_min2[c0..c0 + len];
                let sps = &sgn_par[c0..c0 + len];
                let us = &mut u[e0..e0 + len];
                let vas = &mut va[v0..v0 + len];

                for i in 0..len {
                    let v_val = vs[i];
                    let v_abs = v_val.saturating_abs();
                    let m1 = m1s[i];
                    let mag = if v_abs == m1 { m2s[i] } else { m1 };
                    let sgn_c = sps[i] & 1;
                    let sgn_v = if v_val < 0 { 1i16 } else { 0i16 };
                    let u_val = if (sgn_c ^ sgn_v) != 0 {
                        0i16.wrapping_sub(mag)
                    } else {
                        mag
                    };
                    us[i] = u_val;
                    vas[i] = vas[i].saturating_add(u_val);
                }
            }
        }

        ui_min1.fill(i16::MAX);
        ui_min2.fill(i16::MAX);
        sgn_par.fill(0);

        if iter == 0 {
            for &(c0, v0, e0, len) in &graph.runs {
                let vas = &va[v0..v0 + len];
                let vs = &mut v[e0..e0 + len];
                let m1s = &mut ui_min1[c0..c0 + len];
                let m2s = &mut ui_min2[c0..c0 + len];
                let sps = &mut sgn_par[c0..c0 + len];

                for i in 0..len {
                    let new_v = vas[i];
                    vs[i] = new_v;
                    let v_abs = new_v.saturating_abs();
                    let m1 = m1s[i];
                    let m2 = m2s[i];
                    let lt1 = v_abs < m1;
                    m1s[i] = if lt1 { v_abs } else { m1 };
                    m2s[i] = if lt1 { m1 } else if v_abs < m2 { v_abs } else { m2 };
                    sps[i] ^= if new_v < 0 { 3i16 } else { 0i16 };
                }
            }
        } else {
            for &(c0, v0, e0, len) in &graph.runs {
                let us = &u[e0..e0 + len];
                let vas = &va[v0..v0 + len];
                let vs = &mut v[e0..e0 + len];
                let m1s = &mut ui_min1[c0..c0 + len];
                let m2s = &mut ui_min2[c0..c0 + len];
                let sps = &mut sgn_par[c0..c0 + len];

                for i in 0..len {
                    let va_val = vas[i];
                    let new_v_ai = va_val.saturating_sub(us[i]);
                    let old_v = vs[i];
                    let new_v = if (new_v_ai < 0) == (old_v < 0) || old_v == 0 {
                        new_v_ai
                    } else {
                        0
                    };
                    vs[i] = new_v;
                    let v_abs = new_v.saturating_abs();
                    let m1 = m1s[i];
                    let m2 = m2s[i];
                    let lt1 = v_abs < m1;
                    m1s[i] = if lt1 { v_abs } else { m1 };
                    m2s[i] = if lt1 { m1 } else if v_abs < m2 { v_abs } else { m2 };
                    let s_bit = if new_v < 0 { 1i16 } else { 0i16 };
                    let p_bit = if va_val < 0 { 2i16 } else { 0i16 };
                    sps[i] ^= s_bit | p_bit;
                }
            }
        }

        let mut any_par = 0i16;
        for &sp in sgn_par.iter() {
            any_par |= sp & 2;
        }
        if any_par == 0 {
            pack_hard_bits_i16(va, output);
            return (true, iter);
        }
    }

    pack_hard_bits_i16(va, output);
    (false, max_iters)
}

#[inline(always)]
fn pack_bits_u8(bits: &[u8], output: &mut [u8]) {
    for (out_byte, chunk) in output.iter_mut().zip(bits.chunks_exact(8)) {
        *out_byte = ((chunk[0] & 1) << 7)
            | ((chunk[1] & 1) << 6)
            | ((chunk[2] & 1) << 5)
            | ((chunk[3] & 1) << 4)
            | ((chunk[4] & 1) << 3)
            | ((chunk[5] & 1) << 2)
            | ((chunk[6] & 1) << 1)
            | (chunk[7] & 1);
    }
}

/// Safe pure-Rust contiguous-run bit-flipping + erasure decoder (Regime A exact).
pub fn decode_bf_bytes_fast(
    code: LDPCCode,
    received: &[u8],
    output: &mut [u8],
    working: &mut [u8],
    max_iters: usize,
) -> (bool, usize) {
    let n = code.n();
    let p = code.punctured_bits();
    let k = code.k();
    assert_eq!(received.len(), n / 8, "input.len() != n/8");
    assert_eq!(output.len(), code.output_len(), "output.len != (n+p)/8");
    assert_eq!(
        working.len(),
        code.decode_bf_working_len(),
        "working.len() incorrect"
    );

    let num_vars = n + p;
    let num_checks = n + p - k;
    let graph = run_graph(code);

    let mut bits_buf = [0u8; 10240];
    let mut erased_buf = [0u8; 10240];
    let mut check_par_buf = [0u8; 6144];
    let mut check_ecnt_buf = [0u8; 6144];
    let bits = &mut bits_buf[..num_vars];
    let erased = &mut erased_buf[..num_vars];
    let check_par = &mut check_par_buf[..num_checks];
    let check_ecnt = &mut check_ecnt_buf[..num_checks];

    for (byte, chunk) in received.iter().zip(bits[..n].chunks_exact_mut(8)) {
        chunk[0] = (byte >> 7) & 1;
        chunk[1] = (byte >> 6) & 1;
        chunk[2] = (byte >> 5) & 1;
        chunk[3] = (byte >> 4) & 1;
        chunk[4] = (byte >> 3) & 1;
        chunk[5] = (byte >> 2) & 1;
        chunk[6] = (byte >> 1) & 1;
        chunk[7] = byte & 1;
    }
    bits[n..].fill(0);

    let mut erasure_iters = 0usize;
    if p > 0 {
        erased[..n].fill(0);
        erased[n..].fill(1);
        let mut bits_fixed = 0usize;
        erasure_iters = max_iters;
        for iter in 0..max_iters {
            check_par.fill(0);
            check_ecnt.fill(0);
            working.fill(8);

            for &(c0, v0, _, len) in &graph.runs {
                let ev = &erased[v0..v0 + len];
                let bv = &bits[v0..v0 + len];
                let cp = &mut check_par[c0..c0 + len];
                let ec = &mut check_ecnt[c0..c0 + len];
                for i in 0..len {
                    ec[i] = ec[i].saturating_add(ev[i]);
                    cp[i] ^= bv[i] & (ev[i] ^ 1);
                }
            }

            for &(c0, v0, _, len) in &graph.runs {
                let ev = &erased[v0..v0 + len];
                let cp = &check_par[c0..c0 + len];
                let ec = &check_ecnt[c0..c0 + len];
                let vt = &mut working[v0..v0 + len];
                for i in 0..len {
                    if ev[i] == 1 && ec[i] == 1 {
                        if cp[i] == 1 {
                            vt[i] = vt[i].wrapping_add(1);
                        } else {
                            vt[i] = vt[i].wrapping_sub(1);
                        }
                    }
                }
            }

            for vr in 0..num_vars {
                if erased[vr] == 1 {
                    if (working[vr] & 0x0F) > 8 {
                        bits[vr] = 1;
                        erased[vr] = 0;
                    }
                    bits_fixed = bits_fixed.wrapping_add(1);
                }
            }

            if bits_fixed == p {
                erasure_iters = iter;
                break;
            }
        }
    }

    for iter in 0..max_iters {
        check_par.fill(0);
        working.fill(0);

        for &(c0, v0, _, len) in &graph.runs {
            let bv = &bits[v0..v0 + len];
            let cp = &mut check_par[c0..c0 + len];
            for i in 0..len {
                cp[i] ^= bv[i];
            }
        }

        for &(c0, v0, _, len) in &graph.runs {
            let cp = &check_par[c0..c0 + len];
            let vv = &mut working[v0..v0 + len];
            for i in 0..len {
                vv[i] = vv[i].wrapping_add(cp[i]);
            }
        }

        let mut max_v = 0u8;
        for &v in working.iter() {
            if v > max_v {
                max_v = v;
            }
        }
        if max_v == 0 {
            pack_bits_u8(bits, output);
            return (true, iter + erasure_iters);
        }
        for (b, &v) in bits.iter_mut().zip(working.iter()) {
            if v == max_v {
                *b ^= 1;
            }
        }
    }

    pack_bits_u8(bits, output);
    (false, max_iters + erasure_iters)
}
