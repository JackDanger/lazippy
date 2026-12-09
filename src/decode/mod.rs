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

/// Plausibility gate for the sized decode path (the SIZED_OUTPUT_CAP analog
/// of `UNSIZED_OUTPUT_CAP`, to-be-checked BEFORE any allocation).
///
/// The header's declared `uncompressed_size` is pure claim: a crafted 20-byte
/// stream declaring 68 GiB asks for a huge `Vec::with_capacity` (process
/// abort) or, when allocatable, a minutes-long walk — while 7zz rejects the
/// same claims outright (`Data Error`). LZMA's honest expansion bound is the
/// rep0 ladder: one match symbol emits ≤ 273 bytes and costs ≥ ~1.25 bytes of
/// input, so any stream whose declared size exceeds the compressed length by
/// the 4096× ratio cap is not a stream an encoder could have produced — good
/// zero-class streams sit far under it (64 KiB of zeros decodes from ~40
/// bytes, ratio ≈ 1638). Both bounds together keep every honest stream and
/// every crafted claim lands as a plain error, never an abort.
pub const SIZED_EXPANSION_LIMIT: usize = 1 << 12;
pub const SIZED_OUTPUT_CAP: usize = 1 << 40;

fn check_sized_plausibility(uncompressed_size: usize, input_len: usize) -> LazippyResult<()> {
    if uncompressed_size > SIZED_OUTPUT_CAP {
        return Err(LazippyError::range_coder(format!(
            "declared uncompressed size {uncompressed_size} exceeds the {} cap",
            SIZED_OUTPUT_CAP
        )));
    }
    let allowed = input_len
        .saturating_mul(SIZED_EXPANSION_LIMIT)
        .saturating_add(SIZED_OUTPUT_CAP.min(1 << 20));
    if uncompressed_size > allowed {
        return Err(LazippyError::range_coder(format!(
            "declared uncompressed size {uncompressed_size} is implausible for a {}-byte stream (LZMA expansion limit {}x)",
            input_len, SIZED_EXPANSION_LIMIT
        )));
    }
    Ok(())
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
    check_sized_plausibility(uncompressed_size, input.len())?;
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

    #[test]
    fn sized_declared_size_beyond_plausibility_errors_without_allocating() {
        // The adversarial-gates L1 class (7zippy fuzz/crashes/
        // lazippy_sized_huge_declared_length_01.bin, PR #101): a 20-byte
        // .lzma header declaring ~1.1 TiB must land as a plain error before
        // any allocation, mirroring 7zz's immediate `Data Error`.
        let mut body = vec![0x5du8]; // props byte (lc3/lp0/pb2 class shapes vary by tail bits)
        body.extend_from_slice(&(1u32 << 22).to_le_bytes()); // dict 8 MiB? no — any placed dict
        body.extend_from_slice(&0x0100_0000_0100u64.to_le_bytes()); // the crafted 68 GiB claim
        body.extend_from_slice(&[0x00u8; 6]);
        let err = decode(&body).expect_err("an implausible claim must error");
        let msg = err.to_string();
        assert!(
            msg.contains("implausible") || msg.contains("exceeds the"),
            "must be the plausibility error, got: {msg}"
        );
    }

    #[test]
    fn decode_7z_folder_claim_errors_on_implausible_unpack_size() {
        // The adversarial-gates L2 class (7zippy fuzz/crashes/
        // 7z_lzma_folder_claimed_size_01.7z): the umbrella route —
        // decode_7z with the folder's claimed unpack size — must reject a
        // 2^34 claim against a byte-scale body instead of minutes-walking.
        let body = vec![0x00u8; 97];
        let err = decode_7z(&body, &[0x5d, 0x00, 0x00, 0x81, 0x00], 1u64 << 34)
            .expect_err("a 97-byte stream cannot honestly decode to 17 GiB");
        assert!(err.to_string().contains("implausible"));
    }

    #[test]
    fn sized_zero_storm_still_passes_the_plausibility_gate() {
        // A genuine zeros-class stream must pass the gate: encode 1 MiB of
        // zeros (the most compressible honest class — its ratio sits well
        // under the gate), round-trip through the public decode, and assert
        // byte identity. If the gate were too tight, this would fail even
        // though the stream is valid.
        let plaintext = vec![0u8; 1 << 20];
        let encoded =
            crate::enc::encode_lzma(&plaintext, 3, 0, 2, 1 << 23).expect("zeros encode ok");
        // The honest ratio is ~1600x: 1 MiB from well under 1 KiB.
        assert!(encoded.len() < 4096, "zeros must compress far below 4 KiB");
        let decoded = decode(&encoded).expect("the gate must pass an honest stream");
        assert_eq!(decoded.len(), plaintext.len());
        assert_eq!(decoded, plaintext);
    }
}
