//! LZMA range coder — the probabilistic entropy coder at the heart of LZMA.
//!
//! The decoder is native as of Phase 2: it reads straight from an owned byte
//! slice with no `Read` plumbing. The encoder is still a stub; the Phase-1
//! `lzma-rust2` backend covers encoding until the native encoder lands.

pub mod decoder;
pub mod encoder;
