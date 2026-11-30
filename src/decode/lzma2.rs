//! LZMA2 chunk-stream decoder (native).
//!
//! LZMA2 layers repeated LZMA chunks over a persistent dictionary and
//! probability state, with explicit reset semantics per chunk. One-shot API:
//! the whole stream decode that a 7z folder's `[0x21]` LZMA2 coder
//! properties call for — `[control chunks...] 0x00`.
//!
//! Control-byte semantics (ported from the reference decoder):
//!
//! | Control       | Chunk          | Action                                |
//! |---------------|----------------|---------------------------------------|
//! | `0x00`        | End of stream  | terminates the stream                  |
//! | `0x01`        | Uncompressed   | resets the dictionary                  |
//! | `0x02`        | Uncompressed   | dictionary preserved                   |
//! | `0x80-0x9F`   | LZMA           | no reset                               |
//! | `0xA0-0xBF`   | LZMA           | reset state                            |
//! | `0xC0-0xDF`   | LZMA           | reset state + props                    |
//! | `0xE0-0xFF`   | LZMA           | reset everything (dict + state + props)|

use super::dict::Dict;
use super::engine::Engine;
use crate::error::{LazippyError, LazippyResult};
use crate::range_coder::decoder::RangeDecoder;

/// Decode a raw LZMA2 chunk stream into `out_len` bytes.
///
/// `props_byte` is the LZMA2 dictionary-size code byte (the same byte 7z
/// stores for the `[0x21]` coder): `40` → `0xFFFF_FFFF`, otherwise
/// `(2 | (b & 1)) << ((b >> 1) + 11)`.
pub fn decode_lzma2(input: &[u8], props_byte: u8, out_len: u64) -> LazippyResult<Vec<u8>> {
    let dict_size = lzma2_dict_size(props_byte)?;
    let mut engine: Option<Engine> = None;
    let mut dict = Dict::new(dict_size.max(4096) as usize);
    let mut out = Vec::with_capacity(out_len.min(1 << 28) as usize);
    let mut pos = 0usize;
    let mut need_props = true;
    let mut need_dict_reset = true;

    while out.len() < out_len as usize {
        if pos >= input.len() {
            return Err(LazippyError::Truncated);
        }
        let control = input[pos];
        pos += 1;

        if control == 0x00 {
            return Err(LazippyError::range_coder(
                "end-of-stream marker before the declared size",
            ));
        }

        if control >= 0xE0 || control == 0x01 {
            need_props = true;
            need_dict_reset = false;
            dict = Dict::new(dict_size.max(4096) as usize);
        } else if need_dict_reset {
            return Err(LazippyError::range_coder(
                "LZMA2 stream must start with a dictionary reset",
            ));
        }

        if control >= 0x80 {
            if pos + 4 > input.len() {
                return Err(LazippyError::Truncated);
            }
            let unpacked: usize = ((control & 0x1F) as usize) << 16
                | (u16::from_be_bytes([input[pos], input[pos + 1]]) as usize + 1);
            let packed: usize = u16::from_be_bytes([input[pos + 2], input[pos + 3]]) as usize + 1;
            pos += 4;

            if control >= 0xC0 {
                need_props = false;
                if pos >= input.len() {
                    return Err(LazippyError::Truncated);
                }
                let props = input[pos];
                pos += 1;
                let props_num = props as u32;
                let pb = props_num / (9 * 5);
                let rest = props_num - pb * 9 * 5;
                let lp = rest / 9;
                let lc = rest - lp * 9;
                if lc + lp > 4 {
                    return Err(LazippyError::invalid_header(format!(
                        "LZMA2 chunk props lc+lp must be at most 4, got {lc}+{lp}"
                    )));
                }
                let fresh_engine = Engine::new(lc, lp, pb)?;
                engine = Some(fresh_engine);
            } else if need_props {
                return Err(LazippyError::range_coder(
                    "LZMA2 chunk expects props after a dictionary reset",
                ));
            } else if control >= 0xA0 {
                engine.as_mut().expect("props validated").reset();
            }

            let engine = engine.as_mut().ok_or_else(|| {
                LazippyError::range_coder("LZMA2 chunk decoded without a props state")
            })?;
            if pos + packed > input.len() {
                return Err(LazippyError::Truncated);
            }
            let chunk = &input[pos..pos + packed];
            pos += packed;
            let mut rc = RangeDecoder::new(chunk)?;
            let start = out.len();
            engine.decode_exact(&mut rc, &mut dict, &mut out, start + unpacked)?;
        } else if control > 0x02 {
            return Err(LazippyError::range_coder(format!(
                "invalid LZMA2 control byte {control:#04x}"
            )));
        } else {
            if pos + 2 > input.len() {
                return Err(LazippyError::Truncated);
            }
            let size = u16::from_le_bytes([input[pos], input[pos + 1]]) as usize + 1;
            pos += 2;
            if pos + size > input.len() {
                return Err(LazippyError::Truncated);
            }
            dict.copy_slice(&input[pos..pos + size], &mut out);
            pos += size;
        }
    }

    // The stream must terminate with the 0x00 end marker once the declared
    // output has been produced.
    if pos >= input.len() || input[pos] != 0x00 {
        return Err(LazippyError::range_coder(
            "LZMA2 stream lacks the terminating byte or continues past the declared size",
        ));
    }

    Ok(out)
}

/// LZMA2 dictionary-size code byte → window size in bytes.
pub fn lzma2_dict_size(code: u8) -> LazippyResult<u32> {
    if code == 40 {
        Ok(0xFFFF_FFFF)
    } else if code <= 40 {
        Ok((2 | (code & 1) as u32) << ((code >> 1) + 11))
    } else {
        Err(LazippyError::invalid_header(format!(
            "LZMA2 dictionary code byte {code} is out of range (max 40)"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(len: usize) -> Vec<u8> {
        let mut state = 42u64;
        let text = b"the quick brown fox jumps over the lazy dog. ";
        (0..len)
            .map(|i| {
                state = state.wrapping_mul(6_364_136_223_846_793_005) ^ (state >> 13) ^ 1;
                if (state >> 40).is_multiple_of(3) {
                    text[i % text.len()]
                } else {
                    (state >> 33) as u8
                }
            })
            .collect()
    }

    /// lzma-rust2's writer produces the chunk stream; our native decoder
    /// must eat it byte-exactly. Pairs cover: one big LZMA chunk, explicit
    /// chunking (multi-chunk with state/dict resets), and uncompressed
    /// passthrough chunks (random data bigger than chunk triggers them).
    #[test]
    fn decodes_rust2_written_lzma2() {
        let input = sample(3 * 1024 * 1024 + 7);
        // dict code 16 ↔ 1 MiB; writer chunks 512 KiB → resets exercise
        let mut opts = lzma_rust2::Lzma2Options::with_preset(6);
        opts.chunk_size = std::num::NonZeroU64::new(512 * 1024);
        opts.lzma_options.dict_size = 1 << 20;
        use std::io::Write;
        let mut writer = lzma_rust2::Lzma2Writer::new(Vec::new(), opts);
        writer.write_all(&input).unwrap();
        let stream = writer.finish().expect("finish lzma2 writer");

        let decoded = decode_lzma2(&stream, 16, input.len() as u64).expect("decode lzma2");
        assert_eq!(decoded, input);
    }

    /// The 7z LZMA2 props byte is the dict-size code; debris inputs error.
    #[test]
    fn props_byte_decodes_dict_sizes() {
        assert_eq!(lzma2_dict_size(12).unwrap(), 1 << 18);
        assert_eq!(lzma2_dict_size(40).unwrap(), 0xFFFF_FFFF);
        assert!(lzma2_dict_size(41).is_err());
    }

    #[test]
    fn truncated_chunk_is_an_error() {
        // A valid stream ends with 0x00; chop it and expect Truncated.
        let input = sample(4096);
        let mut opts = lzma_rust2::Lzma2Options::with_preset(1);
        opts.lzma_options.dict_size = 1 << 16;
        use std::io::Write;
        let mut writer = lzma_rust2::Lzma2Writer::new(Vec::new(), opts);
        writer.write_all(&input).unwrap();
        let stream = writer.finish().unwrap();
        let result = decode_lzma2(&stream[..stream.len() - 1], 0, input.len() as u64);
        assert!(result.is_err());
    }
}
