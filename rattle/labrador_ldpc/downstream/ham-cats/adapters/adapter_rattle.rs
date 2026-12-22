//! Rattle AVX2 adapter for `labrador-ldpc` 1.2.1.
//!
//! Dispatches `encode` (`u8`), `decode_bf`, and `decode_ms` (`i16`) to the
//! formally proved 0-axiom Rattle AVX2 kernels in `liblabrador_ldpc_rattle.so`
//! when AVX2 is detected at runtime, falling back to stock upstream code
//! otherwise.

use crate::codes::LDPCCode;
use std::sync::OnceLock;
use std::vec::Vec;

struct FlatParityGraph {
    run_c: Vec<u32>,
    run_v: Vec<u32>,
    run_e: Vec<u32>,
    run_len: Vec<u32>,
}

fn build_flat_graph(code: LDPCCode) -> FlatParityGraph {
    let edges = code.paritycheck_sum() as usize;
    let num_checks = code.n() + code.punctured_bits() - code.k();
    let num_vars = code.n() + code.punctured_bits();
    let mut run_c: Vec<u32> = Vec::new();
    let mut run_v: Vec<u32> = Vec::new();
    let mut run_e: Vec<u32> = Vec::new();
    let mut run_len: Vec<u32> = Vec::new();

    for (edge_idx, (c, v)) in code.iter_paritychecks().enumerate() {
        assert!(c < num_checks);
        assert!(v < num_vars);
        if let Some(last_len) = run_len.last_mut() {
            let idx = run_c.len() - 1;
            if run_c[idx] + *last_len == c as u32 && run_v[idx] + *last_len == v as u32 {
                *last_len += 1;
                continue;
            }
        }
        run_c.push(c as u32);
        run_v.push(v as u32);
        run_e.push(edge_idx as u32);
        run_len.push(1);
    }
    for r in 0..run_c.len() {
        assert!((run_c[r] as usize) + (run_len[r] as usize) <= num_checks);
        assert!((run_v[r] as usize) + (run_len[r] as usize) <= num_vars);
        assert!((run_e[r] as usize) + (run_len[r] as usize) <= edges);
    }
    FlatParityGraph {
        run_c,
        run_v,
        run_e,
        run_len,
    }
}

fn flat_graph(code: LDPCCode) -> &'static FlatParityGraph {
    static GRAPHS: [OnceLock<FlatParityGraph>; 9] = [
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
    GRAPHS[code as usize].get_or_init(|| build_flat_graph(code))
}

#[inline(always)]
fn has_avx2() -> bool {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        std::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        false
    }
}

extern "C" {
    fn labrador_ldpc_rattle_encode_u64_opt(
        data_ptr: *const u8,
        data_len: usize,
        gc_ptr: *const u64,
        gc_len: usize,
        parity_u64_ptr: *mut u64,
        parity_u64_len: usize,
        parity_out_ptr: *mut u8,
        parity_out_len: usize,
        num_crows: usize,
        row_len: usize,
        num_blocks: usize,
        b: usize,
    );

    fn labrador_ldpc_rattle_decode_bf_full_opt(
        run_c_ptr: *const u32,
        run_c_len: usize,
        run_v_ptr: *const u32,
        run_v_len: usize,
        run_len_ptr: *const u32,
        run_len_len: usize,
        received_ptr: *const u8,
        received_len: usize,
        output_ptr: *mut u8,
        output_len: usize,
        bits_ptr: *mut u8,
        bits_len: usize,
        erased_ptr: *mut u8,
        erased_len: usize,
        check_par_ptr: *mut u8,
        check_par_len: usize,
        check_ecnt_ptr: *mut u8,
        check_ecnt_len: usize,
        var_viol_ptr: *mut u8,
        var_viol_len: usize,
        p: usize,
        maxiters: usize,
    ) -> u64;

    fn labrador_ldpc_rattle_decode_ms_i16_opt(
        run_c_ptr: *const u32,
        run_c_len: usize,
        run_v_ptr: *const u32,
        run_v_len: usize,
        run_e_ptr: *const u32,
        run_e_len: usize,
        run_len_ptr: *const u32,
        run_len_len: usize,
        llrs_ptr: *const i16,
        llrs_len: usize,
        output_ptr: *mut u8,
        output_len: usize,
        u_ptr: *mut i16,
        u_len: usize,
        v_ptr: *mut i16,
        v_len: usize,
        va_ptr: *mut i16,
        va_len: usize,
        ui_min1_ptr: *mut i16,
        ui_min1_len: usize,
        ui_min2_ptr: *mut i16,
        ui_min2_len: usize,
        sgn_par_ptr: *mut i16,
        sgn_par_len: usize,
        maxiters: usize,
    ) -> usize;
}

#[inline]
pub(crate) fn try_encode_parity_u8(code: LDPCCode, data: &[u8], parity: &mut [u8]) -> bool {
    if !has_avx2() {
        return false;
    }
    let k = code.k();
    let n = code.n();
    let r = n - k;
    assert_eq!(data.len() * 8, k, "data must be k bits long");
    assert_eq!(parity.len() * 8, r, "parity must be n-k bits long");

    let b = code.circulant_size();
    let num_crows = k / b;
    let row_len = r / 64;
    let num_blocks = r / b;
    let gc = code.compact_generator();

    let mut parity_u64 = [0u64; 64];
    let p64 = &mut parity_u64[..row_len];
    unsafe {
        labrador_ldpc_rattle_encode_u64_opt(
            data.as_ptr(),
            data.len(),
            gc.as_ptr(),
            gc.len(),
            p64.as_mut_ptr(),
            p64.len(),
            parity.as_mut_ptr(),
            parity.len(),
            num_crows,
            row_len,
            num_blocks,
            b,
        );
    }
    true
}

#[inline]
pub(crate) fn try_decode_bf(
    code: LDPCCode,
    received: &[u8],
    output: &mut [u8],
    working: &mut [u8],
    max_iters: usize,
) -> Option<(bool, usize)> {
    if !has_avx2() || max_iters >= 1_000_000 {
        return None;
    }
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

    let graph = flat_graph(code);
    let num_vars = n + p;
    let num_checks = n + p - k;
    let mut bits_buf = [0u8; 10240];
    let mut erased_buf = [0u8; 10240];
    let mut check_par_buf = [0u8; 6144];
    let mut check_ecnt_buf = [0u8; 6144];
    let bits = &mut bits_buf[..num_vars];
    let erased = &mut erased_buf[..num_vars];
    let check_par = &mut check_par_buf[..num_checks];
    let check_ecnt = &mut check_ecnt_buf[..num_checks];

    let packed = unsafe {
        labrador_ldpc_rattle_decode_bf_full_opt(
            graph.run_c.as_ptr(),
            graph.run_c.len(),
            graph.run_v.as_ptr(),
            graph.run_v.len(),
            graph.run_len.as_ptr(),
            graph.run_len.len(),
            received.as_ptr(),
            received.len(),
            output.as_mut_ptr(),
            output.len(),
            bits.as_mut_ptr(),
            bits.len(),
            erased.as_mut_ptr(),
            erased.len(),
            check_par.as_mut_ptr(),
            check_par.len(),
            check_ecnt.as_mut_ptr(),
            check_ecnt.len(),
            working.as_mut_ptr(),
            working.len(),
            p,
            max_iters,
        )
    };
    let bf_iters = (packed & 0xFFFF_FFFF) as usize;
    let erasure_iters = (packed >> 32) as usize;
    Some((bf_iters < max_iters, bf_iters + erasure_iters))
}

#[inline]
pub(crate) fn try_decode_ms_i16(
    code: LDPCCode,
    llrs: &[i16],
    output: &mut [u8],
    working: &mut [i16],
    working_u8: &mut [u8],
    max_iters: usize,
) -> Option<(bool, usize)> {
    if !has_avx2() {
        return None;
    }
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

    let graph = flat_graph(code);
    let mut sgn_par_buf = [0i16; 6144];
    let sgn_par = &mut sgn_par_buf[..num_checks];

    let iters = unsafe {
        labrador_ldpc_rattle_decode_ms_i16_opt(
            graph.run_c.as_ptr(),
            graph.run_c.len(),
            graph.run_v.as_ptr(),
            graph.run_v.len(),
            graph.run_e.as_ptr(),
            graph.run_e.len(),
            graph.run_len.as_ptr(),
            graph.run_len.len(),
            llrs.as_ptr(),
            llrs.len(),
            output.as_mut_ptr(),
            output.len(),
            u.as_mut_ptr(),
            u.len(),
            v.as_mut_ptr(),
            v.len(),
            va.as_mut_ptr(),
            va.len(),
            ui_min1.as_mut_ptr(),
            ui_min1.len(),
            ui_min2.as_mut_ptr(),
            ui_min2.len(),
            sgn_par.as_mut_ptr(),
            sgn_par.len(),
            max_iters,
        )
    };
    Some((iters < max_iters, iters))
}
