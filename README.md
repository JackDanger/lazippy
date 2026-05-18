# lazippy

> **Part of the [7-zippy](https://github.com/JackDanger/7zippy) family** — pure-Rust compression tooling.
> Full suite: `cargo add sevenzippy`  |  This crate: `cargo add lazippy`

Pure-Rust LZMA encoder/decoder and drop-in replacement for the `lzma` command.
Handles `.lzma` files (13-byte header + raw LZMA stream).

**lazippy is the LZMA primitive.** xzippy (`.xz` files) builds on lazippy's range
coder in Phase 2. bcjzippy (BCJ2) uses lazippy for its inner LZMA stream today.

## Install

```bash
cargo install lazippy
```

## Use as a library

```toml
[dependencies]
lazippy = "0.0.1"
```

## Build & Test

```sh
cargo build
cargo test
cargo test -- --include-ignored   # run all tests including #[ignore] stubs
cargo bench --no-run               # verify bench targets compile
```

## Phase 2

Phase 1 wraps `lzma-rust2`. Phase 2 replaces the range coder and
literal/match decoders with a native pure-Rust implementation. xzippy
will then depend on lazippy's native engine for its LZMA2 chunk framing.

See [STATUS.md](./STATUS.md) for the current implementation state.
