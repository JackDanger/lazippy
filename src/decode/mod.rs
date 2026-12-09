//! LZMA decoder (native, Phase 2).
//!
//! The decode path is lazippy's own engine (`range_coder` + `dict` +
//! `engine`); the `lzma-rust2` wrapper remains only for the encoder.

pub mod attr;
pub mod dict;
pub mod engine;
pub mod header;
pub mod lzma2;
pub(crate) mod rc;
pub mod spec_attr;

use engine::Engine;

#[cfg_attr(not(feature = "ring-window"), allow(unused_imports))]
use crate::decode::dict::Dict;
#[cfg(not(feature = "ring-window"))]
use crate::decode::dict::FlatWindow;
use crate::error::{LazippyError, LazippyResult};
use crate::range_coder::decoder::RangeDecoder;

/// Decompress LZMA data that has a full 13-byte `.lzma` file header.
///
/// The header is: [props_byte(1)] [dict_size_le(4)] [uncompressed_size_le(8)]
///
/// # Errors
/// Returns an error if the header is malformed or the stream is corrupt.
pub fn decode(input: &[u8]) -> LazippyResult<Vec<u8>> {
    let props = header::parse_header(input)?;
    let compressed = &input[13..];
    match props.uncompressed_size {
        Some(size) => decode_sized(
            compressed,
            props.lc as u32,
            props.lp as u32,
            props.pb as u32,
            props.dict_size,
            size as usize,
        ),
        None => decode_unsized(
            compressed,
            props.lc as u32,
            props.lp as u32,
            props.pb as u32,
            props.dict_size,
        ),
    }
}

/// Decompress raw LZMA data (no `.lzma` header) using a 7z-style 5-byte props blob.
///
/// `props_bytes` must be exactly 5 bytes: [props_byte(1)] [dict_size_le(4)].
/// `uncompressed_size` is the expected output length (read from the 7z folder metadata).
///
/// # Errors
/// Returns an error if `props_bytes` is wrong length, props byte is invalid,
/// or the stream is corrupt.
pub fn decode_7z(
    input: &[u8],
    props_bytes: &[u8],
    uncompressed_size: u64,
) -> LazippyResult<Vec<u8>> {
    let (props_byte, dict_size) = header::parse_7z_props(props_bytes)?;
    let props_num = props_byte as u32;
    let lc = props_num % 9;
    let rest = props_num / 9;
    let lp = rest % 5;
    let pb = rest / 5;
    decode_sized(
        input,
        lc,
        lp,
        pb,
        dict_size,
        usize::try_from(uncompressed_size).map_err(|_| {
            LazippyError::range_coder("uncompressed size does not fit this platform")
        })?,
    )
}

/// Both window shapes over one sized raw LZMA body, for the window
/// differential test: `(ring, flat)` results.
#[cfg(test)]
#[allow(clippy::type_complexity)]
pub(crate) fn decode_sized_both(
    input: &[u8],
    lc: u32,
    lp: u32,
    pb: u32,
    dict_size: u32,
    n: usize,
) -> (LazippyResult<Vec<u8>>, LazippyResult<Vec<u8>>) {
    let run = |flat: bool| -> LazippyResult<Vec<u8>> {
        let mut engine = Engine::new(lc, lp, pb)?;
        let mut rc = RangeDecoder::new(input)?;
        let mut out = Vec::with_capacity(n.saturating_add(dict::SYMBOL_ROOM));
        if flat {
            let mut win = dict::FlatWindow::new(&mut out, dict_size.max(4096) as usize);
            engine.decode_exact_in(&mut rc, &mut win, n)?;
        } else {
            let mut d = Dict::new(dict_size.max(4096) as usize);
            engine.decode_exact(&mut rc, &mut d, &mut out, n)?;
        }
        Ok(out)
    };
    (run(false), run(true))
}

/// Decompress raw LZMA data (no header) using explicit LZMA parameters and a
/// known output length.
fn decode_sized(
    input: &[u8],
    lc: u32,
    lp: u32,
    pb: u32,
    dict_size: u32,
    uncompressed_size: usize,
) -> LazippyResult<Vec<u8>> {
    validate_dict_size(dict_size)?;
    let mut engine = Engine::new(lc, lp, pb)?;
    let mut rc = RangeDecoder::new(input)?;
    // `+ SYMBOL_ROOM`: the output-backed window keeps that much spare
    // capacity at every symbol boundary; sizing for it up front means the
    // last symbols never trigger a whole-output reallocation.
    let mut out = Vec::with_capacity(uncompressed_size.saturating_add(dict::SYMBOL_ROOM));
    #[cfg(not(feature = "ring-window"))]
    {
        // The output is the window: every byte written once, no ring.
        let mut win = FlatWindow::new(&mut out, dict_size.max(4096) as usize);
        engine.decode_exact_in(&mut rc, &mut win, uncompressed_size)?;
    }
    #[cfg(feature = "ring-window")]
    {
        let mut dict = Dict::new(dict_size.max(4096) as usize);
        engine.decode_exact(&mut rc, &mut dict, &mut out, uncompressed_size)?;
    }
    Ok(out)
}

/// Decompress raw LZMA data (no header) using explicit LZMA parameters and a
/// trailing end-of-stream marker.
fn decode_unsized(
    input: &[u8],
    lc: u32,
    lp: u32,
    pb: u32,
    dict_size: u32,
) -> LazippyResult<Vec<u8>> {
    validate_dict_size(dict_size)?;
    let mut engine = Engine::new(lc, lp, pb)?;
    let mut rc = RangeDecoder::new(input)?;
    let mut out = Vec::new();
    #[cfg(not(feature = "ring-window"))]
    {
        let mut win = FlatWindow::new(&mut out, dict_size.max(4096) as usize);
        engine.decode_to_marker_in(&mut rc, &mut win, UNSIZED_OUTPUT_CAP)?;
    }
    #[cfg(feature = "ring-window")]
    {
        let mut dict = Dict::new(dict_size.max(4096) as usize);
        engine.decode_to_marker(&mut rc, &mut dict, &mut out, UNSIZED_OUTPUT_CAP)?;
    }
    Ok(out)
}

/// Output cap for the unsized (marker-terminated) walk: .lzma streams with a
/// declared size of `u64::MAX` stop only at the stream's own end-marker
/// symbol, so a crafted marker-less body could otherwise grow the output
/// unbounded — a 20-byte input OOM'd the fuzz harness (see 7zippy
/// fuzz/crashes/fuzz_lzma_stream_*). 1 GiB caps the honest streaming
/// surface; larger honest outputs go through the sized path.
pub const UNSIZED_OUTPUT_CAP: usize = 1 << 30;

fn validate_dict_size(dict_size: u32) -> LazippyResult<()> {
    if dict_size < 4096 {
        return Err(LazippyError::invalid_header(format!(
            "dict size {dict_size} below the LZMA minimum of 4096"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_empty_returns_error() {
        // Empty input has no valid header.
        let result = decode(&[]);
        assert!(result.is_err());
    }

    #[test]
    fn unsized_markerless_walk_hits_the_cap() {
        // The fuzz-OOM shape (7zippy fuzz/crashes/fuzz_lzma_stream_*): a
        // marker-less unsized walk must stop at the caller's cap with a
        // clean error, not grow the output unbounded. Drive the engine
        // directly with a tiny cap — an all-zeros rc input decodes literal
        // storms forever without ever reaching an end marker.
        let mut engine = Engine::new(0, 0, 0).unwrap();
        let body = vec![0x00u8; 27]; // first byte 0x00 + 4-byte code 0, then only literal bits that never end the stream
        let mut rc = RangeDecoder::new(&body).unwrap();
        let mut dict = Dict::new(4096);
        let mut out = Vec::new();
        let err = engine
            .decode_to_marker(&mut rc, &mut dict, &mut out, 8)
            .expect_err("a marker-less walk must hit the cap");
        assert!(out.len() <= 8);
        assert!(
            err.to_string().contains("output cap"),
            "the error must be the cap error, got: {err}"
        );
    }
}
