use labrador_ldpc_gedk::dsp::{decode_bf_bytes, decode_ms_i16, encode_bytes, LDPCCode};
use std::fs;
use std::hint::black_box;
use std::path::PathBuf;
use std::time::Instant;

const WARMUP: usize = 5;
const ROUNDS: usize = 35;

fn oracle_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../oracle")
}

fn read_i16_le(path: &PathBuf) -> Vec<i16> {
    let raw = fs::read(path).expect("read i16");
    raw.chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]))
        .collect()
}

fn bench<F: FnMut()>(name: &str, iters: usize, mut f: F) -> f64 {
    for _ in 0..WARMUP {
        for _ in 0..iters {
            f();
        }
    }
    let mut times = Vec::with_capacity(ROUNDS);
    for _ in 0..ROUNDS {
        let t0 = Instant::now();
        for _ in 0..iters {
            f();
        }
        times.push(t0.elapsed().as_nanos() as f64 / iters as f64);
    }
    times.sort_by(|a, b| a.total_cmp(b));
    let med = times[ROUNDS / 2] / 1000.0;
    let p99 = times[(ROUNDS * 99) / 100] / 1000.0;
    println!("BENCH {name:28} med={med:9.3} us  p99={p99:9.3} us");
    med
}

fn main() {
    let base = oracle_dir();
    let msg_2048 = fs::read(base.join("inputs/tm2048_msg.bin")).unwrap();
    let noisy_2048 = fs::read(base.join("inputs/tm2048_noisy_hard.bin")).unwrap();
    let llrs_2048 = read_i16_le(&base.join("inputs/tm2048_llrs_i16.bin"));

    let msg_8192 = fs::read(base.join("inputs/tm8192_msg.bin")).unwrap();
    let noisy_8192 = fs::read(base.join("inputs/tm8192_noisy_hard.bin")).unwrap();
    let llrs_8192 = read_i16_le(&base.join("inputs/tm8192_llrs_i16.bin"));

    let mut enc_2048 = vec![0u8; LDPCCode::TM2048.n() / 8];
    let mut bf_w2048 = vec![0u8; LDPCCode::TM2048.decode_bf_working_len()];
    let mut bf_o2048 = vec![0u8; LDPCCode::TM2048.output_len()];
    let mut ms_w2048 = vec![0i16; LDPCCode::TM2048.decode_ms_working_len()];
    let mut ms_u2048 = vec![0u8; LDPCCode::TM2048.decode_ms_working_u8_len()];
    let mut ms_o2048 = vec![0u8; LDPCCode::TM2048.output_len()];

    let mut enc_8192 = vec![0u8; LDPCCode::TM8192.n() / 8];
    let mut bf_w8192 = vec![0u8; LDPCCode::TM8192.decode_bf_working_len()];
    let mut bf_o8192 = vec![0u8; LDPCCode::TM8192.output_len()];
    let mut ms_w8192 = vec![0i16; LDPCCode::TM8192.decode_ms_working_len()];
    let mut ms_u8192 = vec![0u8; LDPCCode::TM8192.decode_ms_working_u8_len()];
    let mut ms_o8192 = vec![0u8; LDPCCode::TM8192.output_len()];

    let mut sum = 0.0;
    sum += bench("encode_tm2048", 100, || {
        encode_bytes(LDPCCode::TM2048, black_box(&msg_2048), &mut enc_2048);
        black_box(&enc_2048);
    });
    sum += bench("encode_tm8192", 50, || {
        encode_bytes(LDPCCode::TM8192, black_box(&msg_8192), &mut enc_8192);
        black_box(&enc_8192);
    });
    sum += bench("decode_bf_tm2048", 50, || {
        let r = decode_bf_bytes(
            LDPCCode::TM2048,
            black_box(&noisy_2048),
            &mut bf_o2048,
            &mut bf_w2048,
            50,
        );
        black_box((r, &bf_o2048));
    });
    sum += bench("decode_bf_tm8192", 10, || {
        let r = decode_bf_bytes(
            LDPCCode::TM8192,
            black_box(&noisy_8192),
            &mut bf_o8192,
            &mut bf_w8192,
            50,
        );
        black_box((r, &bf_o8192));
    });
    sum += bench("decode_ms_i16_tm2048", 20, || {
        let r = decode_ms_i16(
            LDPCCode::TM2048,
            black_box(&llrs_2048),
            &mut ms_o2048,
            &mut ms_w2048,
            &mut ms_u2048,
            50,
        );
        black_box((r, &ms_o2048));
    });
    sum += bench("decode_ms_i16_tm8192", 5, || {
        let r = decode_ms_i16(
            LDPCCode::TM8192,
            black_box(&llrs_8192),
            &mut ms_o8192,
            &mut ms_w8192,
            &mut ms_u8192,
            50,
        );
        black_box((r, &ms_o8192));
    });
    println!("BENCH sum_medians                  med={sum:9.3} us");
}
