//! ffi-anchor — the audit-only C bindings for `benches/competitors.rs`.
//!
//! Bench-only, behind the `ffi-anchor` cargo feature (`cargo bench --features
//! ffi-anchor`): the production path is never linked against these symbols.
//! The audited implementations are vendored depth-1 submodules under
//! `external/` and built by `build.rs::build_ffi_anchor`:
//!
//! - 7-Zip 25.01 C SDK legs (`LzmaEncode`/`LzmaDecode` one-call API) —
//!   upstream `scripts/encode_census/build_twin.sh` builds the same tree.
//! - p7zip 16.02 legs — the legacy portable C baseline, every exported
//!   symbol objcopy-prefixed `lz16_` so both SDK generations coexist.
//! - xz 5.6.4 liblzma via the `lzma_raw_*` family.
//!
//! The lzma-rs / lzma-rust2 ecosystems bench through their Rust APIs
//! directly in the bench (lzma-rs as the feature's path dep, lzma-rust2 as
//! the crate's existing dependency).

use crate::error::{LazippyError, LazippyResult};

/// The audit's Rust ecosystem row: the vendored lzma-rs (the feature's path
/// dependency). Re-exported through this gate so the audit bench's
/// third-party Rust competitor is visibly anchored to `ffi-anchor`.
pub use lzma_rs;
/// The lzma-rust2 ecosystem class at its current release (0.26.0), renames
/// the same crate so both vintages coexist; anchored here for the same
/// reason as lzma-rs.
pub use lzma_rust2_26;

extern "C" {
    fn audit_7zip_encode(
        src: *const u8,
        src_len: usize,
        dict_size: u32,
        dest: *mut u8,
        dest_cap: usize,
        props5: *mut u8,
        body_len: *mut usize,
    ) -> i32;
    fn audit_7zip_decode(
        src: *const u8,
        src_len: usize,
        props5: *const u8,
        dest: *mut u8,
        dest_cap: usize,
        out_len: *mut usize,
    ) -> i32;
    fn audit_p7zip_encode(
        src: *const u8,
        src_len: usize,
        dict_size: u32,
        dest: *mut u8,
        dest_cap: usize,
        props5: *mut u8,
        body_len: *mut usize,
    ) -> i32;
    fn audit_p7zip_decode(
        src: *const u8,
        src_len: usize,
        props5: *const u8,
        dest: *mut u8,
        dest_cap: usize,
        out_len: *mut usize,
    ) -> i32;
    fn audit_xz_encode(
        src: *const u8,
        src_len: usize,
        dict_size: u32,
        dest: *mut u8,
        dest_cap: usize,
        props5: *mut u8,
        body_len: *mut usize,
    ) -> i32;
    fn audit_xz_decode(
        src: *const u8,
        src_len: usize,
        props5: *const u8,
        dest: *mut u8,
        dest_cap: usize,
        out_len: *mut usize,
    ) -> i32;
    fn audit_7zip26_encode(
        src: *const u8,
        src_len: usize,
        dict_size: u32,
        dest: *mut u8,
        dest_cap: usize,
        props5: *mut u8,
        body_len: *mut usize,
    ) -> i32;
    fn audit_7zip26_decode(
        src: *const u8,
        src_len: usize,
        props5: *const u8,
        dest: *mut u8,
        dest_cap: usize,
        out_len: *mut usize,
    ) -> i32;
    fn audit_xz58_encode(
        src: *const u8,
        src_len: usize,
        dict_size: u32,
        dest: *mut u8,
        dest_cap: usize,
        props5: *mut u8,
        body_len: *mut usize,
    ) -> i32;
    fn audit_xz58_decode(
        src: *const u8,
        src_len: usize,
        props5: *const u8,
        dest: *mut u8,
        dest_cap: usize,
        out_len: *mut usize,
    ) -> i32;
    fn audit_7zip_encode_fb(
        src: *const u8,
        src_len: usize,
        dict_size: u32,
        dest: *mut u8,
        dest_cap: usize,
        props5: *mut u8,
        body_len: *mut usize,
        fb: i32,
    ) -> i32;
    fn audit_7zip26_encode_fb(
        src: *const u8,
        src_len: usize,
        dict_size: u32,
        dest: *mut u8,
        dest_cap: usize,
        props5: *mut u8,
        body_len: *mut usize,
        fb: i32,
    ) -> i32;
}

fn failed(name: &str) -> LazippyError {
    LazippyError::Backend(format!("{name} failed"))
}

/// 7-Zip 25.01 C SDK legs, one-shot encode at the audit's matched settings:
/// level 5, caller's dict, lc/lp/pb = 3/0/2, no end marker. Returns
/// `(props5, body)`.
pub fn sevenzip_encode(input: &[u8], dict_size: u32) -> LazippyResult<(Vec<u8>, Vec<u8>)> {
    let mut props5 = [0u8; 5];
    let mut out = vec![0u8; out_cap(input.len())];
    let mut body_len = 0usize;
    // SAFETY: audit_bridge.c owns every pointer; `out` is pre-sized per the
    // C one-call contract and body_len is written on success only.
    let rc = unsafe {
        audit_7zip_encode(
            input.as_ptr(),
            input.len(),
            dict_size,
            out.as_mut_ptr(),
            out.len(),
            props5.as_mut_ptr(),
            &mut body_len,
        )
    };
    if rc != 0 {
        return Err(failed("audit_7zip_encode"));
    }
    out.truncate(body_len);
    Ok((props5.to_vec(), out))
}

/// The comparison-validity row: the 25.01 leg at level 5 with the
/// fast-bytes budget forced to `fb` (>= 0). Matched settings otherwise.
pub fn sevenzip_encode_fb(
    input: &[u8],
    dict_size: u32,
    fb: i32,
) -> LazippyResult<(Vec<u8>, Vec<u8>)> {
    let mut props5 = [0u8; 5];
    let mut out = vec![0u8; out_cap(input.len())];
    let mut body_len = 0usize;
    let rc = unsafe {
        audit_7zip_encode_fb(
            input.as_ptr(),
            input.len(),
            dict_size,
            out.as_mut_ptr(),
            out.len(),
            props5.as_mut_ptr(),
            &mut body_len,
            fb,
        )
    };
    if rc != 0 {
        return Err(failed("audit_7zip_encode_fb"));
    }
    out.truncate(body_len);
    Ok((props5.to_vec(), out))
}

/// The comparison-validity row for the 26.06 pin: level 5, caller's dict,
/// fast-bytes forced to `fb`.
pub fn sevenzip26_encode_fb(
    input: &[u8],
    dict_size: u32,
    fb: i32,
) -> LazippyResult<(Vec<u8>, Vec<u8>)> {
    let mut props5 = [0u8; 5];
    let mut out = vec![0u8; out_cap(input.len())];
    let mut body_len = 0usize;
    let rc = unsafe {
        audit_7zip26_encode_fb(
            input.as_ptr(),
            input.len(),
            dict_size,
            out.as_mut_ptr(),
            out.len(),
            props5.as_mut_ptr(),
            &mut body_len,
            fb,
        )
    };
    if rc != 0 {
        return Err(failed("audit_7zip26_encode_fb"));
    }
    out.truncate(body_len);
    Ok((props5.to_vec(), out))
}

/// 7-Zip 25.01 C SDK decode: `LzmaDecode` one-call with `LZMA_FINISH_END`
/// and the exactly-known out size, the audit's canonical sized stream.
pub fn sevenzip_decode(stream: &[u8], props5: &[u8], out_len: usize) -> LazippyResult<Vec<u8>> {
    let mut out = vec![0u8; out_len];
    let mut got = 0usize;
    let rc = unsafe {
        audit_7zip_decode(
            stream.as_ptr(),
            stream.len(),
            props5.as_ptr(),
            out.as_mut_ptr(),
            out.len(),
            &mut got,
        )
    };
    if rc != 0 {
        return Err(failed("audit_7zip_decode"));
    }
    if got != out_len {
        return Err(LazippyError::Backend(format!(
            "7zip sdk decode produced {got} of {out_len} bytes"
        )));
    }
    Ok(out)
}

/// p7zip 16.02 C legs, one-shot encode — same matched-settings contract.
pub fn p7zip_encode(input: &[u8], dict_size: u32) -> LazippyResult<(Vec<u8>, Vec<u8>)> {
    let mut props5 = [0u8; 5];
    let mut out = vec![0u8; out_cap(input.len())];
    let mut body_len = 0usize;
    let rc = unsafe {
        audit_p7zip_encode(
            input.as_ptr(),
            input.len(),
            dict_size,
            out.as_mut_ptr(),
            out.len(),
            props5.as_mut_ptr(),
            &mut body_len,
        )
    };
    if rc != 0 {
        return Err(failed("audit_p7zip_encode"));
    }
    out.truncate(body_len);
    Ok((props5.to_vec(), out))
}

/// p7zip 16.02 C legs decode (same one-call API shape as the 25.01 SDK).
pub fn p7zip_decode(stream: &[u8], props5: &[u8], out_len: usize) -> LazippyResult<Vec<u8>> {
    let mut out = vec![0u8; out_len];
    let mut got = 0usize;
    let rc = unsafe {
        audit_p7zip_decode(
            stream.as_ptr(),
            stream.len(),
            props5.as_ptr(),
            out.as_mut_ptr(),
            out.len(),
            &mut got,
        )
    };
    if rc != 0 {
        return Err(failed("audit_p7zip_decode"));
    }
    if got != out_len {
        return Err(LazippyError::Backend(format!(
            "p7zip decode produced {got} of {out_len} bytes"
        )));
    }
    Ok(out)
}

/// liblzma (xz 5.6.4) `lzma_raw_encoder`: raw LZMA1 at preset 6 (its own
/// parse parameters) with the audit's matched dict and lc/lp/pb overrides.
/// Returns `(props5, body)`.
pub fn liblzma_encode(input: &[u8], dict_size: u32) -> LazippyResult<(Vec<u8>, Vec<u8>)> {
    let mut props5 = [0u8; 5];
    let mut out = vec![0u8; out_cap(input.len())];
    let mut body_len = 0usize;
    let rc = unsafe {
        audit_xz_encode(
            input.as_ptr(),
            input.len(),
            dict_size,
            out.as_mut_ptr(),
            out.len(),
            props5.as_mut_ptr(),
            &mut body_len,
        )
    };
    if rc != 0 {
        return Err(failed("audit_xz_encode"));
    }
    out.truncate(body_len);
    Ok((props5.to_vec(), out))
}

/// liblzma `lzma_raw_buffer_decode`: the one-shot raw LZMA1 decode with the
/// stream's own 5-byte props.
pub fn liblzma_decode(stream: &[u8], props5: &[u8], out_len: usize) -> LazippyResult<Vec<u8>> {
    let mut out = vec![0u8; out_len];
    let mut got = 0usize;
    let rc = unsafe {
        audit_xz_decode(
            stream.as_ptr(),
            stream.len(),
            props5.as_ptr(),
            out.as_mut_ptr(),
            out.len(),
            &mut got,
        )
    };
    if rc != 0 {
        return Err(failed("audit_xz_decode"));
    }
    if got != out_len {
        return Err(LazippyError::Backend(format!(
            "liblzma decode produced {got} of {out_len} bytes"
        )));
    }
    Ok(out)
}

/// 7-Zip 26.06 C SDK legs (`external/7zip-2606` @ `26.06` = d3296e3), the
/// one-shot encode at the identical matched settings as the 25.01 row —
/// the pin-skew check leg (`audit_bridge_2606.c`, `z726_`-prefixed
/// symbols). Returns `(props5, body)`.
pub fn sevenzip26_encode(input: &[u8], dict_size: u32) -> LazippyResult<(Vec<u8>, Vec<u8>)> {
    let mut props5 = [0u8; 5];
    let mut out = vec![0u8; out_cap(input.len())];
    let mut body_len = 0usize;
    let rc = unsafe {
        audit_7zip26_encode(
            input.as_ptr(),
            input.len(),
            dict_size,
            out.as_mut_ptr(),
            out.len(),
            props5.as_mut_ptr(),
            &mut body_len,
        )
    };
    if rc != 0 {
        return Err(failed("audit_7zip26_encode"));
    }
    out.truncate(body_len);
    Ok((props5.to_vec(), out))
}

/// 7-Zip 26.06 C SDK decode: `LzmaDecode` one-call with `LZMA_FINISH_END`
/// and the exactly-known out size — same contract as the 25.01 row.
pub fn sevenzip26_decode(stream: &[u8], props5: &[u8], out_len: usize) -> LazippyResult<Vec<u8>> {
    let mut out = vec![0u8; out_len];
    let mut got = 0usize;
    let rc = unsafe {
        audit_7zip26_decode(
            stream.as_ptr(),
            stream.len(),
            props5.as_ptr(),
            out.as_mut_ptr(),
            out.len(),
            &mut got,
        )
    };
    if rc != 0 {
        return Err(failed("audit_7zip26_decode"));
    }
    if got != out_len {
        return Err(LazippyError::Backend(format!(
            "7zip26 decode produced {got} of {out_len} bytes"
        )));
    }
    Ok(out)
}

/// liblzma (xz 5.8.5) `lzma_raw_encoder` at the same preset-6 matched
/// settings as the 5.6.4 row — the pin-skew/GHSA-6237-3fq8-r2hg check leg
/// (`audit_bridge_58.c`, `xz58_`-renamed symbols). Returns `(props5, body)`.
pub fn liblzma58_encode(input: &[u8], dict_size: u32) -> LazippyResult<(Vec<u8>, Vec<u8>)> {
    let mut props5 = [0u8; 5];
    let mut out = vec![0u8; out_cap(input.len())];
    let mut body_len = 0usize;
    let rc = unsafe {
        audit_xz58_encode(
            input.as_ptr(),
            input.len(),
            dict_size,
            out.as_mut_ptr(),
            out.len(),
            props5.as_mut_ptr(),
            &mut body_len,
        )
    };
    if rc != 0 {
        return Err(failed("audit_xz58_encode"));
    }
    out.truncate(body_len);
    Ok((props5.to_vec(), out))
}

/// liblzma 5.8.4 `lzma_raw_buffer_decode`: the one-shot raw LZMA1 decode,
/// same contract (marker-stream termination) as the 5.6.4 row.
pub fn liblzma58_decode(stream: &[u8], props5: &[u8], out_len: usize) -> LazippyResult<Vec<u8>> {
    let mut out = vec![0u8; out_len];
    let mut got = 0usize;
    let rc = unsafe {
        audit_xz58_decode(
            stream.as_ptr(),
            stream.len(),
            props5.as_ptr(),
            out.as_mut_ptr(),
            out.len(),
            &mut got,
        )
    };
    if rc != 0 {
        return Err(failed("audit_xz58_decode"));
    }
    if got != out_len {
        return Err(LazippyError::Backend(format!(
            "liblzma 5.8.4 decode produced {got} of {out_len} bytes"
        )));
    }
    Ok(out)
}

/// Upper bound the C one-calls need: LZMA worst case over a sized stream is
/// a small constant factor of the input.
fn out_cap(input_len: usize) -> usize {
    input_len + (input_len >> 3) + 8192
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props5(dict: u32) -> [u8; 5] {
        // 93 = lc3/lp0/pb2
        let mut v = [0u8; 5];
        v[0] = 93;
        v[1..5].copy_from_slice(&dict.to_le_bytes());
        v
    }

    fn sample() -> Vec<u8> {
        let mut state: u64 = 0x1234_5678_9ABC_DEF0;
        let mut out: Vec<u8> = b"the quick brown fox jumps over the lazy dog. ".repeat(4_000);
        for _ in 0..512 {
            for _ in 0..64 {
                state = state.wrapping_mul(6_364_136_223_846_793_005) ^ (state >> 13) ^ 1;
                out.push((state >> 33) as u8);
            }
        }
        out
    }

    // Cross-decode receipt over the marker'd raw shape — the audit grid's
    // canonical decode source, where every engine can decode every body
    // (liblzma's raw LZMA1 decoder only terminates on the end-of-stream
    // marker, so that shape is required for the liblzma decode rows).
    #[test]
    fn c_legs_cross_decode_the_marker_d_shape() {
        let sample = sample();
        let dict = 1u32 << 23;
        let sources: Vec<(&str, Vec<u8>, Vec<u8>)> = vec![
            // lazippy's own marker'd raw stream
            {
                let (_, stream) =
                    crate::enc::encode_lzma_raw(&sample, 3, 0, 2, dict, true).expect("ours");
                ("ours", props5(dict).to_vec(), stream)
            },
            // liblzma's raw LZMA1 body (its encoder emits the EOPM)
            {
                let (props, body) = liblzma_encode(&sample, dict).expect("liblzma");
                ("liblzma", props, body)
            },
        ];
        for (src, props, body) in sources {
            for (dname, decoded) in [
                (
                    "sevenzip_sdk_c25",
                    sevenzip_decode(&body, &props, sample.len()),
                ),
                ("p7zip_c1602", p7zip_decode(&body, &props, sample.len())),
                ("liblzma_xz56", liblzma_decode(&body, &props, sample.len())),
                (
                    "ours_native",
                    crate::decode::decode_7z(&body, &props, sample.len() as u64),
                ),
            ] {
                assert_eq!(
                    decoded.expect(dname),
                    sample,
                    "{dname} reads {src}'s marker'd stream"
                );
            }
        }
    }

    // Cross-decode receipt over the marker-less sized shape (the 7z-folder
    // / production `.lzma` convention): the two C SDKs and lazippy decode
    // each other's bodies; liblzma's raw decoder is the one engine that
    // cannot reach this shape (no size-aware termination on raw LZMA1 —
    // documented in the audit receipt).
    #[test]
    fn c_legs_cross_decode_the_marker_less_sized_shape() {
        let sample = sample();
        let dict = 1u32 << 23;
        let sources: Vec<(&str, Vec<u8>, Vec<u8>)> = vec![
            {
                let (_, stream) =
                    crate::enc::encode_lzma_raw(&sample, 3, 0, 2, dict, false).expect("ours");
                ("ours", props5(dict).to_vec(), stream)
            },
            {
                let (props, body) = sevenzip_encode(&sample, dict).expect("7zip");
                ("7zip", props, body)
            },
            {
                let (props, body) = p7zip_encode(&sample, dict).expect("p7zip");
                ("p7zip", props, body)
            },
        ];
        for (src, props, body) in sources {
            for (dname, decoded) in [
                (
                    "sevenzip_sdk_c25",
                    sevenzip_decode(&body, &props, sample.len()),
                ),
                ("p7zip_c1602", p7zip_decode(&body, &props, sample.len())),
                (
                    "ours_native",
                    crate::decode::decode_7z(&body, &props, sample.len() as u64),
                ),
            ] {
                assert_eq!(
                    decoded.expect(dname),
                    sample,
                    "{dname} reads {src}'s marker-less body"
                );
            }
        }
    }

    // Byte-shape receipt: all three C legs emit the 7z-style 5-byte props
    // (93 = lc3/lp0/pb2) for the caller's dict.
    #[test]
    fn c_legs_props_blobs_word_the_same() {
        let sample = sample();
        let dict = 1u32 << 23;
        for (name, encoded) in [
            ("7zip", sevenzip_encode(&sample, dict)),
            ("p7zip", p7zip_encode(&sample, dict)),
            ("liblzma", liblzma_encode(&sample, dict)),
        ] {
            let (props, _) = encoded.expect(name);
            assert_eq!(props, props5(dict).to_vec(), "{name} props5");
        }
    }
}
