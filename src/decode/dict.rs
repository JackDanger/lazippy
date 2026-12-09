//! LZMA sliding-window dictionary (native).
//!
//! Ring-buffer window over the last `size` bytes. Matches against the window
//! replicate LZMA semantics: `dist` counts 1-based backwards (`dist == 0` is
//! the byte just written), overlapping copies behave as RLE just like the
//! reference decoder. Writes go into the window once; the bytes decoded since
//! the last flush point are copied to `output` in one tail copy per call, so
//! a match never pays for two per-source copies (`output` + ring).
//!
//! `get_byte(dist)` is 1-based (`dist == 0` is the previous byte) and reads
//! before the first real byte as zeros, matching the reference decoder's
//! tolerance.

use core::slice;

use crate::decode::attr;
use crate::error::{LazippyError, LazippyResult};

/// The LZMA sliding-window dictionary used during decompression.
pub struct Dict {
    buf: Vec<u8>,
    /// Ring position of the *next* byte to write.
    pos: usize,
    /// Number of valid bytes in the window (capped at `size`).
    full: usize,
    /// Start of the not-yet-flushed-to-`output` region (`buf[start..pos]`).
    start: usize,
    /// Cache of the most recent window byte (the literal-context context
    /// byte). Never set when the window was empty, matching `get_byte(0)`.
    last_byte: u8,
}

impl Dict {
    /// Create a new dictionary with the given capacity.
    pub fn new(size: usize) -> Self {
        Dict {
            buf: vec![0u8; size],
            pos: 0,
            full: 0,
            start: 0,
            last_byte: 0,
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
        attr::bump(attr::SLOT_DICT_GET_BYTE, 1);
        if dist == 0 {
            return self.last_byte;
        }
        // (pos + size - dist - 1) mod size — valid whenever dist < full.
        let size = self.buf.len();
        let idx = if dist >= self.pos {
            size + self.pos - dist - 1
        } else {
            self.pos - dist - 1
        };
        self.buf.get(idx).copied().unwrap_or(0)
    }

    /// Copy the decoded bytes waiting in `buf[start..pos]` to `output`.
    #[inline]
    fn flush_tail(&mut self, output: &mut Vec<u8>) {
        if self.start < self.pos {
            output.extend_from_slice(&self.buf[self.start..self.pos]);
            self.start = self.pos;
        }
    }

    /// Append a literal byte to the dictionary and output.
    ///
    /// Literals take the fast single-write path straight into `output` and
    /// mark their ring slot as already flushed (`start == pos` after each
    /// call), so a following match's tail flush never re-emits them.
    #[inline(always)]
    pub fn push_literal(&mut self, byte: u8, output: &mut Vec<u8>) {
        attr::bump(attr::SLOT_DICT_LIT_WRITE, 1);
        self.buf[self.pos] = byte;
        self.last_byte = byte;
        let size = self.buf.len();
        self.pos += 1;
        if self.pos == size {
            self.pos = 0;
            self.start = 0;
        } else {
            self.start = self.pos;
        }
        self.full = (self.full + 1).min(size);
        output.push(byte);
    }

    /// Copy `length` bytes from `dist` bytes back to the output, advancing
    /// the window. `dist` follows LZMA match semantics (1-based distance as
    /// stored in the model, where `dist == 0` is the previous byte).
    ///
    /// # Errors
    /// Returns [`LazippyError::RangeCoder`] when `dist` exceeds the bytes
    /// decoded so far (a corrupt stream claims data that was never written).
    #[inline(always)]
    pub fn repeat(&mut self, dist: usize, len: usize, output: &mut Vec<u8>) -> LazippyResult<()> {
        // The validation is one compare in the hot path; everything the
        // error needs (message formatting, string building) stays out of
        // line so this body stays small enough to keep inlined.
        if dist >= self.full {
            return Err(Self::distance_error(dist, self.full));
        }
        self.repeat_copy(dist, len, output);
        Ok(())
    }

    /// The match copy itself (infallible: `dist < full` holds).
    fn repeat_copy(&mut self, dist: usize, len: usize, output: &mut Vec<u8>) {
        let size = self.buf.len();

        if dist < len {
            // Overlapping copy — an RLE run. Each byte pushed becomes the
            // source of the next, so byte-wise semantics are required.
            for _ in 0..len {
                let b = self.get_byte(dist);
                self.buf[self.pos] = b;
                self.last_byte = b;
                self.pos += 1;
                if self.pos == size {
                    self.flush_tail(output);
                    self.pos = 0;
                    self.start = 0;
                }
                self.full = (self.full + 1).min(size);
            }
        } else {
            // Non-overlapping: chunk-copy in ring-friendly pieces. Each piece
            // is a single `copy_within` (memmove — LZ77 copies as-if from a
            // snapshot, and with `dist >= len` the source can never bleed
            // into the freshly written region).
            let mut left = len;
            let mut back = self.back_index(dist);
            while left > 0 {
                let run = left.min(size - self.pos).min(size - back);
                self.buf.copy_within(back..back + run, self.pos);
                self.pos += run;
                back += run;
                left -= run;
                self.last_byte = self.buf[self.pos - 1];
                if back == size {
                    back = 0;
                }
                if self.pos == size {
                    self.flush_tail(output);
                    self.pos = 0;
                    self.start = 0;
                }
            }
            self.full = self.full.saturating_add(len).min(size);
        }
        self.flush_tail(output);
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn distance_error(dist: usize, full: usize) -> LazippyError {
        LazippyError::range_coder(format!("distance {dist} exceeds available window ({full})"))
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
            self.buf[self.pos..self.pos + run].copy_from_slice(&bytes[consumed..consumed + run]);
            self.pos += run;
            self.full = self.full.saturating_add(run).min(size);
            consumed += run;
            self.last_byte = self.buf[self.pos - 1];
            if self.pos == size {
                self.flush_tail(output);
                self.pos = 0;
                self.start = 0;
            }
        }
        self.flush_tail(output);
    }
}

/// The engine's view of the LZ window: where decoded bytes go and where
/// matches read from. Two shapes, byte-identical by contract (gated by
/// `window_shapes_decode_identically` in `crate::tests`):
///
/// - [`RingWindow`] — the fixed ring [`Dict`] plus the output it flushes
///   to (every byte written twice: ring, then output). The public `Dict`
///   API and its callers (xzippy's engine) keep this shape.
/// - [`FlatWindow`] — the caller-owned output *is* the window: a match
///   reads `out[len - 1 - dist]` and copies inside `out`, every byte is
///   written once. Valid whenever the whole output stays in memory, which
///   is every decode entry point of this crate.
pub(crate) trait Window {
    /// The byte `dist` back (`0` = the last byte); `0` before the window's
    /// first byte, exactly as [`Dict::get_byte`].
    fn get_byte(&self, dist: usize) -> u8;
    /// Append one literal.
    fn push_literal(&mut self, byte: u8);
    /// Append a `len`-byte match from `dist` back; errors exactly when
    /// [`Dict::repeat`] does (`dist >= min(bytes since reset, size)`).
    fn repeat(&mut self, dist: usize, len: usize) -> LazippyResult<()>;
    /// A short rep: one byte from `dist` back, with [`Self::repeat`]'s
    /// validation and errors.
    #[inline(always)]
    fn short_rep(&mut self, dist: usize) -> LazippyResult<()> {
        self.repeat(dist, 1)
    }
    /// Bytes of output produced so far.
    fn out_len(&self) -> usize;
    /// The output produced so far (instrument hooks only).
    fn output(&self) -> &[u8];
    /// Called at every symbol boundary, before the symbol's writes: the
    /// output-backed window guarantees [`SYMBOL_ROOM`] bytes of spare
    /// capacity here so the writes themselves never check capacity.
    #[inline(always)]
    fn ensure_room(&mut self) {}
    /// The view one decode pass runs through. For the output-backed
    /// window it is [`FlatCursor`]: pointer, length and capacity in
    /// locals (so they live in registers; through `&mut Vec` every byte
    /// store forces them back to memory), written back when the cursor
    /// drops.
    type Cur<'b>: Window
    where
        Self: 'b;
    /// Open the view for a decode pass that ends at output length `target`.
    fn cursor(&mut self, target: usize) -> Self::Cur<'_>;
}

impl<T: Window> Window for &mut T {
    #[inline(always)]
    fn get_byte(&self, dist: usize) -> u8 {
        (**self).get_byte(dist)
    }
    #[inline(always)]
    fn push_literal(&mut self, byte: u8) {
        (**self).push_literal(byte)
    }
    #[inline(always)]
    fn repeat(&mut self, dist: usize, len: usize) -> LazippyResult<()> {
        (**self).repeat(dist, len)
    }
    #[inline(always)]
    fn short_rep(&mut self, dist: usize) -> LazippyResult<()> {
        (**self).short_rep(dist)
    }
    #[inline(always)]
    fn out_len(&self) -> usize {
        (**self).out_len()
    }
    fn output(&self) -> &[u8] {
        (**self).output()
    }
    #[inline(always)]
    fn ensure_room(&mut self) {
        (**self).ensure_room()
    }
    type Cur<'b>
        = &'b mut T
    where
        Self: 'b;
    fn cursor(&mut self, _target: usize) -> Self::Cur<'_> {
        &mut **self
    }
}

/// Spare output capacity the output-backed window keeps at every symbol
/// boundary: one LZMA symbol writes at most 273 bytes (`MATCH_LEN_MAX`),
/// plus a 16-byte block over-copy for short matches.
pub(crate) const SYMBOL_ROOM: usize = 273 + 16;

/// The ring [`Dict`] and its output, as a [`Window`].
#[cfg_attr(not(feature = "ring-window"), allow(dead_code))] // A/B build + window differential test
pub(crate) struct RingWindow<'a> {
    pub(crate) dict: &'a mut Dict,
    pub(crate) out: &'a mut Vec<u8>,
}

impl Window for RingWindow<'_> {
    #[inline(always)]
    fn get_byte(&self, dist: usize) -> u8 {
        self.dict.get_byte(dist)
    }
    #[inline(always)]
    fn push_literal(&mut self, byte: u8) {
        self.dict.push_literal(byte, self.out);
    }
    #[inline(always)]
    fn repeat(&mut self, dist: usize, len: usize) -> LazippyResult<()> {
        self.dict.repeat(dist, len, self.out)
    }
    #[inline(always)]
    fn out_len(&self) -> usize {
        self.out.len()
    }
    fn output(&self) -> &[u8] {
        self.out
    }
    type Cur<'b>
        = &'b mut Self
    where
        Self: 'b;
    fn cursor(&mut self, _target: usize) -> Self::Cur<'_> {
        self
    }
}

/// Output-backed window: the decoded output is the dictionary.
#[cfg_attr(feature = "ring-window", allow(dead_code))] // only the A/B build drops it
///
/// `base` is the output offset of the last dictionary reset (LZMA2 `0x01`
/// / `0xE0..` chunks), `size` the dictionary size; the readable window is
/// the last `min(len - base, size)` bytes — the same `full` the ring
/// tracks — so distance validation, the zero reads before the first byte,
/// and every copied byte match [`RingWindow`] exactly. (Reads at
/// `dist >= size`, where the ring would alias, are unreachable: every
/// distance the engine reads through was validated by a `repeat` first.)
pub(crate) struct FlatWindow<'a> {
    out: &'a mut Vec<u8>,
    base: usize,
    size: usize,
}

#[cfg_attr(feature = "ring-window", allow(dead_code))]
impl<'a> FlatWindow<'a> {
    /// A fresh window of dictionary size `size` starting at `out`'s end.
    pub(crate) fn new(out: &'a mut Vec<u8>, size: usize) -> Self {
        let base = out.len();
        Self { out, base, size }
    }

    /// LZMA2 dictionary reset: the window restarts empty at the current
    /// output end (what `Dict::new` gives the ring walker).
    pub(crate) fn reset_dict(&mut self) {
        self.base = self.out.len();
    }

    /// Append raw bytes (an LZMA2 uncompressed chunk).
    pub(crate) fn copy_slice(&mut self, bytes: &[u8]) {
        self.out.extend_from_slice(bytes);
    }

    #[inline(always)]
    fn full(&self) -> usize {
        (self.out.len() - self.base).min(self.size)
    }

    /// The overlapping (`dist + 1 < len`) match: source bytes are produced
    /// by the copy itself (LZ77 RLE semantics), so it runs forward byte by
    /// byte — into reserved capacity (`ensure_room`).
    #[inline(always)]
    fn repeat_overlap(&mut self, dist: usize, len: usize) {
        let n = self.out.len();
        debug_assert!(self.out.capacity() - n >= len);
        // Safety: `ensure_room` reserved `SYMBOL_ROOM >= len` bytes past
        // `n`; every read at `i - dist - 1` is below `i`, i.e. initialized
        // (by the caller's validated `dist < n - base`, or by this loop).
        unsafe {
            let p = self.out.as_mut_ptr();
            for i in n..n + len {
                *p.add(i) = *p.add(i - dist - 1);
            }
            self.out.set_len(n + len);
        }
    }

    #[cold]
    #[inline(never)]
    fn grow(&mut self) {
        self.out.reserve(SYMBOL_ROOM.max(self.out.len() / 2));
    }
}

impl Window for FlatWindow<'_> {
    #[inline(always)]
    fn get_byte(&self, dist: usize) -> u8 {
        attr::bump(attr::SLOT_DICT_GET_BYTE, 1);
        let len = self.out.len();
        if dist < len - self.base {
            self.out[len - 1 - dist]
        } else {
            0
        }
    }

    #[inline(always)]
    fn push_literal(&mut self, byte: u8) {
        attr::bump(attr::SLOT_DICT_LIT_WRITE, 1);
        let n = self.out.len();
        debug_assert!(n < self.out.capacity());
        // Safety: `ensure_room` reserved capacity for this symbol.
        unsafe {
            *self.out.as_mut_ptr().add(n) = byte;
            self.out.set_len(n + 1);
        }
    }

    #[inline(always)]
    fn repeat(&mut self, dist: usize, len: usize) -> LazippyResult<()> {
        let full = self.full();
        if dist >= full {
            return Err(Dict::distance_error(dist, full));
        }
        // Counter parity with the ring: its overlapping (`dist < len`)
        // copy reads byte-wise through `get_byte`.
        if dist < len {
            attr::bump(attr::SLOT_DICT_GET_BYTE, len as u64);
        }
        let n = self.out.len();
        debug_assert!(self.out.capacity() - n >= SYMBOL_ROOM && len <= 273);
        if len <= dist + 1 {
            // Safety: source `[n - dist - 1, n - dist - 1 + len)` is
            // initialized and ends at or before `n` (len <= dist + 1); the
            // destination is reserved capacity. The 16-byte block form
            // reads `[s, s + 16)` only when `dist + 1 >= 16` (so the read
            // stays below `n`) and writes at most 16 bytes past `n`, inside
            // `SYMBOL_ROOM`; bytes past `n + len` are left uninitialized-
            // as-far-as-`len` is concerned (overwritten by later writes).
            unsafe {
                let p = self.out.as_mut_ptr();
                let src = p.add(n - dist - 1);
                let dst = p.add(n);
                if len <= 16 && dist >= 15 {
                    core::ptr::copy_nonoverlapping(src, dst, 16);
                } else {
                    core::ptr::copy_nonoverlapping(src, dst, len);
                }
                self.out.set_len(n + len);
            }
        } else {
            self.repeat_overlap(dist, len);
        }
        Ok(())
    }

    #[inline(always)]
    fn ensure_room(&mut self) {
        if self.out.capacity() - self.out.len() < SYMBOL_ROOM {
            self.grow();
        }
    }

    #[inline(always)]
    fn out_len(&self) -> usize {
        self.out.len()
    }

    fn output(&self) -> &[u8] {
        self.out
    }

    type Cur<'b>
        = FlatCursor<'b>
    where
        Self: 'b;
    fn cursor(&mut self, target: usize) -> FlatCursor<'_> {
        // Reserve the whole pass plus one symbol's room up front, so the
        // cursor never checks capacity: the walk only starts a symbol
        // while `len < target`, and one symbol writes at most
        // `SYMBOL_ROOM`.
        let need = target.saturating_sub(self.out.len()) + SYMBOL_ROOM;
        self.out.reserve(need);
        let ptr = self.out.as_mut_ptr();
        // Safety: `len` and `base <= len` are within the allocation.
        let (dst, start) = unsafe { (ptr.add(self.out.len()), ptr.add(self.base)) };
        FlatCursor {
            #[cfg(debug_assertions)]
            cap_end: ptr.wrapping_add(self.out.capacity()),
            ptr,
            dst,
            start,
            size: self.size,
            out: self.out,
        }
    }
}

/// [`FlatWindow`] opened for one decode pass, as pointers: `dst` is the
/// write position, `start` the window's first byte (the last dictionary
/// reset), so the hot loop carries three values (`dst`, `start`, `size`)
/// instead of a `&mut Vec` it must re-read after every byte store. The
/// vector's length is stale while the cursor lives and is written back
/// when it drops. Same semantics as [`FlatWindow`], byte for byte and
/// error for error.
#[cfg_attr(feature = "ring-window", allow(dead_code))]
pub(crate) struct FlatCursor<'b> {
    out: &'b mut Vec<u8>,
    ptr: *mut u8,
    dst: *mut u8,
    start: *const u8,
    size: usize,
    #[cfg(debug_assertions)]
    cap_end: *const u8,
}

#[cfg_attr(feature = "ring-window", allow(dead_code))]
impl Drop for FlatCursor<'_> {
    fn drop(&mut self) {
        // Safety: `dst` lies within the reservation and every byte below it
        // was written (literals, matches, or bytes already in the vector).
        unsafe { self.out.set_len(self.dst as usize - self.ptr as usize) }
    }
}

#[cfg_attr(feature = "ring-window", allow(dead_code))]
impl FlatCursor<'_> {
    /// Bytes since the last dictionary reset.
    #[inline(always)]
    fn filled(&self) -> usize {
        self.dst as usize - self.start as usize
    }
}

#[cfg_attr(feature = "ring-window", allow(dead_code))]
impl Window for FlatCursor<'_> {
    type Cur<'b>
        = &'b mut Self
    where
        Self: 'b;
    fn cursor(&mut self, _target: usize) -> Self::Cur<'_> {
        self
    }

    #[inline(always)]
    fn get_byte(&self, dist: usize) -> u8 {
        attr::bump(attr::SLOT_DICT_GET_BYTE, 1);
        if dist < self.filled() {
            // Safety: `dst - 1 - dist` is in `[start, dst)`, initialized.
            unsafe { *self.dst.sub(1 + dist) }
        } else {
            0
        }
    }

    #[inline(always)]
    fn push_literal(&mut self, byte: u8) {
        attr::bump(attr::SLOT_DICT_LIT_WRITE, 1);
        #[cfg(debug_assertions)]
        debug_assert!((self.dst as *const u8) < self.cap_end);
        // Safety: `cursor` reserved the pass plus one symbol's room.
        unsafe {
            *self.dst = byte;
            self.dst = self.dst.add(1);
        }
    }

    #[inline(always)]
    fn repeat(&mut self, dist: usize, len: usize) -> LazippyResult<()> {
        let full = self.filled().min(self.size);
        if dist >= full {
            return Err(Dict::distance_error(dist, full));
        }
        // Counter parity with the ring: its overlapping (`dist < len`)
        // copy reads byte-wise through `get_byte`.
        if dist < len {
            attr::bump(attr::SLOT_DICT_GET_BYTE, len as u64);
        }
        #[cfg(debug_assertions)]
        debug_assert!(self.cap_end as usize - self.dst as usize >= SYMBOL_ROOM && len <= 273);
        // Safety: as `FlatWindow::repeat` (the same copy over the same
        // buffer; `cursor` reserved `SYMBOL_ROOM` past any symbol start).
        unsafe {
            let dst = self.dst;
            let src = dst.sub(dist + 1);
            if dist >= 15 {
                // 16-byte blocks: block `i` reads `[src + i, src + i + 16)`,
                // which ends at `dst + i + 15 - dist <= dst + i`, so the
                // blocks are exact LZ77 semantics even when the match
                // overlaps itself (`len > dist + 1`).
                let mut i = 0;
                loop {
                    core::ptr::copy_nonoverlapping(src.add(i), dst.add(i), 16);
                    i += 16;
                    if i >= len {
                        break;
                    }
                }
            } else if dist >= 7 {
                // 8-byte blocks, exact for the same reason (each block's
                // source ends at `dst + i + 7 - dist <= dst + i`).
                let mut i = 0;
                loop {
                    core::ptr::copy_nonoverlapping(src.add(i), dst.add(i), 8);
                    i += 8;
                    if i >= len {
                        break;
                    }
                }
            } else {
                // Short distance: the source is produced by the copy
                // itself (RLE-style); forward byte by byte.
                for i in 0..len {
                    *dst.add(i) = *src.add(i);
                }
            }
            self.dst = dst.add(len);
        }
        Ok(())
    }

    #[inline(always)]
    fn short_rep(&mut self, dist: usize) -> LazippyResult<()> {
        let full = self.filled().min(self.size);
        if dist >= full {
            return Err(Dict::distance_error(dist, full));
        }
        if dist < 1 {
            attr::bump(attr::SLOT_DICT_GET_BYTE, 1);
        }
        // Safety: `dst - 1 - dist` is in `[start, dst)` (`dist < full`); the
        // write lands in the reserved room.
        unsafe {
            *self.dst = *self.dst.sub(dist + 1);
            self.dst = self.dst.add(1);
        }
        Ok(())
    }

    #[inline(always)]
    fn out_len(&self) -> usize {
        self.dst as usize - self.ptr as usize
    }

    fn output(&self) -> &[u8] {
        // Safety: `ptr..dst` is the written region (every byte below `dst`
        // was written by literals, matches, or was already in the vector).
        unsafe { slice::from_raw_parts(self.ptr, self.dst as usize - self.ptr as usize) }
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

    #[test]
    fn repeat_paginated_flush_is_exact() {
        // A repeat whose source and destination both wrap the ring, with
        // unflushed literals pending before it — flush boundaries must slice
        // the ring exactly and keep the tail read-only order intact.
        let mut d = Dict::new(8);
        let mut out = Vec::new();
        for b in b"abcdef" {
            d.push_literal(*b, &mut out);
        }
        // dist 5 → the source starts at ring index 0 ("abcde" spans the
        // copy); the copy wraps, flushing mid-way.
        d.repeat(5, 5, &mut out).unwrap();
        assert_eq!(&out[6..], b"abcde");
        // ring now holds c d e d e f a b (window of the last 8 written)
        assert_eq!(d.get_byte(0), b'e');
        assert_eq!(d.get_byte(1), b'd');
        assert_eq!(d.get_byte(2), b'c');
        assert_eq!(d.get_byte(3), b'b');
        assert_eq!(d.get_byte(4), b'a');
        assert_eq!(d.get_byte(5), b'f');
        // …and one more byte through the flush boundary still round-trips.
        d.push_literal(b'!', &mut out);
        assert_eq!(d.get_byte(0), b'!');
        assert_eq!(d.get_byte(1), b'e');
        assert_eq!(d.get_byte(2), b'd');
    }
}
