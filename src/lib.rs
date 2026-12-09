//! lazippy — Pure-Rust LZMA (Lempel-Ziv-Markov chain Algorithm), part of the 8z umbrella.
//!
//! Decoding is native (`decode`, `range_coder`) and encoding now runs on the
//! native path too: `enc` (range coder + greedy parse) backs `encode`, with
//! the Phase-1 `lzma-rust2` wrapper (`encode`) kept as the fallback for
//! regimes the native v1 explicitly rejects; see STATUS.md.

#![deny(unsafe_op_in_unsafe_fn)]

pub mod decode;
pub mod enc;
pub mod encode;
pub mod error;
#[cfg(feature = "ffi-anchor")]
pub mod ffi_anchor;
pub mod range_coder;

#[cfg(test)]
mod tests;
