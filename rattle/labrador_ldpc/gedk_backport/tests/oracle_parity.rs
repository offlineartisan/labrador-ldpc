use labrador_ldpc_gedk::dsp::{decode_bf_bytes, decode_ms_i16, encode_bytes, LDPCCode};
use labrador_ldpc_gedk::ui::LabradorLdpcView;
use std::fs;
use std::path::PathBuf;

fn oracle_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../oracle")
}

fn read_i16_le(path: &PathBuf) -> Vec<i16> {
    let raw = fs::read(path).expect("read i16");
    assert_eq!(raw.len() % 2, 0);
    raw.chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]))
        .collect()
}

#[test]
fn ui_view_default_smoke() {
    let v = LabradorLdpcView::default();
    assert_eq!(v.k_bits, 4096);
    assert_eq!(v.n_bits, 8192);
}

#[test]
fn oracle_parity_all_9_ccsds_codes_exact() {
    let base = oracle_dir();
    let codes = [
        ("tc128", LDPCCode::TC128),
        ("tc256", LDPCCode::TC256),
        ("tc512", LDPCCode::TC512),
        ("tm1280", LDPCCode::TM1280),
        ("tm1536", LDPCCode::TM1536),
        ("tm2048", LDPCCode::TM2048),
        ("tm5120", LDPCCode::TM5120),
        ("tm6144", LDPCCode::TM6144),
        ("tm8192", LDPCCode::TM8192),
    ];

    for &(name, code) in &codes {
        let msg = fs::read(base.join(format!("inputs/{name}_msg.bin"))).unwrap();
        let want_enc = fs::read(base.join(format!("golden/{name}_encoded.bin"))).unwrap();
        let mut got_enc = vec![0u8; code.n() / 8];
        encode_bytes(code, &msg, &mut got_enc);
        assert_eq!(got_enc, want_enc, "{name}: encode mismatch");

        let noisy = fs::read(base.join(format!("inputs/{name}_noisy_hard.bin"))).unwrap();
        let want_bf = fs::read(base.join(format!("golden/{name}_bf_decoded.bin"))).unwrap();
        let mut bf_work = vec![0u8; code.decode_bf_working_len()];
        let mut got_bf = vec![0u8; code.output_len()];
        let (ok_bf, _) = decode_bf_bytes(code, &noisy, &mut got_bf, &mut bf_work, 50);
        assert!(ok_bf, "{name}: decode_bf failed");
        assert_eq!(got_bf, want_bf, "{name}: decode_bf mismatch");

        let llrs = read_i16_le(&base.join(format!("inputs/{name}_llrs_i16.bin")));
        let want_ms = fs::read(base.join(format!("golden/{name}_ms_decoded.bin"))).unwrap();
        let mut ms_work = vec![0i16; code.decode_ms_working_len()];
        let mut ms_work_u8 = vec![0u8; code.decode_ms_working_u8_len()];
        let mut got_ms = vec![0u8; code.output_len()];
        let (ok_ms, _) = decode_ms_i16(code, &llrs, &mut got_ms, &mut ms_work, &mut ms_work_u8, 50);
        assert!(ok_ms, "{name}: decode_ms failed");
        assert_eq!(got_ms, want_ms, "{name}: decode_ms mismatch");
    }

    for &(name, code) in &[
        ("tc128_zeros", LDPCCode::TC128),
        ("tm2048_zeros", LDPCCode::TM2048),
    ] {
        let msg = fs::read(base.join(format!("inputs/{name}_msg.bin"))).unwrap();
        let want = fs::read(base.join(format!("golden/{name}_encoded.bin"))).unwrap();
        let mut got = vec![0u8; code.n() / 8];
        encode_bytes(code, &msg, &mut got);
        assert_eq!(got, want, "{name}: zero encode mismatch");
    }
}

#[test]
fn exact_iteration_and_edge_case_parity_all_9_codes() {
    let base = oracle_dir();
    let codes = [
        ("tc128", LDPCCode::TC128),
        ("tc256", LDPCCode::TC256),
        ("tc512", LDPCCode::TC512),
        ("tm1280", LDPCCode::TM1280),
        ("tm1536", LDPCCode::TM1536),
        ("tm2048", LDPCCode::TM2048),
        ("tm5120", LDPCCode::TM5120),
        ("tm6144", LDPCCode::TM6144),
        ("tm8192", LDPCCode::TM8192),
    ];

    for &(name, code) in &codes {
        let noisy = fs::read(base.join(format!("inputs/{name}_noisy_hard.bin"))).unwrap();
        let llrs = read_i16_le(&base.join(format!("inputs/{name}_llrs_i16.bin")));

        for &max_iters in &[0usize, 1, 50] {
            let mut ref_bf_w = vec![0u8; code.decode_bf_working_len()];
            let mut ref_bf_o = vec![0u8; code.output_len()];
            let ref_bf_res = code.decode_bf(&noisy, &mut ref_bf_o, &mut ref_bf_w, max_iters);

            let mut got_bf_w = vec![0u8; code.decode_bf_working_len()];
            let mut got_bf_o = vec![0u8; code.output_len()];
            let got_bf_res = decode_bf_bytes(code, &noisy, &mut got_bf_o, &mut got_bf_w, max_iters);

            assert_eq!(
                got_bf_res, ref_bf_res,
                "{name} (max_iters={max_iters}): decode_bf (ok, iters) mismatch"
            );
            assert_eq!(
                got_bf_o, ref_bf_o,
                "{name} (max_iters={max_iters}): decode_bf bytes mismatch"
            );

            let mut ref_ms_w = vec![0i16; code.decode_ms_working_len()];
            let mut ref_ms_u8 = vec![0u8; code.decode_ms_working_u8_len()];
            let mut ref_ms_o = vec![0u8; code.output_len()];
            let ref_ms_res = code.decode_ms(&llrs, &mut ref_ms_o, &mut ref_ms_w, &mut ref_ms_u8, max_iters);

            let mut got_ms_w = vec![0i16; code.decode_ms_working_len()];
            let mut got_ms_u8 = vec![0u8; code.decode_ms_working_u8_len()];
            let mut got_ms_o = vec![0u8; code.output_len()];
            let got_ms_res = decode_ms_i16(
                code,
                &llrs,
                &mut got_ms_o,
                &mut got_ms_w,
                &mut got_ms_u8,
                max_iters,
            );

            assert_eq!(
                got_ms_res, ref_ms_res,
                "{name} (max_iters={max_iters}): decode_ms (ok, iters) mismatch"
            );
            assert_eq!(
                got_ms_o, ref_ms_o,
                "{name} (max_iters={max_iters}): decode_ms bytes mismatch"
            );
        }
    }
}
