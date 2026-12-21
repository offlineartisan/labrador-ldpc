//! Pure-Rust DSP entry points for CCSDS LDPC encoding and decoding (`labrador-ldpc` v1.2.1).

pub use crate::ldpc_core::codes::LDPCCode;
pub use crate::ldpc_core::decoder::DecodeFrom;

/// Encode a message slice into `codeword` (`n/8` bytes) using systematic CCSDS LDPC.
#[inline]
pub fn encode_bytes<'a>(code: LDPCCode, msg: &[u8], codeword: &'a mut [u8]) -> &'a mut [u8] {
    #[cfg(feature = "rattle")]
    if crate::rattle_bridge::try_encode_bytes(code, msg, codeword) {
        return codeword;
    }
    crate::fast_rust::encode_bytes_fast(code, msg, codeword)
}

/// Hard-decision bit-flipping LDPC decoder.
#[inline]
pub fn decode_bf_bytes(
    code: LDPCCode,
    received: &[u8],
    output: &mut [u8],
    working: &mut [u8],
    max_iters: usize,
) -> (bool, usize) {
    #[cfg(feature = "rattle")]
    if let Some(res) =
        crate::rattle_bridge::try_decode_bf_bytes(code, received, output, working, max_iters)
    {
        return res;
    }
    crate::fast_rust::decode_bf_bytes_fast(code, received, output, working, max_iters)
}

/// Soft-decision modified min-sum LDPC decoder (`i16` LLRs).
#[inline]
pub fn decode_ms_i16(
    code: LDPCCode,
    llrs: &[i16],
    output: &mut [u8],
    working: &mut [i16],
    working_u8: &mut [u8],
    max_iters: usize,
) -> (bool, usize) {
    #[cfg(feature = "rattle")]
    if let Some(res) = crate::rattle_bridge::try_decode_ms_i16(
        code, llrs, output, working, working_u8, max_iters,
    ) {
        return res;
    }
    crate::fast_rust::decode_ms_i16_fast(code, llrs, output, working, working_u8, max_iters)
}
