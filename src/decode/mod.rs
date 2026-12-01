//! LZMA decoder (native, Phase 2).
//!
//! The decode path is lazippy's own engine (`range_coder` + `dict` +
//! `engine`); the `lzma-rust2` wrapper remains only for the encoder.

pub mod attr;
pub mod dict;
pub mod engine;
pub mod header;
pub mod lzma2;

use engine::Engine;

use crate::decode::dict::Dict;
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
    let mut dict = Dict::new(dict_size.max(4096) as usize);
    let mut out = Vec::with_capacity(uncompressed_size);
    engine.decode_exact(&mut rc, &mut dict, &mut out, uncompressed_size)?;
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
    let mut dict = Dict::new(dict_size.max(4096) as usize);
    let mut out = Vec::new();
    engine.decode_to_marker(&mut rc, &mut dict, &mut out)?;
    Ok(out)
}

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
}
