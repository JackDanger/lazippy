//! LZMA sliding-window dictionary (native).
//!
//! Ring-buffer window over the last `size` bytes plus the exact-size output
//! the caller accumulates. Matches against the window replicate LZMA
//! semantics: `dist` counts 1-based backwards (`dist == 0` is the byte just
//! written), overlapping copies behave as RLE just like the reference
//! decoder.

use crate::error::{LazippyError, LazippyResult};

/// The LZMA sliding-window dictionary used during decompression.
pub struct Dict {
    buf: Vec<u8>,
    /// Ring position of the *next* byte to write.
    pos: usize,
    /// Number of valid bytes in the window (capped at `size`).
    full: usize,
}

impl Dict {
    /// Create a new dictionary with the given capacity.
    pub fn new(size: usize) -> Self {
        Dict {
            buf: vec![0u8; size],
            pos: 0,
            full: 0,
        }
    }

    /// Size of the window in bytes.
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    /// Whether the window holds no bytes yet.
    pub fn is_empty(&self) -> bool {
        self.full == 0
    }

    /// The byte `dist` bytes back (`0` = most recently written). Returns 0
    /// for distances beyond the valid window, matching the reference
    /// decoder's tolerance for reads before the first real byte.
    #[inline(always)]
    pub fn get_byte(&self, dist: usize) -> u8 {
        // (pos + size - dist - 1) mod size — valid whenever dist < full.
        let size = self.buf.len();
        let idx = if dist >= self.pos {
            size + self.pos - dist - 1
        } else {
            self.pos - dist - 1
        };
        self.buf.get(idx).copied().unwrap_or(0)
    }

    /// Append a literal byte to the dictionary and output.
    pub fn push_literal(&mut self, byte: u8, output: &mut Vec<u8>) {
        self.buf[self.pos] = byte;
        self.pos += 1;
        if self.pos == self.buf.len() {
            self.pos = 0;
        }
        self.full = (self.full + 1).min(self.buf.len());
        output.push(byte);
    }

    /// Copy `length` bytes from `dist` bytes back to the output, advancing
    /// the window. `dist` follows LZMA match semantics (1-based distance as
    /// stored in the model, where `dist == 0` is the previous byte).
    ///
    /// # Errors
    /// Returns [`LazippyError::RangeCoder`] when `dist` exceeds the bytes
    /// decoded so far (a corrupt stream claims data that was never written).
    pub fn repeat(&mut self, dist: usize, len: usize, output: &mut Vec<u8>) -> LazippyResult<()> {
        if dist >= self.full {
            return Err(LazippyError::range_coder(format!(
                "distance {dist} exceeds available window ({})",
                self.full
            )));
        }
        let size = self.buf.len();
        let mut left = len;

        if dist < left {
            // Overlapping copy — an RLE run. Each byte pushed becomes the
            // source of the next, so byte-wise semantics are required.
            for _ in 0..left {
                let b = self.get_byte(dist);
                self.buf[self.pos] = b;
                self.pos += 1;
                if self.pos == size {
                    self.pos = 0;
                }
                self.full = (self.full + 1).min(size);
                output.push(b);
            }
        } else {
            // Non-overlapping: chunk-copy in ring-friendly pieces.
            let mut back = self.back_index(dist);
            while left > 0 {
                let run = left.min(size - back);
                output.extend_from_slice(&self.buf[back..back + run]);

                // Mirror the same bytes into the ring, honoring wrap on the
                // destination side.
                if self.pos + run <= size {
                    self.buf.copy_within(back..back + run, self.pos);
                    self.pos += run;
                    if self.pos == size {
                        self.pos = 0;
                    }
                } else {
                    let first = size - self.pos;
                    self.buf.copy_within(back..back + first, self.pos);
                    let rest = run - first;
                    let rest_back = back + first;
                    let rest_back = if rest_back == size { 0 } else { rest_back };
                    self.buf.copy_within(rest_back..rest_back + rest, 0);
                    self.pos = rest;
                }

                back += run;
                if back == size {
                    back = 0;
                }
                self.full = self.full.saturating_add(run).min(size);
                left -= run;
            }
        }
        Ok(())
    }

    /// Ring index of the byte `dist` bytes back (1-based), i.e. the byte
    /// written at absolute position `written - dist - 1`.
    fn back_index(&self, dist: usize) -> usize {
        let size = self.buf.len();
        if dist >= self.pos {
            size + self.pos - dist - 1
        } else {
            self.pos - dist - 1
        }
    }

    /// Append raw bytes (an LZMA2 uncompressed chunk) to the window and the
    /// output, mirroring the reference decoder's `copy_uncompressed`.
    pub fn copy_slice(&mut self, bytes: &[u8], output: &mut Vec<u8>) {
        let size = self.buf.len();
        let mut consumed = 0usize;
        while consumed < bytes.len() {
            let run = (size - self.pos).min(bytes.len() - consumed);
            let piece = &bytes[consumed..consumed + run];
            self.buf[self.pos..self.pos + run].copy_from_slice(piece);
            self.pos += run;
            if self.pos == size {
                self.pos = 0;
            }
            self.full = self.full.saturating_add(run).min(size);
            output.extend_from_slice(piece);
            consumed += run;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_accumulate_and_window_wraps() {
        let mut d = Dict::new(4);
        let mut out = Vec::new();
        for b in b"abcdefg" {
            d.push_literal(*b, &mut out);
        }
        assert_eq!(out, b"abcdefg");
        // window holds the last 4 bytes: d e f g
        assert_eq!(d.get_byte(0), b'g');
        assert_eq!(d.get_byte(1), b'f');
        assert_eq!(d.get_byte(2), b'e');
        assert_eq!(d.get_byte(3), b'd');
    }

    #[test]
    fn non_overlapping_repeat_copies_exact_bytes() {
        let mut d = Dict::new(8);
        let mut out = Vec::new();
        for b in b"ABCDEFGH" {
            d.push_literal(*b, &mut out);
        }
        // repeat 8 bytes from dist 7 (i.e. from the very first byte)
        d.repeat(7, 8, &mut out).unwrap();
        assert_eq!(&out[8..], b"ABCDEFGH");
        assert_eq!(d.get_byte(0), b'H');
        assert_eq!(d.get_byte(1), b'G');
    }

    #[test]
    fn overlapping_repeat_is_rle() {
        let mut d = Dict::new(8);
        let mut out = Vec::new();
        d.push_literal(b'x', &mut out);
        // dist 0: repeat the same byte 5 times
        d.repeat(0, 5, &mut out).unwrap();
        assert_eq!(out, b"xxxxxx");
    }

    #[test]
    fn distance_beyond_window_is_an_error() {
        let mut d = Dict::new(8);
        let mut out = Vec::new();
        d.push_literal(1, &mut out);
        let result = d.repeat(1, 2, &mut out);
        assert!(matches!(result, Err(LazippyError::RangeCoder(_))));
    }

    #[test]
    fn wrap_crossing_repeat_is_exact() {
        // Fill 8, consume a repeat that wraps the ring, and read it back.
        let mut d = Dict::new(8);
        let mut out = Vec::new();
        for i in 0..8u8 {
            d.push_literal(i, &mut out);
        }
        // dist 5 from the just-written window = bytes 2..8
        d.repeat(5, 6, &mut out).unwrap();
        assert_eq!(&out[8..], &[2, 3, 4, 5, 6, 7]);
        // now push two more literals and verify the ring window
        d.push_literal(17, &mut out);
        d.push_literal(18, &mut out);
        assert_eq!(d.get_byte(0), 18);
        assert_eq!(d.get_byte(1), 17);
        assert_eq!(d.get_byte(2), 7);
    }
}
