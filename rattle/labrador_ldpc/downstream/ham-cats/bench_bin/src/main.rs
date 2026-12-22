//! Persistent benchmark & parity worker for `labrador-ldpc` -> `ham-cats` downstream demo.
//!
//! Uses unmodified `ham-cats` 0.3.1 (with `[patch.crates-io]` swapping only `labrador-ldpc`)
//! and measures Gates R, P, and M with Linux user-space `perf_event_open` hardware counters.

use half::f16;
use ham_cats::{
    buffer::Buffer,
    identity::Identity,
    packet::Packet,
    whisker::{Gps, Identification, NodeInfoBuilder, PastHop, Route, Timestamp},
};
use labrador_ldpc::LDPCCode;
use std::fs::File;
use std::hint::black_box;
use std::io::{self, BufRead, Write};
use std::time::Instant;

#[cfg(feature = "profile_arm")]
extern "C" {
    fn labrador_profile_reset();
    fn labrador_profile_read(
        encode_ns: *mut u64,
        encode_calls: *mut u64,
        bf_ns: *mut u64,
        bf_calls: *mut u64,
        ms_ns: *mut u64,
        ms_calls: *mut u64,
    );
}

// ---------------------------------------------------------------------------
// Linux user-space perf_event_open hardware PMU counters (cycles + instructions)
// ---------------------------------------------------------------------------
extern "C" {
    #[link_name = "syscall"]
    fn libc_syscall(num: i64, ...) -> i64;
    #[link_name = "ioctl"]
    fn libc_ioctl(fd: i32, request: u64, ...) -> i32;
    #[link_name = "read"]
    fn libc_read(fd: i32, buf: *mut std::ffi::c_void, count: usize) -> isize;
    #[link_name = "close"]
    fn libc_close(fd: i32) -> i32;
}

const SYS_PERF_EVENT_OPEN: i64 = 298;
const PERF_TYPE_HARDWARE: u32 = 0;
const PERF_COUNT_HW_CPU_CYCLES: u64 = 0;
const PERF_COUNT_HW_INSTRUCTIONS: u64 = 1;
const PERF_EVENT_IOC_ENABLE: u64 = 0x2400;
const PERF_EVENT_IOC_DISABLE: u64 = 0x2401;
const PERF_EVENT_IOC_RESET: u64 = 0x2403;

struct PerfCounters {
    fd_cycles: i32,
    fd_insns: i32,
}

impl PerfCounters {
    fn open_one(config: u64) -> i32 {
        let mut attr = [0u8; 128];
        attr[0..4].copy_from_slice(&PERF_TYPE_HARDWARE.to_ne_bytes());
        attr[4..8].copy_from_slice(&128u32.to_ne_bytes());
        attr[8..16].copy_from_slice(&config.to_ne_bytes());
        // disabled=1 (bit 0), exclude_kernel=1 (bit 5), exclude_hv=1 (bit 6)
        let flags: u64 = (1 << 0) | (1 << 5) | (1 << 6);
        attr[40..48].copy_from_slice(&flags.to_ne_bytes());
        let fd = unsafe {
            libc_syscall(
                SYS_PERF_EVENT_OPEN,
                attr.as_ptr(),
                0i32,
                -1i32,
                -1i32,
                0u64,
            )
        };
        if fd >= 0 {
            fd as i32
        } else {
            -1
        }
    }

    fn new() -> Self {
        Self {
            fd_cycles: Self::open_one(PERF_COUNT_HW_CPU_CYCLES),
            fd_insns: Self::open_one(PERF_COUNT_HW_INSTRUCTIONS),
        }
    }

    fn start(&self) {
        unsafe {
            if self.fd_cycles >= 0 {
                libc_ioctl(self.fd_cycles, PERF_EVENT_IOC_RESET, 0i32);
                libc_ioctl(self.fd_cycles, PERF_EVENT_IOC_ENABLE, 0i32);
            }
            if self.fd_insns >= 0 {
                libc_ioctl(self.fd_insns, PERF_EVENT_IOC_RESET, 0i32);
                libc_ioctl(self.fd_insns, PERF_EVENT_IOC_ENABLE, 0i32);
            }
        }
    }

    fn stop(&self) -> (Option<u64>, Option<u64>) {
        let mut cyc = None;
        let mut ins = None;
        unsafe {
            if self.fd_cycles >= 0 {
                libc_ioctl(self.fd_cycles, PERF_EVENT_IOC_DISABLE, 0i32);
                let mut v = 0u64;
                if libc_read(self.fd_cycles, (&mut v as *mut u64) as *mut std::ffi::c_void, 8) == 8 {
                    cyc = Some(v);
                }
            }
            if self.fd_insns >= 0 {
                libc_ioctl(self.fd_insns, PERF_EVENT_IOC_DISABLE, 0i32);
                let mut v = 0u64;
                if libc_read(self.fd_insns, (&mut v as *mut u64) as *mut std::ffi::c_void, 8) == 8 {
                    ins = Some(v);
                }
            }
        }
        (cyc, ins)
    }
}

impl Drop for PerfCounters {
    fn drop(&mut self) {
        unsafe {
            if self.fd_cycles >= 0 {
                libc_close(self.fd_cycles);
            }
            if self.fd_insns >= 0 {
                libc_close(self.fd_insns);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Deterministic xorshift64 PRNG
// ---------------------------------------------------------------------------
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    #[inline]
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn fill_bytes(&mut self, dst: &mut [u8]) {
        for b in dst.iter_mut() {
            *b = (self.next_u64() >> 24) as u8;
        }
    }

    /// Approximate Gaussian noise via sum of 4 uniform centered samples (range roughly [-1, 1]).
    fn next_noise_scaled(&mut self, amp: i32) -> i32 {
        let mut s = 0i32;
        for _ in 0..4 {
            let u = ((self.next_u64() >> 48) as i32) - 32768;
            s += u;
        }
        // s in [-131072, 131072], std dev ~ 37837
        ((s as i64 * amp as i64) >> 17) as i32
    }
}

// ---------------------------------------------------------------------------
// Realistic CATS packet construction & channel simulation
// ---------------------------------------------------------------------------
fn build_cats_packet(kind: usize, idx: usize) -> Vec<u8> {
    let mut backing = [0u8; 4096];
    let mut pkt = Packet::new(&mut backing);

    let calls = [
        "VE3CAT", "W1AW", "VA3SCD", "K6CAT", "N0CALL", "G4XYZ", "JA1ABC", "DL2DEF",
    ];
    let call = calls[idx % calls.len()];
    let ssid = (idx % 16) as u8;
    pkt.add_identification(Identification::new(call, ssid, (100 + idx % 50) as u16).unwrap())
        .unwrap();
    pkt.add_timestamp(Timestamp::new(1_734_800_000 + (idx as u64) * 37).unwrap())
        .unwrap();
    pkt.add_gps(Gps::new(
        43.4643 + (idx as f64) * 0.001,
        -80.5204 - (idx as f64) * 0.001,
        f16::from_f32(325.0 + (idx as f32) * 1.5),
        5,
        (idx as f64 * 17.0) % 360.0,
        f16::from_f32(12.5),
    ))
    .unwrap();

    let mut route = Route::new(6);
    route
        .push_past(PastHop::new(Identity::new("VE3DIG", 1), Some(-72.0)))
        .unwrap();
    if kind >= 1 {
        route
            .push_past(PastHop::new(Identity::new("VA3RPT", 2), Some(-85.0)))
            .unwrap();
    }
    pkt.add_route(route).unwrap();

    pkt.add_node_info(
        NodeInfoBuilder::default()
            .hardware_id(0xCA75)
            .software_id(0x31)
            .uptime(86_400 + (idx as u32) * 120)
            .antenna_height(15)
            .antenna_gain(6.0)
            .tx_power(37.0)
            .voltage(13.8)
            .xcvr_temperature(24)
            .battery_charge(92.0)
            .build(),
    )
    .unwrap();

    // Target payload sizes:
    // kind 0 (short beacon):  ~150 B -> TM2048 + TC128
    // kind 1 (medium telem):  ~600 B -> TM8192 + TC512 + TC256 + TC128
    // kind 2 (large message): ~1600 B -> 3 x TM8192 + TC512 + TC256 + TC128
    let target_comment_len = match kind {
        0 => 90,
        1 => 540,
        _ => 1540,
    };
    let mut comment = String::with_capacity(target_comment_len + 64);
    let mut seq = 0usize;
    while comment.len() < target_comment_len {
        let seg = format!(
            "[CATS#{:02}:{:02}] WX 21C 1013hPa WIND 12kt NW BAT 13.8V SNR +6.4dB; ",
            idx, seq
        );
        comment.push_str(&seg);
        seq += 1;
    }
    comment.truncate(target_comment_len);
    pkt.add_comment(&comment).unwrap();

    pkt.encode().to_vec()
}

/// Convert hard frame bytes (excluding 2-byte length prefix) into noisy `i16` LLRs
/// (positive = 0 bit, negative = 1 bit), with ~3.5% channel bit flip rate (well within LDPC MS capacity).
fn bytes_to_noisy_llrs_i16(frame_no_len: &[u8], rng: &mut Rng, noise_amp: i32) -> Vec<i16> {
    let mut llrs = Vec::with_capacity(frame_no_len.len() * 8);
    let signal: i32 = 256;
    for &byte in frame_no_len {
        for bit_i in 0..8 {
            let bit = (byte >> (7 - bit_i)) & 1;
            let ideal = if bit == 1 { -signal } else { signal };
            let noisy = (ideal + rng.next_noise_scaled(noise_amp)).clamp(-4096, 4096) as i16;
            // Avoid exact 0 to keep clean channel semantics
            llrs.push(if noisy == 0 {
                if bit == 1 { -1 } else { 1 }
            } else {
                noisy
            });
        }
    }
    llrs
}

/// Flip a controlled number of scattered bits in a frame (for hard bit-flipping decode).
fn corrupt_frame_hard(frame_no_len: &[u8], rng: &mut Rng, flips: usize) -> Vec<u8> {
    let mut out = frame_no_len.to_vec();
    let total_bits = out.len() * 8;
    // Keep the trailing 2-byte LDPC length field intact (last 16 bits after uninterleave)
    // by only flipping bits in the first 80% of the interleaved frame.
    let usable_bits = (total_bits * 4) / 5;
    for _ in 0..flips {
        let b = (rng.next_u64() as usize) % usable_bits;
        out[b / 8] ^= 1 << (7 - (b % 8));
    }
    out
}

// ---------------------------------------------------------------------------
// Pre-generated deterministic fixture set (shared across all arms)
// ---------------------------------------------------------------------------
struct Fixtures {
    // Gate R
    tm2048_msgs: Vec<[u8; 128]>,
    tm8192_msgs: Vec<[u8; 512]>,
    tm2048_bf_rx: Vec<[u8; 256]>,
    tm8192_bf_rx: Vec<[u8; 1024]>,
    tm2048_ms_llrs: Vec<Vec<i16>>,
    tm8192_ms_llrs: Vec<Vec<i16>>,

    // Gate M: large packets (32 x ~1600 B)
    large_raw_packets: Vec<Vec<u8>>,
    large_hard_noisy_frames: Vec<Vec<u8>>,
    large_soft_noisy_llrs: Vec<Vec<i16>>,

    // Gate M: mixed stream (32 packets: 16 short, 10 medium, 6 large)
    mixed_raw_packets: Vec<Vec<u8>>,
    mixed_llr_noise: Vec<Vec<i16>>, // pre-generated additive noise per frame bit
}

impl Fixtures {
    fn build() -> Self {
        let mut rng = Rng::new(0xC0FF_EE20_2612_2101);

        // Gate R: TM2048 & TM8192
        let mut tm2048_msgs = Vec::with_capacity(200);
        for _ in 0..200 {
            let mut m = [0u8; 128];
            rng.fill_bytes(&mut m);
            tm2048_msgs.push(m);
        }
        let mut tm8192_msgs = Vec::with_capacity(50);
        for _ in 0..50 {
            let mut m = [0u8; 512];
            rng.fill_bytes(&mut m);
            tm8192_msgs.push(m);
        }

        let mut tm2048_bf_rx = Vec::with_capacity(100);
        for i in 0..100 {
            let mut cw = [0u8; 256];
            LDPCCode::TM2048.copy_encode(&tm2048_msgs[i], &mut cw);
            // Flip 4 bits
            for _ in 0..4 {
                let b = (rng.next_u64() as usize) % 2048;
                cw[b / 8] ^= 1 << (7 - (b % 8));
            }
            tm2048_bf_rx.push(cw);
        }

        let mut tm8192_bf_rx = Vec::with_capacity(50);
        for i in 0..50 {
            let mut cw = [0u8; 1024];
            LDPCCode::TM8192.copy_encode(&tm8192_msgs[i], &mut cw);
            // Flip 10 bits
            for _ in 0..10 {
                let b = (rng.next_u64() as usize) % 8192;
                cw[b / 8] ^= 1 << (7 - (b % 8));
            }
            tm8192_bf_rx.push(cw);
        }

        let mut tm2048_ms_llrs = Vec::with_capacity(50);
        for i in 0..50 {
            let mut cw = [0u8; 256];
            LDPCCode::TM2048.copy_encode(&tm2048_msgs[i], &mut cw);
            // noise_amp=520 with signal=256 gives realistic moderate-SNR AWGN LLRs (~3-5 iters)
            tm2048_ms_llrs.push(bytes_to_noisy_llrs_i16(&cw, &mut rng, 520));
        }

        let mut tm8192_ms_llrs = Vec::with_capacity(20);
        for i in 0..20 {
            let mut cw = [0u8; 1024];
            LDPCCode::TM8192.copy_encode(&tm8192_msgs[i], &mut cw);
            tm8192_ms_llrs.push(bytes_to_noisy_llrs_i16(&cw, &mut rng, 540));
        }

        // Gate M: 32 large CATS packets (~1600 B)
        let mut large_raw_packets = Vec::with_capacity(32);
        let mut large_hard_noisy_frames = Vec::with_capacity(32);
        let mut large_soft_noisy_llrs = Vec::with_capacity(32);
        for i in 0..32 {
            let raw = build_cats_packet(2, i);
            let mut pkt_buf = [0u8; 4096];
            let mut b = Buffer::new_empty(&mut pkt_buf);
            b.try_extend_from_slice(&raw).unwrap();
            let pkt = Packet::decode(b).unwrap();
            let mut enc_buf = [0u8; 4096];
            let mut enc = Buffer::new_empty(&mut enc_buf);
            pkt.fully_encode(&mut enc).unwrap();
            let frame_no_len = &enc[2..];

            // Hard noisy frame (6 scattered bit flips, reliably corrected by decode_bf)
            let hard_rx = corrupt_frame_hard(frame_no_len, &mut rng, 6);
            // Soft noisy LLRs (~2% channel BER, retrying if an unprotected 16-bit length bit flips)
            let soft_llrs = loop {
                let cand = bytes_to_noisy_llrs_i16(frame_no_len, &mut rng, 460);
                let mut probe = cand.clone();
                let mut out_buf = [0u8; 4096];
                if let Ok(p) = Packet::<4096>::fully_decode_soft::<{ 4096 * 8 }, i16>(&mut probe, &mut out_buf) {
                    if p.encode() == raw.as_slice() {
                        break cand;
                    }
                }
            };

            large_raw_packets.push(raw);
            large_hard_noisy_frames.push(hard_rx);
            large_soft_noisy_llrs.push(soft_llrs);
        }

        // Gate M: 32 mixed CATS packets (16 short, 10 medium, 6 large)
        let mut mixed_raw_packets = Vec::with_capacity(32);
        let mut mixed_llr_noise = Vec::with_capacity(32);
        for i in 0..32 {
            let kind = if i < 16 {
                0
            } else if i < 26 {
                1
            } else {
                2
            };
            let raw = build_cats_packet(kind, i + 100);
            // Pre-generate additive LLR noise verified not to flip the unprotected 16-bit length field
            let mut pkt_buf = [0u8; 4096];
            let mut b = Buffer::new_empty(&mut pkt_buf);
            b.try_extend_from_slice(&raw).unwrap();
            let pkt = Packet::decode(b).unwrap();
            let mut enc_buf = [0u8; 4096];
            let mut enc = Buffer::new_empty(&mut enc_buf);
            pkt.fully_encode(&mut enc).unwrap();
            let nbits = (enc.len() - 2) * 8;
            let noise = loop {
                let mut cand = Vec::with_capacity(nbits);
                let mut soft = Vec::with_capacity(nbits);
                for &byte in &enc[2..] {
                    for bpos in 0..8 {
                        let bit = (byte >> (7 - bpos)) & 1;
                        let ideal: i16 = if bit == 1 { -256 } else { 256 };
                        let n = rng.next_noise_scaled(440) as i16;
                        cand.push(n);
                        let v = ideal.saturating_add(n);
                        soft.push(if v == 0 { if bit == 1 { -1 } else { 1 } } else { v });
                    }
                }
                let mut out_buf = [0u8; 4096];
                if let Ok(rx) = Packet::<4096>::fully_decode_soft::<{ 4096 * 8 }, i16>(&mut soft, &mut out_buf) {
                    if rx.encode() == raw.as_slice() {
                        break cand;
                    }
                }
            };
            mixed_raw_packets.push(raw);
            mixed_llr_noise.push(noise);
        }

        Self {
            tm2048_msgs,
            tm8192_msgs,
            tm2048_bf_rx,
            tm8192_bf_rx,
            tm2048_ms_llrs,
            tm8192_ms_llrs,
            large_raw_packets,
            large_hard_noisy_frames,
            large_soft_noisy_llrs,
            mixed_raw_packets,
            mixed_llr_noise,
        }
    }
}

struct RunResult {
    packets: usize,
    payload_bytes: usize,
    checksum: u64,
    dump: Vec<u8>,
}

fn fnv1a_update(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn run_workload(name: &str, fx: &Fixtures, capture_dump: bool) -> Result<RunResult, String> {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut dump = Vec::new();

    match name {
        "gate_r_encode_tm2048" => {
            let mut cw = [0u8; 256];
            for msg in &fx.tm2048_msgs {
                LDPCCode::TM2048.copy_encode(black_box(msg), black_box(&mut cw));
                h = fnv1a_update(h, &cw);
                if capture_dump {
                    dump.extend_from_slice(&cw);
                }
            }
            Ok(RunResult {
                packets: fx.tm2048_msgs.len(),
                payload_bytes: fx.tm2048_msgs.len() * 128,
                checksum: h,
                dump,
            })
        }
        "gate_r_encode_tm8192" => {
            let mut cw = [0u8; 1024];
            for msg in &fx.tm8192_msgs {
                LDPCCode::TM8192.copy_encode(black_box(msg), black_box(&mut cw));
                h = fnv1a_update(h, &cw);
                if capture_dump {
                    dump.extend_from_slice(&cw);
                }
            }
            Ok(RunResult {
                packets: fx.tm8192_msgs.len(),
                payload_bytes: fx.tm8192_msgs.len() * 512,
                checksum: h,
                dump,
            })
        }
        "gate_r_decode_bf_tm2048" => {
            let mut out = [0u8; LDPCCode::TM2048.output_len()];
            let mut work = [0u8; LDPCCode::TM2048.decode_bf_working_len()];
            for (i, rx) in fx.tm2048_bf_rx.iter().enumerate() {
                let (ok, iters) =
                    LDPCCode::TM2048.decode_bf(black_box(rx), &mut out, &mut work, 16);
                assert!(ok, "gate_r_decode_bf_tm2048 failed on item {i}");
                assert_eq!(&out[..128], &fx.tm2048_msgs[i][..]);
                h = fnv1a_update(h, &out[..128]);
                h = fnv1a_update(h, &(iters as u64).to_le_bytes());
                if capture_dump {
                    dump.extend_from_slice(&out[..128]);
                    dump.extend_from_slice(&(iters as u32).to_le_bytes());
                }
            }
            Ok(RunResult {
                packets: fx.tm2048_bf_rx.len(),
                payload_bytes: fx.tm2048_bf_rx.len() * 128,
                checksum: h,
                dump,
            })
        }
        "gate_r_decode_bf_tm8192" => {
            let mut out = [0u8; LDPCCode::TM8192.output_len()];
            let mut work = [0u8; LDPCCode::TM8192.decode_bf_working_len()];
            for (i, rx) in fx.tm8192_bf_rx.iter().enumerate() {
                let (ok, iters) =
                    LDPCCode::TM8192.decode_bf(black_box(rx), &mut out, &mut work, 16);
                assert!(ok, "gate_r_decode_bf_tm8192 failed on item {i}");
                assert_eq!(&out[..512], &fx.tm8192_msgs[i][..]);
                h = fnv1a_update(h, &out[..512]);
                h = fnv1a_update(h, &(iters as u64).to_le_bytes());
                if capture_dump {
                    dump.extend_from_slice(&out[..512]);
                    dump.extend_from_slice(&(iters as u32).to_le_bytes());
                }
            }
            Ok(RunResult {
                packets: fx.tm8192_bf_rx.len(),
                payload_bytes: fx.tm8192_bf_rx.len() * 512,
                checksum: h,
                dump,
            })
        }
        "gate_r_decode_ms_tm2048" => {
            let mut out = [0u8; LDPCCode::TM2048.output_len()];
            let mut work = vec![0i16; LDPCCode::TM2048.decode_ms_working_len()];
            let mut work_u8 = [0u8; LDPCCode::TM2048.decode_ms_working_u8_len()];
            for (i, llrs) in fx.tm2048_ms_llrs.iter().enumerate() {
                let (ok, iters) = LDPCCode::TM2048.decode_ms(
                    black_box(llrs),
                    &mut out,
                    &mut work,
                    &mut work_u8,
                    16,
                );
                assert!(ok, "gate_r_decode_ms_tm2048 failed on item {i}");
                assert_eq!(&out[..128], &fx.tm2048_msgs[i][..]);
                h = fnv1a_update(h, &out[..128]);
                h = fnv1a_update(h, &(iters as u64).to_le_bytes());
                if capture_dump {
                    dump.extend_from_slice(&out[..128]);
                    dump.extend_from_slice(&(iters as u32).to_le_bytes());
                }
            }
            Ok(RunResult {
                packets: fx.tm2048_ms_llrs.len(),
                payload_bytes: fx.tm2048_ms_llrs.len() * 128,
                checksum: h,
                dump,
            })
        }
        "gate_r_decode_ms_tm8192" => {
            let mut out = [0u8; LDPCCode::TM8192.output_len()];
            let mut work = vec![0i16; LDPCCode::TM8192.decode_ms_working_len()];
            let mut work_u8 = [0u8; LDPCCode::TM8192.decode_ms_working_u8_len()];
            for (i, llrs) in fx.tm8192_ms_llrs.iter().enumerate() {
                let (ok, iters) = LDPCCode::TM8192.decode_ms(
                    black_box(llrs),
                    &mut out,
                    &mut work,
                    &mut work_u8,
                    16,
                );
                assert!(ok, "gate_r_decode_ms_tm8192 failed on item {i}");
                assert_eq!(&out[..512], &fx.tm8192_msgs[i][..]);
                h = fnv1a_update(h, &out[..512]);
                h = fnv1a_update(h, &(iters as u64).to_le_bytes());
                if capture_dump {
                    dump.extend_from_slice(&out[..512]);
                    dump.extend_from_slice(&(iters as u32).to_le_bytes());
                }
            }
            Ok(RunResult {
                packets: fx.tm8192_ms_llrs.len(),
                payload_bytes: fx.tm8192_ms_llrs.len() * 512,
                checksum: h,
                dump,
            })
        }

        // -------------------------------------------------------------------
        // Gate M: End-to-End Unmodified `ham-cats` API
        // -------------------------------------------------------------------
        "cats_encode_large" => {
            let mut total_payload = 0usize;
            for raw in &fx.large_raw_packets {
                total_payload += raw.len();
                let mut pkt_buf = [0u8; 4096];
                let mut b = Buffer::new_empty(&mut pkt_buf);
                b.try_extend_from_slice(black_box(raw)).unwrap();
                let pkt = Packet::decode(b).unwrap();
                let mut enc_buf = [0u8; 4096];
                let mut enc = Buffer::new_empty(&mut enc_buf);
                pkt.fully_encode(&mut enc).unwrap();
                h = fnv1a_update(h, &enc);
                if capture_dump {
                    dump.extend_from_slice(&enc);
                }
            }
            Ok(RunResult {
                packets: fx.large_raw_packets.len(),
                payload_bytes: total_payload,
                checksum: h,
                dump,
            })
        }
        "cats_decode_hard_noisy" => {
            let mut total_payload = 0usize;
            for (i, frame) in fx.large_hard_noisy_frames.iter().enumerate() {
                let mut out_buf = [0u8; 4096];
                let pkt: Packet<4096> = Packet::fully_decode(black_box(frame), &mut out_buf)
                    .expect("cats_decode_hard_noisy failed");
                let enc = pkt.encode();
                assert_eq!(enc, fx.large_raw_packets[i].as_slice());
                total_payload += enc.len();
                h = fnv1a_update(h, enc);
                if capture_dump {
                    dump.extend_from_slice(enc);
                }
            }
            Ok(RunResult {
                packets: fx.large_hard_noisy_frames.len(),
                payload_bytes: total_payload,
                checksum: h,
                dump,
            })
        }
        "cats_decode_soft_i16_noisy" => {
            let mut total_payload = 0usize;
            let mut scratch_llrs = Vec::with_capacity(4096 * 8);
            for (i, llrs) in fx.large_soft_noisy_llrs.iter().enumerate() {
                scratch_llrs.clear();
                scratch_llrs.extend_from_slice(llrs);
                let mut out_buf = [0u8; 4096];
                let pkt: Packet<4096> = Packet::fully_decode_soft::<{ 4096 * 8 }, i16>(
                    black_box(&mut scratch_llrs),
                    &mut out_buf,
                )
                .expect("cats_decode_soft_i16_noisy failed");
                let enc = pkt.encode();
                assert_eq!(enc, fx.large_raw_packets[i].as_slice());
                total_payload += enc.len();
                h = fnv1a_update(h, enc);
                if capture_dump {
                    dump.extend_from_slice(enc);
                }
            }
            Ok(RunResult {
                packets: fx.large_soft_noisy_llrs.len(),
                payload_bytes: total_payload,
                checksum: h,
                dump,
            })
        }
        "cats_roundtrip_mixed_soft" => {
            let mut total_payload = 0usize;
            let mut soft = Vec::with_capacity(4096 * 8);
            for (i, raw) in fx.mixed_raw_packets.iter().enumerate() {
                total_payload += raw.len();
                let mut pkt_buf = [0u8; 4096];
                let mut b = Buffer::new_empty(&mut pkt_buf);
                b.try_extend_from_slice(black_box(raw)).unwrap();
                let pkt = Packet::decode(b).unwrap();
                let mut enc_buf = [0u8; 4096];
                let mut enc = Buffer::new_empty(&mut enc_buf);
                pkt.fully_encode(&mut enc).unwrap();

                // Quantized soft demodulation with pre-generated AWGN noise
                soft.clear();
                let noise = &fx.mixed_llr_noise[i];
                let mut bit_idx = 0usize;
                for &byte in &enc[2..] {
                    for bpos in 0..8 {
                        let bit = (byte >> (7 - bpos)) & 1;
                        let ideal: i16 = if bit == 1 { -256 } else { 256 };
                        let n = noise[bit_idx];
                        let v = ideal.saturating_add(n);
                        soft.push(if v == 0 { if bit == 1 { -1 } else { 1 } } else { v });
                        bit_idx += 1;
                    }
                }

                let mut out_buf = [0u8; 4096];
                let rx_pkt: Packet<4096> = Packet::fully_decode_soft::<{ 4096 * 8 }, i16>(
                    black_box(&mut soft),
                    &mut out_buf,
                )
                .expect("cats_roundtrip_mixed_soft failed");
                let dec = rx_pkt.encode();
                assert_eq!(dec, raw.as_slice());
                h = fnv1a_update(h, &enc);
                h = fnv1a_update(h, dec);
                if capture_dump {
                    dump.extend_from_slice(&enc);
                    dump.extend_from_slice(dec);
                }
            }
            Ok(RunResult {
                packets: fx.mixed_raw_packets.len(),
                payload_bytes: total_payload,
                checksum: h,
                dump,
            })
        }
        "cats_semi_crc_only" => {
            // Untouched control: CRC-16/X.25 + whisker parsing/UTF-8 validation, ZERO LDPC calls.
            let mut total_payload = 0usize;
            for _rep in 0..8 {
                for raw in &fx.large_raw_packets {
                    total_payload += raw.len();
                    let mut pkt_buf = [0u8; 4096];
                    let mut b = Buffer::new_empty(&mut pkt_buf);
                    b.try_extend_from_slice(black_box(raw)).unwrap();
                    let pkt = Packet::decode(b).unwrap();
                    let semi = pkt.semi_encode().unwrap();
                    let rx = Packet::semi_decode(semi).unwrap();
                    let dec = rx.encode();
                    assert_eq!(dec, raw.as_slice());
                    h = fnv1a_update(h, dec);
                    if capture_dump {
                        dump.extend_from_slice(dec);
                    }
                }
            }
            Ok(RunResult {
                packets: fx.large_raw_packets.len() * 8,
                payload_bytes: total_payload,
                checksum: h,
                dump,
            })
        }
        _ => Err(format!("unknown workload: {name}")),
    }
}

fn main() {
    let arm = option_env!("BENCH_ARM_NAME").unwrap_or("unknown");
    let fx = Fixtures::build();
    let pmu = PerfCounters::new();

    let stdin = io::stdin();
    let mut stdout = io::stdout();

    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.is_empty() {
            continue;
        }
        match parts[0] {
            "INFO" => {
                writeln!(
                    stdout,
                    "{{\"arm\":\"{}\",\"pid\":{}}}",
                    arm,
                    std::process::id()
                )
                .unwrap();
                stdout.flush().unwrap();
            }
            "RUN" if parts.len() >= 2 => {
                let wl = parts[1];
                pmu.start();
                let t0 = Instant::now();
                let res = run_workload(wl, &fx, false).unwrap();
                let elapsed_ns = t0.elapsed().as_nanos() as u64;
                let (cyc, ins) = pmu.stop();
                let cyc_s = cyc.map_or("null".to_string(), |v| v.to_string());
                let ins_s = ins.map_or("null".to_string(), |v| v.to_string());
                writeln!(
                    stdout,
                    "{{\"elapsed_ns\":{},\"cycles\":{},\"instructions\":{},\"packets\":{},\"payload_bytes\":{},\"checksum\":\"{:016x}\"}}",
                    elapsed_ns, cyc_s, ins_s, res.packets, res.payload_bytes, res.checksum
                )
                .unwrap();
                stdout.flush().unwrap();
            }
            "PARITY" if parts.len() >= 3 => {
                let wl = parts[1];
                let out_path = parts[2];
                let res = run_workload(wl, &fx, true).unwrap();
                let mut f = File::create(out_path).unwrap();
                f.write_all(&res.dump).unwrap();
                writeln!(
                    stdout,
                    "{{\"bytes\":{},\"checksum\":\"{:016x}\",\"packets\":{}}}",
                    res.dump.len(),
                    res.checksum,
                    res.packets
                )
                .unwrap();
                stdout.flush().unwrap();
            }
            "PROFILE" if parts.len() >= 2 => {
                let wl = parts[1];
                #[cfg(feature = "profile_arm")]
                unsafe {
                    labrador_profile_reset();
                }
                let t0 = Instant::now();
                let res = run_workload(wl, &fx, false).unwrap();
                let elapsed_ns = t0.elapsed().as_nanos() as u64;
                #[cfg(feature = "profile_arm")]
                let (enc_ns, enc_c, bf_ns, bf_c, ms_ns, ms_c) = {
                    let (mut a, mut b, mut c, mut d, mut e, mut f) = (0, 0, 0, 0, 0, 0);
                    unsafe {
                        labrador_profile_read(&mut a, &mut b, &mut c, &mut d, &mut e, &mut f);
                    }
                    (a, b, c, d, e, f)
                };
                #[cfg(not(feature = "profile_arm"))]
                let (enc_ns, enc_c, bf_ns, bf_c, ms_ns, ms_c) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64);

                writeln!(
                    stdout,
                    "{{\"elapsed_ns\":{},\"encode_ns\":{},\"encode_calls\":{},\"bf_ns\":{},\"bf_calls\":{},\"ms_ns\":{},\"ms_calls\":{},\"checksum\":\"{:016x}\"}}",
                    elapsed_ns, enc_ns, enc_c, bf_ns, bf_c, ms_ns, ms_c, res.checksum
                )
                .unwrap();
                stdout.flush().unwrap();
            }
            "QUIT" => break,
            _ => {
                writeln!(stdout, "{{\"error\":\"unknown command\"}}").unwrap();
                stdout.flush().unwrap();
            }
        }
    }
}
