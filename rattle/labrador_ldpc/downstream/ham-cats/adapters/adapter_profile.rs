//! Nanosecond timing instrumentation for Gate P kernel share `f`.
//!
//! Wraps stock `labrador-ldpc` `encode` (`u8`), `decode_bf`, and `decode_ms`
//! without altering any computation.

use std::sync::atomic::{AtomicU64, Ordering};

static ENCODE_NS: AtomicU64 = AtomicU64::new(0);
static ENCODE_CALLS: AtomicU64 = AtomicU64::new(0);
static DECODE_BF_NS: AtomicU64 = AtomicU64::new(0);
static DECODE_BF_CALLS: AtomicU64 = AtomicU64::new(0);
static DECODE_MS_NS: AtomicU64 = AtomicU64::new(0);
static DECODE_MS_CALLS: AtomicU64 = AtomicU64::new(0);

#[inline(always)]
pub(crate) fn record_encode(ns: u64) {
    ENCODE_NS.fetch_add(ns, Ordering::Relaxed);
    ENCODE_CALLS.fetch_add(1, Ordering::Relaxed);
}

#[inline(always)]
pub(crate) fn record_decode_bf(ns: u64) {
    DECODE_BF_NS.fetch_add(ns, Ordering::Relaxed);
    DECODE_BF_CALLS.fetch_add(1, Ordering::Relaxed);
}

#[inline(always)]
pub(crate) fn record_decode_ms(ns: u64) {
    DECODE_MS_NS.fetch_add(ns, Ordering::Relaxed);
    DECODE_MS_CALLS.fetch_add(1, Ordering::Relaxed);
}

/// Reset Gate P profiling counters.
#[no_mangle]
pub extern "C" fn labrador_profile_reset() {
    ENCODE_NS.store(0, Ordering::Relaxed);
    ENCODE_CALLS.store(0, Ordering::Relaxed);
    DECODE_BF_NS.store(0, Ordering::Relaxed);
    DECODE_BF_CALLS.store(0, Ordering::Relaxed);
    DECODE_MS_NS.store(0, Ordering::Relaxed);
    DECODE_MS_CALLS.store(0, Ordering::Relaxed);
}

/// Read Gate P profiling counters: (encode_ns, encode_calls, bf_ns, bf_calls, ms_ns, ms_calls).
#[no_mangle]
pub extern "C" fn labrador_profile_read(
    encode_ns: *mut u64,
    encode_calls: *mut u64,
    bf_ns: *mut u64,
    bf_calls: *mut u64,
    ms_ns: *mut u64,
    ms_calls: *mut u64,
) {
    unsafe {
        *encode_ns = ENCODE_NS.load(Ordering::Relaxed);
        *encode_calls = ENCODE_CALLS.load(Ordering::Relaxed);
        *bf_ns = DECODE_BF_NS.load(Ordering::Relaxed);
        *bf_calls = DECODE_BF_CALLS.load(Ordering::Relaxed);
        *ms_ns = DECODE_MS_NS.load(Ordering::Relaxed);
        *ms_calls = DECODE_MS_CALLS.load(Ordering::Relaxed);
    }
}
