//! Decode wall instrument for the multi-symbol / fan-out literal campaign.
//!
//! ```text
//! cargo run --release --example msd_wall -- <reps> <file.lzma>...
//! ```
//!
//! For every classic `.lzma` stream (13-byte header, sized or end-marker
//! form) this decodes it `reps` times through the crate's public
//! [`lazippy::decode::decode`] API and through the `lzma-rust2` reference
//! reader, checks both outputs are byte-identical (and, when
//! `MSD_RAW_DIR` names a directory holding `<stem>` — the file name minus
//! `.lzma` — against that original), and prints the median wall of each as
//! MiB/s of decoded output. One row per stream, tab-separated:
//!
//! `stream  out_bytes  lazippy_MiB/s  rust2_MiB/s  lazippy/rust2`
//!
//! Files named `*.lzma2raw` are raw LZMA2 chunk streams (`xz
//! --format=raw --lzma2=dict=1MiB`), decoded through
//! [`lazippy::decode::lzma2::decode_lzma2`] with dict code 16 (1 MiB); their
//! output length comes from the original under `MSD_RAW_DIR` (required).

use std::io::Read;
use std::time::Instant;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn rust2_decode(stream: &[u8]) -> Vec<u8> {
    let mut reader =
        lzma_rust2::LzmaReader::new_mem_limit(stream, u32::MAX, None).expect("rust2 reader");
    let mut out = Vec::new();
    reader.read_to_end(&mut out).expect("rust2 decode");
    out
}

const LZMA2_DICT_CODE: u8 = 16; // 1 MiB

fn rust2_decode_lzma2(stream: &[u8]) -> Vec<u8> {
    let mut reader = lzma_rust2::Lzma2Reader::new(stream, 1 << 20, None);
    let mut out = Vec::new();
    reader.read_to_end(&mut out).expect("rust2 lzma2 decode");
    out
}

fn main() {
    let mut args = std::env::args().skip(1);
    let reps: usize = args
        .next()
        .and_then(|s| s.parse().ok())
        .expect("usage: msd_wall <reps> <file.lzma>...");
    let raw_dir = std::env::var_os("MSD_RAW_DIR").map(std::path::PathBuf::from);
    println!("stream\tout_bytes\tlazippy_MiBps\trust2_MiBps\tlazippy_over_rust2");
    for path in args {
        let stream = std::fs::read(&path).expect("read stream");
        let lzma2_len = path.ends_with(".lzma2raw").then(|| {
            let dir = raw_dir
                .as_ref()
                .expect("MSD_RAW_DIR is required for .lzma2raw");
            let name = std::path::Path::new(&path)
                .file_name()
                .unwrap()
                .to_string_lossy();
            std::fs::metadata(dir.join(name.trim_end_matches(".lzma2raw")))
                .expect("original for .lzma2raw")
                .len()
        });
        let ours_decode = |s: &[u8]| match lzma2_len {
            Some(n) => lazippy::decode::lzma2::decode_lzma2(s, LZMA2_DICT_CODE, n).unwrap(),
            None => lazippy::decode::decode(s).unwrap(),
        };
        let ref_decode = |s: &[u8]| match lzma2_len {
            Some(_) => rust2_decode_lzma2(s),
            None => rust2_decode(s),
        };
        let reference = ref_decode(&stream);
        let ours = ours_decode(&stream);
        assert!(ours == reference, "{path}: lazippy != lzma-rust2");
        if let Some(dir) = &raw_dir {
            let name = std::path::Path::new(&path)
                .file_name()
                .unwrap()
                .to_string_lossy();
            let stem = name.trim_end_matches(".lzma2raw").trim_end_matches(".lzma");
            if let Ok(raw) = std::fs::read(dir.join(stem)) {
                assert!(ours == raw, "{path}: lazippy != original");
            }
        }
        let mib = ours.len() as f64 / (1024.0 * 1024.0);
        let mut ours_t = Vec::with_capacity(reps);
        let mut ref_t = Vec::with_capacity(reps);
        for _ in 0..reps {
            let t = Instant::now();
            let out = ours_decode(&stream);
            ours_t.push(t.elapsed().as_secs_f64());
            std::hint::black_box(out);
            let t = Instant::now();
            let out = ref_decode(&stream);
            ref_t.push(t.elapsed().as_secs_f64());
            std::hint::black_box(out);
        }
        let a = mib / median(ours_t);
        let b = mib / median(ref_t);
        let name = std::path::Path::new(&path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        println!("{name}\t{}\t{a:.1}\t{b:.1}\t{:.3}", ours.len(), a / b);
    }
}
