// Copyright 2017 Adam Greig
// Licensed under the MIT license, see LICENSE for details.

//! This module provides decoding functions for turning codewords into data.
//!
//! Please refer to the `decode_ms` and `decode_bf` methods on
//! [`LDPCCode`](../codes/enum.LDPCCode.html) for more details.

use core::i8;
use core::i16;
use core::i32;
use core::f32;
use core::f64;

use core::ops::{Add,AddAssign,Neg,Sub};

use crate::codes::LDPCCode;

/// Trait for types that the min-sum decoder can operate with.
///
/// Implemented for `i8`, `i16`, `i32`, `f32`, and `f64`.
pub trait DecodeFrom:
    Sized + Clone + Copy + PartialEq + PartialOrd
    + Add + AddAssign + Neg<Output=Self> + Sub<Output=Self>
{
    /// 1 in T
    fn one()            -> Self;
    /// 0 in T
    fn zero()           -> Self;
    /// Maximum value T can represent
    fn maxval()         -> Self;
    /// Absolute value of self
    fn abs(&self)       -> Self;
    /// Saturating add
    fn saturating_add(&self, other: Self) -> Self;
    /// Saturating sub
    fn saturating_sub(&self, other: Self) -> Self;
    /// Hard-information decoding for T, treating negative values as `true`
    fn hard_bit(&self) -> bool;
}

impl DecodeFrom for i8 {
    #[inline] fn one()      -> i8 { 1 }
    #[inline] fn zero()     -> i8 { 0 }
    #[inline] fn maxval()   -> i8 { i8::MAX }
    #[inline] fn abs(&self) -> i8 { i8::saturating_abs(*self) }
    #[inline] fn saturating_add(&self, other: Self) -> Self { i8::saturating_add(*self, other) }
    #[inline] fn saturating_sub(&self, other: Self) -> Self { i8::saturating_sub(*self, other) }
    #[inline] fn hard_bit(&self) -> bool { *self < 0 }
}
impl DecodeFrom for i16 {
    #[inline] fn one()      -> i16 { 1 }
    #[inline] fn zero()     -> i16 { 0 }
    #[inline] fn maxval()   -> i16 { i16::MAX }
    #[inline] fn abs(&self) -> i16 { i16::saturating_abs(*self) }
    #[inline] fn saturating_add(&self, other: Self) -> Self { i16::saturating_add(*self, other) }
    #[inline] fn saturating_sub(&self, other: Self) -> Self { i16::saturating_sub(*self, other) }
    #[inline] fn hard_bit(&self) -> bool { *self < 0 }
}
impl DecodeFrom for i32 {
    #[inline] fn one()      -> i32 { 1 }
    #[inline] fn zero()     -> i32 { 0 }
    #[inline] fn maxval()   -> i32 { i32::MAX }
    #[inline] fn abs(&self) -> i32 { i32::saturating_abs(*self) }
    #[inline] fn saturating_add(&self, other: Self) -> Self { i32::saturating_add(*self, other) }
    #[inline] fn saturating_sub(&self, other: Self) -> Self { i32::saturating_sub(*self, other) }
    #[inline] fn hard_bit(&self) -> bool { *self < 0 }
}
impl DecodeFrom for f32 {
    #[inline] fn one()      -> f32 { 1.0 }
    #[inline] fn zero()     -> f32 { 0.0 }
    #[inline] fn maxval()   -> f32 { f32::MAX }
    #[inline] fn abs(&self) -> f32 { f32::from_bits(self.to_bits() & 0x7FFF_FFFF) }
    #[inline] fn saturating_add(&self, other: Self) -> Self { *self + other }
    #[inline] fn saturating_sub(&self, other: Self) -> Self { *self - other }
    #[inline] fn hard_bit(&self) -> bool { *self < 0.0 }
}
impl DecodeFrom for f64 {
    #[inline] fn one()      -> f64 { 1.0 }
    #[inline] fn zero()     -> f64 { 0.0 }
    #[inline] fn maxval()   -> f64 { f64::MAX }
    #[inline] fn abs(&self) -> f64 { f64::from_bits(self.to_bits() & 0x7FFF_FFFF_FFFF_FFFF) }
    #[inline] fn saturating_add(&self, other: Self) -> Self { *self + other }
    #[inline] fn saturating_sub(&self, other: Self) -> Self { *self - other }
    #[inline] fn hard_bit(&self) -> bool { *self < 0.0 }
}

#[inline(always)]
fn unpack_bits(packed: &[u8], bits: &mut [u8]) {
    for (&byte, chunk) in packed.iter().zip(bits.chunks_exact_mut(8)) {
        chunk[0] = (byte >> 7) & 1;
        chunk[1] = (byte >> 6) & 1;
        chunk[2] = (byte >> 5) & 1;
        chunk[3] = (byte >> 4) & 1;
        chunk[4] = (byte >> 3) & 1;
        chunk[5] = (byte >> 2) & 1;
        chunk[6] = (byte >> 1) & 1;
        chunk[7] = byte & 1;
    }
}

#[inline(always)]
fn pack_bits(bits: &[u8], packed: &mut [u8]) {
    for (out_byte, chunk) in packed.iter_mut().zip(bits.chunks_exact(8)) {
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

#[inline(always)]
fn pack_hard_bits<T: DecodeFrom>(va: &[T], output: &mut [u8]) {
    for (out_byte, chunk) in output.iter_mut().zip(va.chunks_exact(8)) {
        let b0 = if chunk[0].hard_bit() { 0x80u8 } else { 0 };
        let b1 = if chunk[1].hard_bit() { 0x40u8 } else { 0 };
        let b2 = if chunk[2].hard_bit() { 0x20u8 } else { 0 };
        let b3 = if chunk[3].hard_bit() { 0x10u8 } else { 0 };
        let b4 = if chunk[4].hard_bit() { 0x08u8 } else { 0 };
        let b5 = if chunk[5].hard_bit() { 0x04u8 } else { 0 };
        let b6 = if chunk[6].hard_bit() { 0x02u8 } else { 0 };
        let b7 = if chunk[7].hard_bit() { 0x01u8 } else { 0 };
        *out_byte = b0 | b1 | b2 | b3 | b4 | b5 | b6 | b7;
    }
}

#[inline(always)]
fn unpack_lsb_bits(packed: &[u8], dst: &mut [u8]) {
    for (&byte, chunk) in packed.iter().zip(dst.chunks_exact_mut(8)) {
        chunk[0] = byte & 1;
        chunk[1] = (byte >> 1) & 1;
        chunk[2] = (byte >> 2) & 1;
        chunk[3] = (byte >> 3) & 1;
        chunk[4] = (byte >> 4) & 1;
        chunk[5] = (byte >> 5) & 1;
        chunk[6] = (byte >> 6) & 1;
        chunk[7] = (byte >> 7) & 1;
    }
}

#[inline(always)]
fn pack_lsb_sgn_and_check_parity(src: &[u8], packed: &mut [u8]) -> u8 {
    let mut any_par = 0u8;
    for (out_byte, chunk) in packed.iter_mut().zip(src.chunks_exact(8)) {
        *out_byte = (chunk[0] & 1)
            | ((chunk[1] & 1) << 1)
            | ((chunk[2] & 1) << 2)
            | ((chunk[3] & 1) << 3)
            | ((chunk[4] & 1) << 4)
            | ((chunk[5] & 1) << 5)
            | ((chunk[6] & 1) << 6)
            | ((chunk[7] & 1) << 7);
        any_par |= (chunk[0] | chunk[1] | chunk[2] | chunk[3]
            | chunk[4] | chunk[5] | chunk[6] | chunk[7])
            & 2;
    }
    any_par
}

impl LDPCCode {

    /// Get the length of [u8] required for the working area of `decode_bf`.
    ///
    /// Equal to n + punctured_bits.
    pub const fn decode_bf_working_len(self) -> usize {
        self.n() + self.punctured_bits()
    }

    /// Get the length of [T] required for the working area of `decode_ms`.
    ///
    /// Equal to 2 * paritycheck_sum + 3*n + 3*punctured_bits - 2*k.
    pub const fn decode_ms_working_len(self) -> usize {
        2 * self.paritycheck_sum() as usize + 3*self.n() + 3*self.punctured_bits() - 2*self.k()
    }

    /// Get the length of [u8] required for the working_u8 area of `decode_ms`.
    ///
    /// Equal to (n + punctured_bits - k)/8.
    pub const fn decode_ms_working_u8_len(self) -> usize {
        (self.n() + self.punctured_bits() - self.k()) / 8
    }

    /// Get the length of [u8] required for the output of any decoder.
    ///
    /// Equal to (n+punctured_bits)/8.
    pub const fn output_len(self) -> usize {
        (self.n() + self.punctured_bits()) / 8
    }

    /// Hard erasure decoding algorithm.
    ///
    /// Used to preprocess punctured codes before attempting bit-flipping decoding,
    /// as the bit-flipping algorithm cannot handle erasures.
    ///
    /// The algorithm is:
    ///     * We compute the parity of each check over all non-erased bits
    ///     * We count how many erased bits are connected to each check (0, 1, or "more than 1")
    ///     * Then each parity check with exactly one erased variable casts a vote for
    ///       that variable, +1 if check parity is 1, otherwise -1
    ///     * Each variable that receives a majority vote (i.e. not equal 0) is set to that
    ///       vote and marked decoded
    ///     * Iterate until all variables are decoded or we reach the iteration limit
    ///
    /// This is based on the paper:
    /// Novel multi-Gbps bit-flipping decoders for punctured LDPC codes,
    /// by Archonta, Kanistras, and Paliouras, MOCAST 2016.
    ///
    /// * `codeword` must be (n+p)/8 long (`self.output_len()`), with the first n/8 bytes already
    ///   set to the received hard information, and the punctured bits at the end will be updated.
    /// * `working` must be (n+p) bytes long (`self.decode_bf_working_len()`).
    ///
    /// Returns `(success, number of iterations run)`. Success only indicates that every punctured
    /// bit got a majority vote; but they might still be wrong; likewise failure means not every
    /// bit got a vote but many may still have been determined correctly.
    #[allow(clippy::many_single_char_names)]
    fn decode_erasures_unpacked(self, bits: &mut [u8], working: &mut [u8], maxiters: usize)
        -> (bool, usize)
    {
        let n = self.n();
        let p = self.punctured_bits();
        let k = self.k();
        let m = self.submatrix_size();
        let num_rows = (n + p - k) / m;

        // Working area per variable:
        // * Bit 4 (0x10): indicates whether variable is erased
        // * Bits 0..4 (0x0F): votes received, starting at 8 for 0 votes.
        for w in &mut working[..n] { *w = 0x00 }
        for w in &mut working[n..] { *w = 0x10 }

        let mut row_par_buf = [0u8; 2048];
        let mut row_ecnt_buf = [0u8; 2048];

        // Keep track of how many bits we've fixed
        let mut bits_fixed = 0;

        for iter in 0..maxiters {
            // Reset votes, preserve erasure bit
            for w in &mut working[..] { *w = (*w & 0x10) | 0x08 }

            // Process one prototype check-row block at a time so check parity & erasure counts
            // stay in L1 cache and inner loops run over contiguous slices.
            for rowidx in 0..num_rows {
                let row_par = &mut row_par_buf[..m];
                let row_ecnt = &mut row_ecnt_buf[..m];
                for x in row_par.iter_mut() { *x = 0 }
                for x in row_ecnt.iter_mut() { *x = 0 }

                // Compute check parity and erasure count for this row block
                self.for_each_parity_run_in_row(rowidx, 0, |c_local, v0, _, len| {
                    let bv = &bits[v0..v0 + len];
                    let wv = &working[v0..v0 + len];
                    let cp = &mut row_par[c_local..c_local + len];
                    let ec = &mut row_ecnt[c_local..c_local + len];
                    for i in 0..len {
                        let is_erased = (wv[i] >> 4) & 1;
                        ec[i] = ec[i].saturating_add(is_erased);
                        cp[i] ^= bv[i] & (is_erased ^ 1);
                    }
                });

                // Accumulate votes for each erased variable connected to this row block
                self.for_each_parity_run_in_row(rowidx, 0, |c_local, v0, _, len| {
                    let cp = &row_par[c_local..c_local + len];
                    let ec = &row_ecnt[c_local..c_local + len];
                    let wv = &mut working[v0..v0 + len];
                    for i in 0..len {
                        if (wv[i] & 0x10) != 0 && ec[i] == 1 {
                            if cp[i] == 1 {
                                wv[i] = wv[i].wrapping_add(1);
                            } else {
                                wv[i] = wv[i].wrapping_sub(1);
                            }
                        }
                    }
                });
            }

            // Finally fix all bits that are erased and have a majority vote
            for (b, w) in bits.iter_mut().zip(working.iter_mut()) {
                if (*w & 0x10) != 0 {
                    if (*w & 0x0F) > 0x08 {
                        *b = 1;
                        *w &= !0x10;
                    }
                    bits_fixed += 1;
                }
            }

            if bits_fixed == p {
                // Hurray we're done
                return (true, iter)
            }
        }

        // If we finished the iteration loop then we did not succeed.
        (false, maxiters)
    }

    #[cfg(test)]
    #[allow(clippy::many_single_char_names)]
    fn decode_erasures(self, codeword: &mut [u8], working: &mut [u8], maxiters: usize)
        -> (bool, usize)
    {
        assert_eq!(codeword.len(), self.output_len());
        assert_eq!(working.len(), self.decode_bf_working_len());

        let n = self.n();
        let num_vars = n + self.punctured_bits();
        let mut bits_buf = [0u8; 10240];
        let bits = &mut bits_buf[..num_vars];

        unpack_bits(&codeword[..n / 8], &mut bits[..n]);
        for b in &mut bits[n..] { *b = 0 }

        let res = self.decode_erasures_unpacked(bits, working, maxiters);
        pack_bits(bits, codeword);
        res
    }

    /// Bit flipping decoder.
    ///
    /// This algorithm is quick but only operates on hard information and consequently leaves a
    /// lot of error-correcting capability behind. It is around 1-2dB worse than the min-sum
    /// decoder. However, it requires much less memory and is a lot quicker.
    ///
    /// Requires:
    ///
    /// * `input` must be `n/8` long, where each bit is the received hard information
    /// * `output` must be `(n+punctured_bits)/8` (=`self.output_len()`) bytes long and is written
    ///   with the decoded codeword, so the user data is present in the first `k/8` bytes.
    /// * `working` must be `n+punctured_bits` (=`self.decode_bf_working_len()`) bytes long.
    ///
    /// Runs for at most `maxiters` iterations, both when attempting to fix punctured erasures on
    /// applicable codes, and in the main bit flipping decoder.
    ///
    /// Returns `(decoding success, iters)`. For punctured codes, `iters` includes iterations
    /// of the erasure decoding algorithm which is run first.
    pub fn decode_bf(self, input: &[u8], output: &mut [u8],
                     working: &mut [u8], maxiters: usize)
        -> (bool, usize)
    {
        let n = self.n();
        let p = self.punctured_bits();
        let k = self.k();
        assert_eq!(input.len(), n / 8, "input.len() != n/8");
        assert_eq!(output.len(), self.output_len(), "output.len != (n+p)/8");
        assert_eq!(working.len(), self.decode_bf_working_len(), "working.len() incorrect");

        let num_vars = n + p;
        let m = self.submatrix_size();
        let num_rows = (num_vars - k) / m;

        let mut bits_buf = [0u8; 10240];
        let bits = &mut bits_buf[..num_vars];
        unpack_bits(input, &mut bits[..n]);
        for b in &mut bits[n..] { *b = 0 }

        // For punctured codes we must first try and fix all the punctured bits.
        // We run them through an erasure decoding algorithm and record how many iterations
        // it took (so we can return the total).
        let erasure_iters = if p > 0 {
            let (_, iters) = self.decode_erasures_unpacked(bits, working, maxiters);
            iters
        } else { 0 };

        let mut row_par_buf = [0u8; 2048];

        for iter in 0..maxiters {
            // Zero out violation counts
            for v in &mut working[..] { *v = 0 }

            // For each prototype check-row block, compute check parities and accumulate
            // violation counts into `working` over contiguous slices.
            for rowidx in 0..num_rows {
                let row_par = &mut row_par_buf[..m];
                for x in row_par.iter_mut() { *x = 0 }

                self.for_each_parity_run_in_row(rowidx, 0, |c_local, v0, _, len| {
                    let bv = &bits[v0..v0 + len];
                    let cp = &mut row_par[c_local..c_local + len];
                    for i in 0..len {
                        cp[i] ^= bv[i];
                    }
                });

                self.for_each_parity_run_in_row(rowidx, 0, |c_local, v0, _, len| {
                    let cp = &row_par[c_local..c_local + len];
                    let vv = &mut working[v0..v0 + len];
                    for i in 0..len {
                        vv[i] = vv[i].wrapping_add(cp[i]);
                    }
                });
            }

            let mut max_violations = 0u8;
            for &v in working.iter() {
                if v > max_violations {
                    max_violations = v;
                }
            }

            if max_violations == 0 {
                pack_bits(bits, output);
                return (true, iter + erasure_iters);
            } else {
                // Flip all the bits that have the maximum number of violations
                for (b, &violations) in bits.iter_mut().zip(working.iter()) {
                    if violations == max_violations {
                        *b ^= 1;
                    }
                }
            }
        }

        pack_bits(bits, output);
        (false, maxiters + erasure_iters)
    }

    /// Message passing based min-sum decoder.
    ///
    /// This algorithm is slower and requires more memory than the bit-flipping decode, but
    /// operates on soft information and provides very close to optimal decoding. If you don't have
    /// soft information, you can use `hard_to_llrs` to go from hard information (bytes from a
    /// receiver) to soft information (LLRs).
    ///
    /// Requires:
    ///
    /// * `llrs` must be `n` long, with positive numbers more likely to be a 0 bit.
    /// * `output` must be allocated to (n+punctured_bits)/8 bytes, aka `output_len()`, of which
    ///   the first k/8 bytes will be set to the decoded message (and the rest to the parity bits
    ///   of the complete codeword)
    /// * `working` is the main working area which must be provided and must have
    ///   `decode_ms_working_len()` elements, equal to
    ///   2*paritycheck_sum + 3*n + 3*punctured_bits - 2*k
    /// * `working_u8` is the secondary working area which must be provided and must have
    ///   `decode_ms_working_u8_len()` elements, equal to (n + punctured_bits - k)/8.
    ///
    /// Will run for at most `maxiters` iterations.
    ///
    /// Returns decoding success and the number of iterations run for.
    ///
    /// ## Log Likelihood Ratios and choice of `T`
    ///
    /// The `llrs` input is a list of signed numbers, one per bit, where positive numbers mean
    /// a bit is more likely to be 0, and larger magnitude numbers indicate increased confidence
    /// on a logarithmic scale (so every step increase is a multiplication of the confidence).
    ///
    /// This decoder is invariant to a linear scaling of all the LLRs (in other words, it is
    /// invariant to the channel noise level), so you can choose any quantisation level and
    /// fixed-point interpretation you desire. This means you can view `i8` as representing
    /// the 256 numbers between -1 and +0.9921875, or as just representing -128 to +127.
    ///
    /// Internally, variables of type `T` are used to accumulate messages, so it is useful to leave
    /// some headroom in `T` after the range of your LLRs. For `T=i8` you might assign -32 to 31
    /// for LLR inputs, so that several full-scale messages can be accumulated before saturation
    /// occurs. On floating point types this is less of a concern.
    ///
    /// This also means if you only have hard information it makes no practical difference what
    /// exact value you give the LLRs, but in the interests of avoiding saturation you may as
    /// well pick +-1 in any unit (and you may as well use i8 since the additional range will
    /// not be of benefit).
    #[allow(clippy::cognitive_complexity,clippy::many_single_char_names)]
    pub fn decode_ms<T: DecodeFrom>(self, llrs: &[T], output: &mut [u8],
                                    working: &mut [T], working_u8: &mut [u8],
                                    maxiters: usize)
        -> (bool, usize)
    {
        let n = self.n();
        let k = self.k();
        let p = self.punctured_bits();
        let num_edges = self.paritycheck_sum() as usize;
        let num_vars = n + p;
        let num_checks = num_vars - k;
        let m = self.submatrix_size();
        let num_rows = num_checks / m;
        let m_bytes = m / 8;

        assert_eq!(llrs.len(), n, "llrs.len() != n");
        assert_eq!(output.len(), self.output_len(), "output.len() != (n+p)/8");
        assert_eq!(working.len(), self.decode_ms_working_len(), "working.len() incorrect");
        assert_eq!(working_u8.len(), self.decode_ms_working_u8_len(), "working_u8 != (n+p-k)/8");

        if maxiters == 0 {
            for o in &mut output[..] { *o = 0 }
            return (false, 0);
        }

        // Split up the working area.
        // `u` contains check-to-variable messages, `v` contains variable-to-check messages,
        // `va` contains the marginal a posteriori LLRs for each variable, `ui_min*` tracks the
        // smallest and second-smallest variable-to-check message for each check.
        let (u, working)       = working.split_at_mut(num_edges);
        let (v, working)       = working.split_at_mut(num_edges);
        let (va, working)      = working.split_at_mut(num_vars);
        let (ui_min1, ui_min2) = working.split_at_mut(num_checks);
        let ui_sgns = working_u8;

        let mut row_sgn_par_buf = [0u8; 2048];

        for iter in 0..maxiters {
            // Initialise the marginals to the input LLRs (and to 0 for punctured bits).
            va[..n].copy_from_slice(llrs);
            for x in &mut va[n..] { *x = T::zero() }

            // On iter == 0, all prior messages are zero so pass 1 is a no-op.
            if iter > 0 {
                let mut edge_idx = 0;
                for rowidx in 0..num_rows {
                    let c_row_base = rowidx * m;
                    let row_sgn = &mut row_sgn_par_buf[..m];
                    unpack_lsb_bits(&ui_sgns[rowidx * m_bytes..(rowidx + 1) * m_bytes], row_sgn);

                    edge_idx = self.for_each_parity_run_in_row(
                        rowidx,
                        edge_idx,
                        |c_local, v0, e0, len| {
                            let c0 = c_row_base + c_local;
                            let vs = &v[e0..e0 + len];
                            let m1s = &ui_min1[c0..c0 + len];
                            let m2s = &ui_min2[c0..c0 + len];
                            let sgns = &row_sgn[c_local..c_local + len];
                            let us = &mut u[e0..e0 + len];
                            let vas = &mut va[v0..v0 + len];

                            for i in 0..len {
                                let v_val = vs[i];
                                let m1 = m1s[i];
                                let mag = if v_val.abs() == m1 { m2s[i] } else { m1 };
                                let neg = (sgns[i] != 0) ^ v_val.hard_bit();
                                let u_val = if neg { -mag } else { mag };
                                us[i] = u_val;
                                vas[i] = vas[i].saturating_add(u_val);
                            }
                        },
                    );
                }
            }

            // Compute variable-to-check messages `v`, check mins, sign products, and parities.
            for x in &mut ui_min1[..] { *x = T::maxval() }
            for x in &mut ui_min2[..] { *x = T::maxval() }

            let mut any_parity = 0u8;
            let mut edge_idx = 0;
            for rowidx in 0..num_rows {
                let c_row_base = rowidx * m;
                let row_sgn_par = &mut row_sgn_par_buf[..m];
                for x in row_sgn_par.iter_mut() { *x = 0 }

                if iter == 0 {
                    edge_idx = self.for_each_parity_run_in_row(
                        rowidx,
                        edge_idx,
                        |c_local, v0, e0, len| {
                            let c0 = c_row_base + c_local;
                            let vas = &va[v0..v0 + len];
                            let vs = &mut v[e0..e0 + len];
                            let m1s = &mut ui_min1[c0..c0 + len];
                            let m2s = &mut ui_min2[c0..c0 + len];
                            let sps = &mut row_sgn_par[c_local..c_local + len];

                            for i in 0..len {
                                let new_v = vas[i];
                                vs[i] = new_v;
                                let v_abs = new_v.abs();
                                let m1 = m1s[i];
                                let m2 = m2s[i];
                                let lt1 = v_abs < m1;
                                m1s[i] = if lt1 { v_abs } else { m1 };
                                m2s[i] = if lt1 { m1 } else if v_abs < m2 { v_abs } else { m2 };
                                if new_v.hard_bit() {
                                    sps[i] ^= 3;
                                }
                            }
                        },
                    );
                } else {
                    edge_idx = self.for_each_parity_run_in_row(
                        rowidx,
                        edge_idx,
                        |c_local, v0, e0, len| {
                            let c0 = c_row_base + c_local;
                            let us = &u[e0..e0 + len];
                            let vas = &va[v0..v0 + len];
                            let vs = &mut v[e0..e0 + len];
                            let m1s = &mut ui_min1[c0..c0 + len];
                            let m2s = &mut ui_min2[c0..c0 + len];
                            let sps = &mut row_sgn_par[c_local..c_local + len];

                            for i in 0..len {
                                let va_val = vas[i];
                                let new_v_ai = va_val.saturating_sub(us[i]);
                                let old_v = vs[i];
                                let new_v = if new_v_ai.hard_bit() == old_v.hard_bit()
                                    || old_v == T::zero()
                                {
                                    new_v_ai
                                } else {
                                    T::zero()
                                };
                                vs[i] = new_v;
                                let v_abs = new_v.abs();
                                let m1 = m1s[i];
                                let m2 = m2s[i];
                                let lt1 = v_abs < m1;
                                m1s[i] = if lt1 { v_abs } else { m1 };
                                m2s[i] = if lt1 { m1 } else if v_abs < m2 { v_abs } else { m2 };
                                let s_bit = if new_v.hard_bit() { 1u8 } else { 0u8 };
                                let p_bit = if va_val.hard_bit() { 2u8 } else { 0u8 };
                                sps[i] ^= s_bit | p_bit;
                            }
                        },
                    );
                }

                any_parity |= pack_lsb_sgn_and_check_parity(
                    row_sgn_par,
                    &mut ui_sgns[rowidx * m_bytes..(rowidx + 1) * m_bytes],
                );
            }

            // Check parity equations. If none are 1 then we have a valid codeword.
            if any_parity == 0 {
                pack_hard_bits(va, output);
                return (true, iter);
            }
        }

        // If we failed to find a codeword, at least hard decode the marginals into the output.
        pack_hard_bits(va, output);
        (false, maxiters)
    }

    /// Convert hard information into LLRs.
    ///
    /// The min-sum decoding used in `decode_ms` is invariant to linear scaling
    /// in LLR, so it doesn't matter which value is picked so long as the sign
    /// is correct. This function just assigns -/+ 1 for 1/0 bits.
    ///
    /// `input` must be n/8 long, `llrs` must be n long.
    pub fn hard_to_llrs<T: DecodeFrom>(self, input: &[u8], llrs: &mut [T]) {
        assert_eq!(input.len(), self.n()/8, "input.len() != n/8");
        assert_eq!(llrs.len(), self.n(), "llrs.len() != n");
        let llr = -T::one();
        for (idx, byte) in input.iter().enumerate() {
            for i in 0..8 {
                llrs[idx*8 + i] = if (byte >> (7-i)) & 1 == 1 { llr } else { -llr };
            }
        }
    }

    /// Convert LLRs into hard information.
    ///
    /// `llrs` must be n long, `output` must be n/8 long.
    pub fn llrs_to_hard<T: DecodeFrom>(self, llrs: &[T], output: &mut [u8]) {
        assert_eq!(llrs.len(), self.n(), "llrs.len() != n");
        assert_eq!(output.len(), self.n()/8, "output.len() != n/8");

        for o in &mut output[..] { *o = 0 }

        for (i, llr) in llrs.iter().enumerate() {
            if llr.hard_bit() {
                output[i/8] |= 1 << (7 - (i%8));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::prelude::v1::*;

    use crate::codes::{LDPCCode, CodeParams,
                       TC128_PARAMS,  TC256_PARAMS,  TC512_PARAMS,
                       TM1280_PARAMS, TM1536_PARAMS, TM2048_PARAMS,
                       TM5120_PARAMS, TM6144_PARAMS, TM8192_PARAMS};

    const CODES: [LDPCCode;  9] = [LDPCCode::TC128,   LDPCCode::TC256,   LDPCCode::TC512,
                                   LDPCCode::TM1280,  LDPCCode::TM1536,  LDPCCode::TM2048,
                                   LDPCCode::TM5120,  LDPCCode::TM6144,  LDPCCode::TM8192,
    ];

    const PARAMS: [CodeParams; 9] = [TC128_PARAMS,  TC256_PARAMS,  TC512_PARAMS,
                                     TM1280_PARAMS, TM1536_PARAMS, TM2048_PARAMS,
                                     TM5120_PARAMS, TM6144_PARAMS, TM8192_PARAMS,
    ];

    #[test]
    fn test_decode_ms_working_len() {
        for (code, param) in CODES.iter().zip(PARAMS.iter()) {
            assert_eq!(code.decode_ms_working_len(), param.decode_ms_working_len);
            assert_eq!(code.decode_ms_working_u8_len(), param.decode_ms_working_u8_len);
        }
    }

    #[test]
    fn test_decode_bf_working_len() {
        for (code, param) in CODES.iter().zip(PARAMS.iter()) {
            assert_eq!(code.decode_bf_working_len(), param.decode_bf_working_len);
        }
    }

    #[test]
    fn test_output_len() {
        for (code, param) in CODES.iter().zip(PARAMS.iter()) {
            assert_eq!(code.output_len(), param.output_len);
        }
    }

    #[test]
    fn test_hard_to_llrs() {
        let code = LDPCCode::TC128;
        let hard = vec![255, 254, 253, 252, 251, 250, 249, 248,
                        203, 102, 103, 120, 107,  30, 157, 169];
        let mut llrs = vec![0f32; code.n()];
        let llr = -1.0;
        code.hard_to_llrs(&hard, &mut llrs);
        assert_eq!(llrs, vec![
             llr,  llr,  llr,  llr,  llr,  llr,  llr,  llr,
             llr,  llr,  llr,  llr,  llr,  llr,  llr, -llr,
             llr,  llr,  llr,  llr,  llr,  llr, -llr,  llr,
             llr,  llr,  llr,  llr,  llr,  llr, -llr, -llr,
             llr,  llr,  llr,  llr,  llr, -llr,  llr,  llr,
             llr,  llr,  llr,  llr,  llr, -llr,  llr, -llr,
             llr,  llr,  llr,  llr,  llr, -llr, -llr,  llr,
             llr,  llr,  llr,  llr,  llr, -llr, -llr, -llr,
             llr,  llr, -llr, -llr,  llr, -llr,  llr,  llr,
            -llr,  llr,  llr, -llr, -llr,  llr,  llr, -llr,
            -llr,  llr,  llr, -llr, -llr,  llr,  llr,  llr,
            -llr,  llr,  llr,  llr,  llr, -llr, -llr, -llr,
            -llr,  llr,  llr, -llr,  llr, -llr,  llr,  llr,
            -llr, -llr, -llr,  llr,  llr,  llr,  llr, -llr,
             llr, -llr, -llr,  llr,  llr,  llr, -llr,  llr,
             llr, -llr,  llr, -llr,  llr, -llr, -llr,  llr]);
    }

    #[test]
    fn test_llrs_to_hard() {
        let code = LDPCCode::TC128;
        let llr = -1.0;
        let llrs = vec![
             llr,  llr,  llr,  llr,  llr,  llr,  llr,  llr,
             llr,  llr,  llr,  llr,  llr,  llr,  llr, -llr,
             llr,  llr,  llr,  llr,  llr,  llr, -llr,  llr,
             llr,  llr,  llr,  llr,  llr,  llr, -llr, -llr,
             llr,  llr,  llr,  llr,  llr, -llr,  llr,  llr,
             llr,  llr,  llr,  llr,  llr, -llr,  llr, -llr,
             llr,  llr,  llr,  llr,  llr, -llr, -llr,  llr,
             llr,  llr,  llr,  llr,  llr, -llr, -llr, -llr,
             llr,  llr, -llr, -llr,  llr, -llr,  llr,  llr,
            -llr,  llr,  llr, -llr, -llr,  llr,  llr, -llr,
            -llr,  llr,  llr, -llr, -llr,  llr,  llr,  llr,
            -llr,  llr,  llr,  llr,  llr, -llr, -llr, -llr,
            -llr,  llr,  llr, -llr,  llr, -llr,  llr,  llr,
            -llr, -llr, -llr,  llr,  llr,  llr,  llr, -llr,
             llr, -llr, -llr,  llr,  llr,  llr, -llr,  llr,
             llr, -llr,  llr, -llr,  llr, -llr, -llr,  llr];
        let mut hard = vec![0u8; code.n()/8];
        code.llrs_to_hard(&llrs, &mut hard);
        assert_eq!(hard, vec![255, 254, 253, 252, 251, 250, 249, 248,
                              203, 102, 103, 120, 107,  30, 157, 169]);
    }

    #[test]
    fn test_decode_erasures() {
        for code in &CODES {
            // Only bother testing codes that actually have punctured bits
            if code.punctured_bits() == 0 {
                continue;
            }

            // Encode a codeword
            let txdata: Vec<u8> = (0..code.k()/8).map(|x| x as u8).collect();
            let mut txcode = vec![0u8; code.n()/8];
            code.copy_encode(&txdata, &mut txcode);

            // Allocate working area
            let mut working = vec![0u8; code.decode_bf_working_len()];
            let mut output = vec![0u8; code.output_len()];

            // Copy TX codeword into output manually (normally done by `decode_bf()`).
            output[..txcode.len()].copy_from_slice(&txcode);

            // Run erasure decoder
            let (success, _) = code.decode_erasures(&mut output, &mut working, 50);

            assert!(success);

            // Now compare the result against the min-sum decoder which should
            // also correctly decode the punctured parity bits
            let mut llrs = vec![0i8; code.n()];
            let mut working_ms = vec![0i8; code.decode_ms_working_len()];
            let mut working_u8_ms = vec![0u8; code.decode_ms_working_u8_len()];
            let mut output_ms = vec![0u8; code.output_len()];
            code.hard_to_llrs(&txcode, &mut llrs);
            let (success, _) = code.decode_ms(&llrs, &mut output_ms, &mut working_ms,
                                              &mut working_u8_ms, 50);

            assert!(success);
            assert_eq!(output, output_ms);
        }
    }

    #[test]
    fn test_decode_bf() {
        for code in &CODES {
            // Make up some TX data
            let txdata: Vec<u8> = (0..code.k()/8).map(|x| x as u8).collect();
            let mut txcode = vec![0u8; code.n()/8];
            code.copy_encode(&txdata, &mut txcode);

            // Copy it and corrupt some bits
            let mut rxcode = txcode.clone();
            rxcode[0] ^= 1<<7 | 1<<5 | 1<<3;

            // Allocate working area and output area
            let mut working = vec![0u8; code.decode_bf_working_len()];
            let mut output = vec![0u8; code.output_len()];

            // Run decoder
            let (success, _) = code.decode_bf(&rxcode, &mut output, &mut working, 50);

            assert!(success);
            assert_eq!(&txcode[..], &output[..txcode.len()]);
        }

    }
    #[test]
    fn test_decode_ms() {
        for code in &CODES {
            // Make up a TX codeword
            let txdata: Vec<u8> = (0..code.k()/8).map(|x| x as u8).collect();
            let mut txcode = vec![0u8; code.n()/8];
            code.copy_encode(&txdata, &mut txcode);

            // Copy it and corrupt some bits
            let mut rxcode = txcode.clone();
            rxcode[0] ^= 1<<7 | 1<<5 | 1<<3;

            // Convert the hard data to LLRs
            let mut llrs = vec![0i8; code.n()];
            code.hard_to_llrs(&rxcode, &mut llrs);

            // Allocate working area and output area
            let mut working = vec![0i8; code.decode_ms_working_len()];
            let mut working_u8 = vec![0u8; code.output_len() - code.k()/8];
            let mut output = vec![0u8; code.output_len()];

            // Run decoder
            let (success, _) = code.decode_ms(&llrs, &mut output, &mut working,
                                              &mut working_u8, 50);

            assert!(success);
            assert_eq!(&txcode[..], &output[..txcode.len()]);
        }
    }

    #[test]
    fn test_decode_ms_nonzero_working_area() {
        for code in &CODES {
            // A single flipped bit makes the all-zero codeword invalid.
            let mut llrs = vec![1i8; code.n()];
            llrs[code.n() - 1] = -1;
            let mut working = vec![-1i8; code.decode_ms_working_len()];
            let mut working_u8 = vec![0xff; code.decode_ms_working_u8_len()];
            let mut output = vec![0xff; code.output_len()];

            // Before any check messages arrive, only the input signs determine the output.
            let mut expected = vec![0; code.output_len()];
            code.llrs_to_hard(&llrs, &mut expected[..code.n() / 8]);
            let result = code.decode_ms(&llrs, &mut output, &mut working, &mut working_u8, 1);
            assert_eq!(result, (false, 1), "{:?}", code);
            assert_eq!(output, expected, "{:?}", code);
        }
    }
}
