//! LZMA encoder — the native range-coder path (Phase 2).
//!
//! The production route is [`crate::enc`]'s own encoder (range coder +
//! greedy parse + hash-chain match finder). The Phase-1 `lzma-rust2`
//! wrapper (`LzmaOptions`/`LzmaWriter`) stays compiled as a **fallback**
//! for regimes the native v1 explicitly rejects — never as a parallel
//! production path (ONE PRODUCTION PATH: native by default; the wrapper
//! fires only on the native encoder returning an unsupported-input
//! rejection, i.e. [`LazippyError::InvalidHeader`] from its lc/lp/pb/dict
//! validation, not on any generic failure).

pub mod matchfinder;

use std::io::Write;

use lzma_rust2::{LzmaOptions, LzmaWriter};

use crate::decode::header::Properties;
use crate::error::{LazippyError, LazippyResult};

/// Compress bytes to LZMA format with a full 13-byte `.lzma` file header.
///
/// The output header is: [props_byte(1)] [dict_size_le(4)] [uncompressed_size_le(8)]
///
/// On the native route the known-size case emits no end-of-stream marker
/// (the classic sized `.lzma` convention: the header records the exact
/// length) and an unknown size keeps the unsized convention —
/// `0xFFFF_FFFF_FFFF_FFFF` in the header plus an end marker in the stream.
/// A declared size that disagrees with `input.len()` is explicitly
/// unsupported on the native route and falls back to the Phase-1 wrapper,
/// which wrote it verbatim.
///
/// # Errors
/// Returns an error if compression fails.
pub fn encode(input: &[u8], props: Properties) -> LazippyResult<Vec<u8>> {
    let size_mismatch = props
        .uncompressed_size
        .is_some_and(|n| n != input.len() as u64);
    if size_mismatch {
        return encode_rust2_fallback(input, &props);
    }

    // Native route (ONE PRODUCTION PATH). A dict size below the LZMA
    // minimum of 4096 is explicitly unsupported there, and the Phase-1
    // fallback applies the wrapper's `.max(4096)` clamp — the same header
    // bytes as before the wire-up. Generic failures propagate untouched.
    let dict_size = props.dict_size;
    // Without a declared size the decoder has no length to stop at, so the
    // stream must end in the end-of-stream marker.
    let write_end_marker = props.uncompressed_size.is_none();

    match crate::enc::encode_lzma_raw(
        input,
        props.lc as u32,
        props.lp as u32,
        props.pb as u32,
        dict_size,
        write_end_marker,
    ) {
        Ok((props_byte, stream)) => {
            let mut out = Vec::with_capacity(13 + stream.len());
            out.push(props_byte);
            out.extend_from_slice(&dict_size.to_le_bytes());
            // The 13-byte header, byte-for-byte as before: the declared
            // size, or the unknown-size sentinel.
            out.extend_from_slice(&props.uncompressed_size.unwrap_or(u64::MAX).to_le_bytes());
            out.extend_from_slice(&stream);
            Ok(out)
        }
        // Unsupported-input rejection from the native validation → the
        // Phase-1 wrapper. Generic failures propagate untouched.
        Err(LazippyError::InvalidHeader(_)) => encode_rust2_fallback(input, &props),
        Err(e) => Err(e),
    }
}

/// Compress bytes to raw LZMA and return a 5-byte props prefix + compressed data.
///
/// Output format: [props_byte(1)] [dict_size_le(4)] [raw_lzma_stream...]
///
/// This is the format 7z stores in a coder's packed stream. The props bytes are
/// recorded separately in the archive header metadata.
///
/// The native route emits no end-of-stream marker: the 7z folder records the
/// uncompressed size, so the decoder stops at the known length (and 7zz
/// accepts the marker-less stream).
///
/// # Errors
/// Returns an error if compression fails.
pub fn encode_7z(input: &[u8], dict_size: u32) -> LazippyResult<(Vec<u8>, Vec<u8>)> {
    let options = lzma7z_options(dict_size);
    let expected_props = options.get_props();

    match crate::enc::encode_lzma_raw(
        input,
        LzmaOptions::LC_DEFAULT,
        LzmaOptions::LP_DEFAULT,
        LzmaOptions::PB_DEFAULT,
        dict_size,
        false,
    ) {
        Ok((props_byte, stream)) => {
            debug_assert_eq!(
                props_byte, expected_props,
                "props byte must stay 93 for the lc3/lp0/pb2 defaults"
            );
            let mut props_blob = Vec::with_capacity(5);
            props_blob.push(props_byte);
            props_blob.extend_from_slice(&dict_size.to_le_bytes());
            Ok((props_blob, stream))
        }
        // Unsupported-input rejection from the native validation → the
        // Phase-1 wrapper. Generic failures propagate untouched.
        Err(LazippyError::InvalidHeader(_)) => encode_7z_rust2_fallback(input, dict_size),
        Err(e) => Err(e),
    }
}

/// The 7z-shape options: caller's dict size with the default lc/lp/pb.
fn lzma7z_options(dict_size: u32) -> LzmaOptions {
    LzmaOptions {
        dict_size,
        lc: LzmaOptions::LC_DEFAULT,
        lp: LzmaOptions::LP_DEFAULT,
        pb: LzmaOptions::PB_DEFAULT,
        ..LzmaOptions::with_preset(6)
    }
}

/// Phase-1 fallback for [`encode`]: the `lzma-rust2` encoder, byte-shape
/// unchanged from before the native wire-up. Only reached on an explicit
/// unsupported-input rejection from [`crate::enc`] (out-of-range lc/lp/pb,
/// or a declared size diverging from the input); generic failures must
/// propagate instead of silently taking this route.
fn encode_rust2_fallback(input: &[u8], props: &Properties) -> LazippyResult<Vec<u8>> {
    let mut out = Vec::new();
    let options = props_to_options(props);
    // Write the .lzma header manually.
    let props_byte = options.get_props();
    out.push(props_byte);
    out.extend_from_slice(&options.dict_size.to_le_bytes());
    let uncomp_size: u64 = props.uncompressed_size.unwrap_or(u64::MAX);
    out.extend_from_slice(&uncomp_size.to_le_bytes());

    // Append the raw LZMA stream (no header from the writer).
    let compressed = encode_raw(input, &options)?;
    out.extend_from_slice(&compressed);
    Ok(out)
}

/// Phase-1 fallback for [`encode_7z`]: the `lzma-rust2` encoder with the
/// raw LZMA stream and 5-byte props blob exactly as before the wire-up.
fn encode_7z_rust2_fallback(input: &[u8], dict_size: u32) -> LazippyResult<(Vec<u8>, Vec<u8>)> {
    let options = lzma7z_options(dict_size);
    let props_byte = options.get_props();
    let mut props_blob = Vec::with_capacity(5);
    props_blob.push(props_byte);
    props_blob.extend_from_slice(&dict_size.to_le_bytes());

    let compressed = encode_raw(input, &options)?;
    Ok((props_blob, compressed))
}

/// Encode raw LZMA stream (no header) using the given options.
fn encode_raw(input: &[u8], options: &LzmaOptions) -> LazippyResult<Vec<u8>> {
    let mut buf = Vec::new();
    {
        // no header; use end-marker so decoder knows when stream ends
        let mut writer = LzmaWriter::new_no_header(&mut buf, options, true)
            .map_err(|e| LazippyError::Backend(e.to_string()))?;
        writer
            .write_all(input)
            .map_err(|e| LazippyError::Backend(e.to_string()))?;
        let _ = writer
            .finish()
            .map_err(|e| LazippyError::Backend(e.to_string()))?;
    }
    Ok(buf)
}

fn props_to_options(props: &Properties) -> LzmaOptions {
    LzmaOptions {
        dict_size: props.dict_size.max(4096),
        lc: props.lc as u32,
        lp: props.lp as u32,
        pb: props.pb as u32,
        ..LzmaOptions::with_preset(6)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::header::Properties;

    fn default_props() -> Properties {
        Properties {
            lc: 3,
            lp: 0,
            pb: 2,
            dict_size: 1 << 16,
            uncompressed_size: None,
        }
    }

    #[test]
    fn encode_empty_succeeds() {
        let result = encode(&[], default_props());
        assert!(result.is_ok(), "encode empty failed: {result:?}");
        // Must have at least the 13-byte header.
        assert!(result.unwrap().len() >= 13);
    }

    #[test]
    fn encode_nonempty_succeeds() {
        let input = b"Hello, LZMA world!";
        let result = encode(input, default_props());
        assert!(result.is_ok(), "encode failed: {result:?}");
    }

    #[test]
    fn fallback_applies_dict_clamp_below_minimum() {
        // dict_size below the LZMA minimum of 4096: the native v1 rejects
        // it explicitly, and the Phase-1 wrapper fallback applies its
        // `.max(4096)` clamp — 4096 lands in the header, exactly the
        // header bytes the wrapper wrote before the wire-up.
        let input = b"Hello, LZMA world!";
        let props = Properties {
            lc: 3,
            lp: 0,
            pb: 2,
            dict_size: 4095,
            uncompressed_size: Some(input.len() as u64),
        };
        assert!(
            matches!(
                crate::enc::encode_lzma(input, 3, 0, 2, 4095),
                Err(LazippyError::InvalidHeader(msg)) if msg.contains("below the LZMA minimum"),
            ),
            "the native v1 rejects a dict below 4096 explicitly"
        );

        let full = encode(input, props).expect("fallback encode");
        assert_eq!(full[0], 93, "props byte unchanged");
        let parsed = crate::decode::header::parse_header(&full).expect("parse header");
        assert_eq!(
            parsed.dict_size, 4096,
            "fallback clamps the header dict to the 4096 minimum"
        );
        assert_eq!(
            crate::decode::decode(&full).expect("fallback stream decodes"),
            input,
            "fallback stream round-trips"
        );
        // Cross-engine: the fallback stream is a plain LZMA1 stream at the
        // clamped dict, readable by the Phase-1 reader too.
        let mut reader = lzma_rust2::LzmaReader::new_mem_limit(full.as_slice(), u32::MAX, None)
            .expect("rust2 reader");
        let mut out = Vec::new();
        std::io::Read::read_to_end(&mut reader, &mut out).expect("rust2 read");
        assert_eq!(out, input, "rust2 reads the fallback stream identically");
    }
}
