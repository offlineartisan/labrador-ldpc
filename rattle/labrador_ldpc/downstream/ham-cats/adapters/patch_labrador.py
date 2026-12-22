#!/usr/bin/env python3
"""
Patch a fresh copy of `labrador-ldpc` 1.2.1 in `work/labrador-<arm>` for one of:
  - stock:    unmodified upstream
  - rattle:   forwards encode(u8), decode_bf, decode_ms(i16) to liblabrador_ldpc_rattle.so
  - backport: forwards encode(u8), decode_bf, decode_ms(i16) to safe pure-Rust backport
  - profile:  wraps stock encode(u8), decode_bf, decode_ms with nanosecond timers

Never touches `dsp_flow/labrador_ldpc/upstream/`.
"""

import shutil
import sys
from pathlib import Path


def replace_once(text: str, old: str, new: str, label: str) -> str:
    count = text.count(old)
    if count != 1:
        raise RuntimeError(f"Expected 1 occurrence of {label}, found {count}")
    return text.replace(old, new, 1)


def main():
    if len(sys.argv) < 5:
        print(f"Usage: {sys.argv[0]} <arm> <dst_dir> <adapters_dir> <rattle_lib_dir>", file=sys.stderr)
        sys.exit(2)

    arm = sys.argv[1]
    dst = Path(sys.argv[2])
    adapters = Path(sys.argv[3])
    rattle_lib_dir = Path(sys.argv[4])

    if arm == "stock":
        return

    lib_rs = dst / "src" / "lib.rs"
    enc_rs = dst / "src" / "encoder.rs"
    dec_rs = dst / "src" / "decoder.rs"

    lib_txt = lib_rs.read_text()
    enc_txt = enc_rs.read_text()
    dec_txt = dec_rs.read_text()

    # Enable `extern crate std;` unconditionally for host x86_64 builds (OnceLock, CPUID, Instant).
    lib_txt = replace_once(
        lib_txt,
        "#[cfg(test)]\n#[macro_use]\nextern crate std;",
        "#[macro_use]\nextern crate std;",
        "extern crate std in lib.rs",
    )

    if arm == "rattle":
        shutil.copy2(adapters / "adapter_rattle.rs", dst / "src" / "rattle_adapter.rs")
        lib_txt += "\nmod rattle_adapter;\n"

        # Write build.rs to link liblabrador_ldpc_rattle.so with rpath
        (dst / "build.rs").write_text(
            f"""fn main() {{
    println!("cargo:rustc-link-search=native={rattle_lib_dir}");
    println!("cargo:rustc-link-lib=dylib=labrador_ldpc_rattle");
    println!("cargo:rustc-link-arg=-Wl,-rpath,{rattle_lib_dir}");
}}
"""
        )

        # Patch EncodeInto for u8::encode_parity
        enc_txt = replace_once(
            enc_txt,
            "impl EncodeInto for u8 {\n    fn encode_parity(code: &LDPCCode, data: &[Self], parity: &mut [Self]) {\n",
            "impl EncodeInto for u8 {\n    fn encode_parity(code: &LDPCCode, data: &[Self], parity: &mut [Self]) {\n        if crate::rattle_adapter::try_encode_parity_u8(*code, data, parity) {\n            return;\n        }\n",
            "u8 encode_parity in encoder.rs",
        )

        # Patch DecodeFrom trait + i16 impl
        dec_txt = replace_once(
            dec_txt,
            "    /// Hard-information decoding for T, treating negative values as `true`\n    fn hard_bit(&self) -> bool;\n}",
            """    /// Hard-information decoding for T, treating negative values as `true`
    fn hard_bit(&self) -> bool;
    #[doc(hidden)]
    #[inline]
    fn try_decode_ms_override(
        _code: LDPCCode,
        _llrs: &[Self],
        _output: &mut [u8],
        _working: &mut [Self],
        _working_u8: &mut [u8],
        _maxiters: usize,
    ) -> Option<(bool, usize)> {
        None
    }
}""",
            "DecodeFrom trait in decoder.rs",
        )
        dec_txt = replace_once(
            dec_txt,
            "impl DecodeFrom for i16 {\n    #[inline] fn one()      -> i16 { 1 }\n    #[inline] fn zero()     -> i16 { 0 }\n    #[inline] fn maxval()   -> i16 { i16::MAX }\n    #[inline] fn abs(&self) -> i16 { i16::saturating_abs(*self) }\n    #[inline] fn saturating_add(&self, other: Self) -> Self { i16::saturating_add(*self, other) }\n    #[inline] fn saturating_sub(&self, other: Self) -> Self { i16::saturating_sub(*self, other) }\n    #[inline] fn hard_bit(&self) -> bool { *self < 0 }\n}",
            """impl DecodeFrom for i16 {
    #[inline] fn one()      -> i16 { 1 }
    #[inline] fn zero()     -> i16 { 0 }
    #[inline] fn maxval()   -> i16 { i16::MAX }
    #[inline] fn abs(&self) -> i16 { i16::saturating_abs(*self) }
    #[inline] fn saturating_add(&self, other: Self) -> Self { i16::saturating_add(*self, other) }
    #[inline] fn saturating_sub(&self, other: Self) -> Self { i16::saturating_sub(*self, other) }
    #[inline] fn hard_bit(&self) -> bool { *self < 0 }
    #[inline]
    fn try_decode_ms_override(
        code: LDPCCode,
        llrs: &[Self],
        output: &mut [u8],
        working: &mut [Self],
        working_u8: &mut [u8],
        maxiters: usize,
    ) -> Option<(bool, usize)> {
        crate::rattle_adapter::try_decode_ms_i16(code, llrs, output, working, working_u8, maxiters)
    }
}""",
            "DecodeFrom for i16 in decoder.rs",
        )

        # Patch decode_bf
        dec_txt = replace_once(
            dec_txt,
            "        output[..self.n()/8].copy_from_slice(input);\n",
            "        if let Some(res) = crate::rattle_adapter::try_decode_bf(self, input, output, working, maxiters) {\n            return res;\n        }\n        output[..self.n()/8].copy_from_slice(input);\n",
            "decode_bf in decoder.rs",
        )

        # Patch decode_ms
        dec_txt = replace_once(
            dec_txt,
            "        assert_eq!(working_u8.len(), self.decode_ms_working_u8_len(), \"working_u8 != (n+p-k)/8\");\n",
            "        assert_eq!(working_u8.len(), self.decode_ms_working_u8_len(), \"working_u8 != (n+p-k)/8\");\n        if let Some(res) = T::try_decode_ms_override(self, llrs, output, working, working_u8, maxiters) {\n            return res;\n        }\n",
            "decode_ms in decoder.rs",
        )

    elif arm == "backport":
        shutil.copy2(adapters / "adapter_backport.rs", dst / "src" / "backport_adapter.rs")
        lib_txt += "\nmod backport_adapter;\n"

        enc_txt = replace_once(
            enc_txt,
            "impl EncodeInto for u8 {\n    fn encode_parity(code: &LDPCCode, data: &[Self], parity: &mut [Self]) {\n",
            "impl EncodeInto for u8 {\n    fn encode_parity(code: &LDPCCode, data: &[Self], parity: &mut [Self]) {\n        crate::backport_adapter::encode_parity_u8_fast(*code, data, parity);\n        return;\n        #[allow(unreachable_code)]\n        {\n",
            "u8 encode_parity start in encoder.rs",
        )
        # Close the unreachable block cleanly right before #[inline]\n    fn encode
        enc_txt = replace_once(
            enc_txt,
            "                    carry = c;\n                }\n            }\n        }\n    }\n\n    #[inline]\n    fn encode<'a>(code: &LDPCCode, codeword: &'a mut[Self]) -> &'a mut [u8] {",
            "                    carry = c;\n                }\n            }\n        }\n        }\n    }\n\n    #[inline]\n    fn encode<'a>(code: &LDPCCode, codeword: &'a mut[Self]) -> &'a mut [u8] {",
            "u8 encode_parity end in encoder.rs",
        )

        dec_txt = replace_once(
            dec_txt,
            "    /// Hard-information decoding for T, treating negative values as `true`\n    fn hard_bit(&self) -> bool;\n}",
            """    /// Hard-information decoding for T, treating negative values as `true`
    fn hard_bit(&self) -> bool;
    #[doc(hidden)]
    #[inline]
    fn try_decode_ms_override(
        _code: LDPCCode,
        _llrs: &[Self],
        _output: &mut [u8],
        _working: &mut [Self],
        _working_u8: &mut [u8],
        _maxiters: usize,
    ) -> Option<(bool, usize)> {
        None
    }
}""",
            "DecodeFrom trait in decoder.rs",
        )
        dec_txt = replace_once(
            dec_txt,
            "impl DecodeFrom for i16 {\n    #[inline] fn one()      -> i16 { 1 }\n    #[inline] fn zero()     -> i16 { 0 }\n    #[inline] fn maxval()   -> i16 { i16::MAX }\n    #[inline] fn abs(&self) -> i16 { i16::saturating_abs(*self) }\n    #[inline] fn saturating_add(&self, other: Self) -> Self { i16::saturating_add(*self, other) }\n    #[inline] fn saturating_sub(&self, other: Self) -> Self { i16::saturating_sub(*self, other) }\n    #[inline] fn hard_bit(&self) -> bool { *self < 0 }\n}",
            """impl DecodeFrom for i16 {
    #[inline] fn one()      -> i16 { 1 }
    #[inline] fn zero()     -> i16 { 0 }
    #[inline] fn maxval()   -> i16 { i16::MAX }
    #[inline] fn abs(&self) -> i16 { i16::saturating_abs(*self) }
    #[inline] fn saturating_add(&self, other: Self) -> Self { i16::saturating_add(*self, other) }
    #[inline] fn saturating_sub(&self, other: Self) -> Self { i16::saturating_sub(*self, other) }
    #[inline] fn hard_bit(&self) -> bool { *self < 0 }
    #[inline]
    fn try_decode_ms_override(
        code: LDPCCode,
        llrs: &[Self],
        output: &mut [u8],
        working: &mut [Self],
        working_u8: &mut [u8],
        maxiters: usize,
    ) -> Option<(bool, usize)> {
        Some(crate::backport_adapter::decode_ms_i16_fast(code, llrs, output, working, working_u8, maxiters))
    }
}""",
            "DecodeFrom for i16 in decoder.rs",
        )

        dec_txt = replace_once(
            dec_txt,
            "        output[..self.n()/8].copy_from_slice(input);\n",
            "        return crate::backport_adapter::decode_bf_fast(self, input, output, working, maxiters);\n        #[allow(unreachable_code)]\n        {\n        output[..self.n()/8].copy_from_slice(input);\n",
            "decode_bf start in decoder.rs",
        )
        dec_txt = replace_once(
            dec_txt,
            "        (false, maxiters + erasure_iters)\n    }\n",
            "        (false, maxiters + erasure_iters)\n        }\n    }\n",
            "decode_bf end in decoder.rs",
        )

        dec_txt = replace_once(
            dec_txt,
            "        assert_eq!(working_u8.len(), self.decode_ms_working_u8_len(), \"working_u8 != (n+p-k)/8\");\n",
            "        assert_eq!(working_u8.len(), self.decode_ms_working_u8_len(), \"working_u8 != (n+p-k)/8\");\n        if let Some(res) = T::try_decode_ms_override(self, llrs, output, working, working_u8, maxiters) {\n            return res;\n        }\n",
            "decode_ms in decoder.rs",
        )

    elif arm == "profile":
        shutil.copy2(adapters / "adapter_profile.rs", dst / "src" / "profile_adapter.rs")
        lib_txt += "\n#[doc(hidden)]\npub mod profile_adapter;\n"

        # Wrap u8 encode_parity with Instant timer
        enc_txt = replace_once(
            enc_txt,
            "impl EncodeInto for u8 {\n    fn encode_parity(code: &LDPCCode, data: &[Self], parity: &mut [Self]) {\n",
            "impl EncodeInto for u8 {\n    fn encode_parity(code: &LDPCCode, data: &[Self], parity: &mut [Self]) {\n        let _prof_t0 = std::time::Instant::now();\n",
            "profile encode_parity start",
        )
        enc_txt = replace_once(
            enc_txt,
            "                    carry = c;\n                }\n            }\n        }\n    }\n\n    #[inline]\n    fn encode<'a>(code: &LDPCCode, codeword: &'a mut[Self]) -> &'a mut [u8] {",
            "                    carry = c;\n                }\n            }\n        }\n        crate::profile_adapter::record_encode(_prof_t0.elapsed().as_nanos() as u64);\n    }\n\n    #[inline]\n    fn encode<'a>(code: &LDPCCode, codeword: &'a mut[Self]) -> &'a mut [u8] {",
            "profile encode_parity end",
        )

        # Wrap decode_bf with Instant timer
        dec_txt = replace_once(
            dec_txt,
            "        output[..self.n()/8].copy_from_slice(input);\n",
            "        let _prof_t0 = std::time::Instant::now();\n        let _prof_res: (bool, usize) = (|| {\n        output[..self.n()/8].copy_from_slice(input);\n",
            "profile decode_bf start",
        )
        dec_txt = replace_once(
            dec_txt,
            "        (false, maxiters + erasure_iters)\n    }\n",
            "        (false, maxiters + erasure_iters)\n        })();\n        crate::profile_adapter::record_decode_bf(_prof_t0.elapsed().as_nanos() as u64);\n        _prof_res\n    }\n",
            "profile decode_bf end",
        )

        # Wrap decode_ms with Instant timer
        dec_txt = replace_once(
            dec_txt,
            "        assert_eq!(working_u8.len(), self.decode_ms_working_u8_len(), \"working_u8 != (n+p-k)/8\");\n",
            "        assert_eq!(working_u8.len(), self.decode_ms_working_u8_len(), \"working_u8 != (n+p-k)/8\");\n        let _prof_t0 = std::time::Instant::now();\n        let _prof_res: (bool, usize) = (|| {\n",
            "profile decode_ms start",
        )
        dec_txt = replace_once(
            dec_txt,
            "                output[var/8] |= 1 << (7 - (var%8));\n            }\n        }\n        (false, maxiters)\n    }\n",
            "                output[var/8] |= 1 << (7 - (var%8));\n            }\n        }\n        (false, maxiters)\n        })();\n        crate::profile_adapter::record_decode_ms(_prof_t0.elapsed().as_nanos() as u64);\n        _prof_res\n    }\n",
            "profile decode_ms end",
        )
    else:
        raise RuntimeError(f"Unknown arm: {arm}")

    lib_rs.write_text(lib_txt)
    enc_rs.write_text(enc_txt)
    dec_rs.write_text(dec_txt)


if __name__ == "__main__":
    main()
