//! Pure-Rust GEDK port of `adamgreig/labrador-ldpc` (CCSDS LDPC FEC).

pub mod dsp;
pub(crate) mod fast_rust;
pub(crate) mod ldpc_core;
pub mod rattle_bridge;
pub mod ui;

pub use dsp::*;
pub use ui::LabradorLdpcView;
