//! lazippy — Pure-Rust LZMA (Lempel-Ziv-Markov chain Algorithm), part of the 8z umbrella.
//!
//! Decoding is native (`decode`, `range_coder`); encoding still runs through
//! the Phase-1 `lzma-rust2` wrapper (`encode`). A native encoder prototype
//! (`enc`, range coder + greedy parse) lives alongside it, not wired into
//! production; see STATUS.md.

#![deny(unsafe_op_in_unsafe_fn)]

pub mod decode;
pub mod enc;
pub mod encode;
pub mod error;
pub mod range_coder;

#[cfg(test)]
mod tests;
