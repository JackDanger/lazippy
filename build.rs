//! Build script for lazippy.
//!
//! Idempotently installs git hooks from scripts/ into .git/hooks/ on every
//! `cargo build`. The hooks enforce formatting and prevent direct pushes to main.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=scripts/pre-commit");
    println!("cargo:rerun-if-changed=scripts/pre-push");
    // The confidence-audit competitor harness (`benches/competitors.rs`)
    // cc-builds the vendored 7-Zip-SDK / liblzma / p7zip C legs behind the
    // `ffi-anchor` feature — bench-only; the production path stays pure Rust.
    if std::env::var_os("CARGO_FEATURE_FFI_ANCHOR").is_some() {
        build_ffi_anchor();
    }
    // The whitebox tap cfgs (`src/decode/attr.rs::tap`) are provided through
    // RUSTFLAGS (--cfg lazippy_tap_<site>), not cargo features; register them
    // so cfg() checks stay lint-clean.
    for site in ["bits", "sym", "push", "match"] {
        println!("cargo::rustc-check-cfg=cfg(lazippy_tap_{site})");
    }
    install_git_hooks();
}

/// Bench-only competitor builds, behind the `ffi-anchor` feature.
///
/// Compiles the audited implementations' C legs into one static archive in
/// `OUT_DIR` and links it into the audit bench:
///
/// - 7-Zip 25.01 (`external/7zip`): `C/{LzmaEnc,LzmaDec,LzFind,LzFindOpt,
///   CpuArch,Alloc}.c` with `-DZ7_ST`, single-thread, `-O2` — the recipe
///   `scripts/encode_census/build_twin.sh` uses for the census twin. On
///   aarch64 the decode asm leg rides `-DZ7_LZMA_DEC_OPT` +
///   `Asm/arm64/LzmaDecOpt.S`, as in 7zip_gcc_c.mak.
/// - p7zip 16.02 (`external/p7zip`): `C/{LzmaEnc,LzmaDec,LzFind,Alloc}.c`
///   with `-D_7ZIP_ST`. Every defined external symbol is objcopy-prefixed
///   `lz16_` so the two SDK generations can share the bench binary.
/// - xz 5.6.4 (`external/xz`): liblzma via its own CMake, static.
fn build_ffi_anchor() {
    use std::path::PathBuf;
    use std::process::Command;

    fn run(cmd: &mut Command, what: &str) {
        let status = cmd.status().unwrap_or_else(|e| panic!("spawn {what}: {e}"));
        assert!(status.success(), "{what} failed: {status}");
    }
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let obj_dir = out_dir.join("ffi-anchor");
    let _ = std::fs::create_dir_all(&obj_dir);

    // Prefix every externally-defined symbol of a leg's objects with
    // `prefix` (objcopy + an nm-derived rename map), so SDK generations
    // can share the bench binary. The map covers a symbol's DEFINED name;
    // objcopy also rewrites undefined references to it across the leg.
    fn prefix_externs(prefix: &str, objs: &[PathBuf], obj_dir: &std::path::Path) {
        let mut syms: Vec<(String, String)> = Vec::new();
        for obj in objs {
            let output = Command::new("nm")
                .args(["-g", "--defined-only"])
                .arg(obj)
                .output()
                .expect("nm");
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                let mut parts = line.split_whitespace();
                let _addr = parts.next();
                let _kind = parts.next();
                let name = match parts.next() {
                    Some(n) => n.to_string(),
                    None => continue,
                };
                if name.is_empty()
                    || name.starts_with(prefix)
                    || matches!(name.as_str(), "__bss_start" | "_edata" | "_end")
                {
                    continue;
                }
                if syms.iter().all(|(old, _)| *old != name) {
                    syms.push((name.clone(), format!("{prefix}{name}")));
                }
            }
        }
        let mut map = String::new();
        for (old, new) in &syms {
            map.push_str(&format!("{old} {new}\n"));
        }
        let map_path = obj_dir.join(format!("rename-map{prefix}.txt"));
        std::fs::write(&map_path, &map).expect("write rename map");
        for obj in objs {
            run(
                Command::new("objcopy")
                    .arg(format!("--redefine-syms={}", map_path.display()))
                    .arg(obj),
                "objcopy symbol prefix",
            );
        }
    }

    // The archive input table: (subdir, C sources, defines). The bridge and
    // the two handled special cases (the 25.01 asm leg, liblzma) follow
    // below.
    let z7_dir = "external/7zip";
    let p7_dir = "external/p7zip";
    let z726_dir = "external/7zip-2606";
    let z7 = obj_dir.join("z7");
    let p7 = obj_dir.join("p7");
    let z726 = obj_dir.join("z726");
    let _ = std::fs::create_dir_all(&z7);
    let _ = std::fs::create_dir_all(&p7);
    let _ = std::fs::create_dir_all(&z726);

    let leg = |dir: &str, name: &str, obj: &std::path::Path, extra: &[&str]| -> PathBuf {
        let dst = obj.to_path_buf();
        run(
            Command::new("gcc")
                .args(["-O2", "-DNDEBUG", "-c"])
                .args(extra)
                .arg(format!("-I{dir}/C"))
                .arg(format!("{dir}/C/{name}"))
                .arg("-o")
                .arg(&dst),
            &format!("cc {dir}/C/{name}"),
        );
        dst
    };

    // ---- 7-Zip 25.01 ----
    let mut z7_objs = Vec::new();
    for name in [
        "LzmaEnc.c",
        "LzmaDec.c",
        "LzFind.c",
        "LzFindOpt.c",
        "CpuArch.c",
        "Alloc.c",
    ] {
        println!("cargo:rerun-if-changed={z7_dir}/C/{name}");
        let obj = z7.join(name.replace(".c", ".o"));
        let extra: &[&str] = if name == "LzmaDec.c" && cfg!(target_arch = "aarch64") {
            &["-DZ7_ST", "-DZ7_LZMA_DEC_OPT"]
        } else {
            &["-DZ7_ST"]
        };
        z7_objs.push(leg(z7_dir, name, &obj, extra));
    }
    if cfg!(target_arch = "aarch64") {
        println!("cargo:rerun-if-changed={z7_dir}/Asm/arm64/LzmaDecOpt.S");
        let obj = z7.join("LzmaDecOpt.o");
        run(
            Command::new("gcc")
                .args(["-O2", "-c"])
                .arg(format!("{z7_dir}/Asm/arm64/LzmaDecOpt.S"))
                .arg("-o")
                .arg(&obj),
            "cc 7zip arm64 decode asm leg",
        );
        z7_objs.push(obj);
    }

    // ---- p7zip 16.02 ----
    let is_macos = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos");
    let mut p7_objs = Vec::new();
    for name in ["LzmaEnc.c", "LzmaDec.c", "LzFind.c", "Alloc.c"] {
        println!("cargo:rerun-if-changed={p7_dir}/C/{name}");
        let obj = p7.join(name.replace(".c", ".o"));
        if !is_macos {
            p7_objs.push(leg(p7_dir, name, &obj, &["-D_7ZIP_ST"]));
        } else {
            // GNU objcopy rewrites Mach-O's `__compact_unwind` sections into
            // shapes Apple ld rejects (link fails in all four objects), so
            // on Darwin the lz16_ prefix rides the compile instead: build a
            // provisional object for the symbol map, then re-compile with
            // one `-D<sym>=lz16_<sym>` per externally-defined symbol.
            let pre = p7.join(format!("{}.pre", name.replace(".c", ".o")));
            leg(p7_dir, name, &pre, &["-D_7ZIP_ST"]);
            let mut defines: Vec<String> = Vec::new();
            let output = Command::new("nm")
                .args(["-g", "--defined-only"])
                .arg(&pre)
                .output()
                .expect("nm");
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                let mut parts = line.split_whitespace();
                let _addr = parts.next();
                let _kind = parts.next();
                match parts.next() {
                    Some(n)
                        if !n.is_empty()
                            && !n.starts_with("lz16_")
                            && !matches!(n, "__bss_start" | "_edata" | "_end") =>
                    {
                        // Darwin nms print Mach-O external symbols with the
                        // C identifier's leading underscore attached
                        // (`_LzmaDecode`); one underscore off recovers the
                        // source-level name the -D define must spell.
                        let sym = match n.strip_prefix('_') {
                            Some(s) if !s.starts_with('_') => s,
                            _ => n,
                        };
                        defines.push(format!("-D{sym}=lz16_{sym}"));
                    }
                    _ => {}
                }
            }
            let define_refs: Vec<&str> = defines.iter().map(String::as_str).collect();
            let mut extra: Vec<&str> = vec!["-D_7ZIP_ST"];
            extra.extend(define_refs);
            leg(p7_dir, name, &obj, &extra);
            let _ = std::fs::remove_file(&pre);
            p7_objs.push(obj);
        }
    }

    // Prefix every externally-defined p7zip symbol with `lz16_` so the two
    // SDK generations (25.01 and 16.02) cannot collide at link time. The
    // bridge hand-declares the handful of `lz16_`-named prototypes it calls.
    prefix_externs("lz16_", &p7_objs, &obj_dir);

    // ---- 7-Zip 26.06 (the family census oracle pin) ----
    // Same leg list and recipe as the 25.01 section (-DZ7_ST, aarch64 asm
    // decode leg under -DZ7_LZMA_DEC_OPT), every externally-defined symbol
    // objcopy-prefixed `z726_` (audit_bridge_2606.c hand-declares the
    // `z726_` prototypes it calls) so the 25.01 and 26.06 generations share
    // the bench binary for the pin-skew check.
    let mut z726_objs = Vec::new();
    for name in [
        "LzmaEnc.c",
        "LzmaDec.c",
        "LzFind.c",
        "LzFindOpt.c",
        "CpuArch.c",
        "Alloc.c",
    ] {
        println!("cargo:rerun-if-changed={z726_dir}/C/{name}");
        let obj = z726.join(name.replace(".c", ".o"));
        let extra: &[&str] = if name == "LzmaDec.c" && cfg!(target_arch = "aarch64") {
            &["-DZ7_ST", "-DZ7_LZMA_DEC_OPT"]
        } else {
            &["-DZ7_ST"]
        };
        z726_objs.push(leg(z726_dir, name, &obj, extra));
    }
    if cfg!(target_arch = "aarch64") {
        println!("cargo:rerun-if-changed={z726_dir}/Asm/arm64/LzmaDecOpt.S");
        let obj = z726.join("LzmaDecOpt.o");
        run(
            Command::new("gcc")
                .args(["-O2", "-c"])
                .arg(format!("{z726_dir}/Asm/arm64/LzmaDecOpt.S"))
                .arg("-o")
                .arg(&obj),
            "cc 7zip26 arm64 decode asm leg",
        );
        z726_objs.push(obj);
    }
    // On macOS the lz16_ names already rode the p7zip compiles (above) and
    // objcopy must not rewrite Mach-O objects (#31); the 26.06 / xz-5.8.5
    // pin legs have no Darwin recipe in this study — their objcopy rename
    // path is Linux/arm64 (CI does not enable the feature, so the default
    // feature set is untouched on every platform).
    if !is_macos {
        prefix_externs("lz16_", &p7_objs, &obj_dir);
        prefix_externs("z726_", &z726_objs, &obj_dir);
    }

    // ---- the bridge ----
    let bridge_obj = obj_dir.join("bridge.o");
    for src in [
        "scripts/ffi_anchor/audit_bridge.c",
        "scripts/ffi_anchor/audit_bridge_2606.c",
        "scripts/ffi_anchor/audit_bridge_58.c",
    ] {
        println!("cargo:rerun-if-changed={src}");
    }
    for inc in [
        "external/p7zip/C/LzmaEnc.h",
        "external/p7zip/C/LzmaDec.h",
        "external/7zip/C/LzmaEnc.h",
        "external/7zip/C/LzmaDec.h",
        "external/7zip-2606/C/LzmaEnc.h",
        "external/7zip-2606/C/LzmaDec.h",
        "external/xz/src/liblzma/api/lzma.h",
        "external/xz-584/src/liblzma/api/lzma.h",
    ] {
        println!("cargo:rerun-if-changed={inc}");
    }
    run(
        Command::new("gcc")
            .args([
                "-O2",
                "-DNDEBUG",
                "-c",
                "scripts/ffi_anchor/audit_bridge.c",
                // Newer compilers (gcc 14+, Apple clang) promote the bridge's
                // legacy incompatible-pointer-type LzmaDecode calls to
                // hard errors; the box's gcc 13 only warned. The audit
                // family's rows have always run with the warning.
                "-Wno-error=incompatible-pointer-types",
            ])
            .arg("-Iexternal/7zip/C")
            .arg("-Iexternal/p7zip/C")
            .arg("-Iexternal/xz/src/liblzma/api")
            .arg("-o")
            .arg(&bridge_obj),
        "cc audit_bridge.c",
    );
    let bridge26_obj = obj_dir.join("bridge2606.o");
    run(
        Command::new("gcc")
            .args([
                "-O2",
                "-DNDEBUG",
                "-c",
                "scripts/ffi_anchor/audit_bridge_2606.c",
            ])
            .arg("-Iexternal/7zip-2606/C")
            .arg("-o")
            .arg(&bridge26_obj),
        "cc audit_bridge_2606.c",
    );
    let bridge58_obj = obj_dir.join("bridge58.o");
    run(
        Command::new("gcc")
            .args([
                "-O2",
                "-DNDEBUG",
                "-c",
                "scripts/ffi_anchor/audit_bridge_58.c",
            ])
            .arg("-Iexternal/xz-584/src/liblzma/api")
            .arg("-o")
            .arg(&bridge58_obj),
        "cc audit_bridge_58.c",
    );

    // ---- xz 5.6.4 liblzma via its own cmake ----
    println!("cargo:rerun-if-changed=external/xz/src/liblzma/api/lzma.h");
    let xz_build = out_dir.join("xz-cmake");
    // The static lib lands at the cmake build root (5.6.x), with a
    // src/liblzma fallback for autotools-style layouts.
    let xz_lib = [
        xz_build.join("liblzma.a"),
        xz_build.join("src/liblzma/liblzma.a"),
    ]
    .into_iter()
    .find(|p| p.exists());
    if xz_lib.is_none() {
        run(
            Command::new("cmake").args([
                "-S",
                "external/xz",
                "-B",
                xz_build.to_str().unwrap(),
                "-DCMAKE_BUILD_TYPE=Release",
                "-DBUILD_SHARED_LIBS=OFF",
            ]),
            "cmake configure xz",
        );
        run(
            Command::new("cmake")
                .arg("--build")
                .arg(xz_build.to_str().unwrap())
                .args(["--target", "liblzma"]),
            "cmake build xz liblzma",
        );
    }
    let xz_lib = [
        xz_build.join("liblzma.a"),
        xz_build.join("src/liblzma/liblzma.a"),
    ]
    .into_iter()
    .find(|p| p.exists())
    .expect("cmake produced liblzma.a");

    // ---- xz 5.8.5 liblzma, same cmake recipe, symbols renamed ----
    // The pin-check generation of liblzma: build it into its own cmake
    // dir, copy the static archive into the audit dir and objcopy-prefix
    // every externally-defined symbol `xz58_` (audit_bridge_58.c declares
    // the renamed prototypes) so both liblzma generations share the bench
    // binary without any per-symbol transaction risk.
    // The cmake dir is stamped with the vendored pin's VERSION (read from
    // the API header) so a pin jump can never reuse a stale cache.
    let xz584_dir = "external/xz-584";
    println!("cargo:rerun-if-changed={xz584_dir}/src/liblzma/api/lzma.h");
    println!("cargo:rerun-if-changed={xz584_dir}/src/liblzma/api/lzma/version.h");
    let version_h = std::fs::read_to_string(format!("{xz584_dir}/src/liblzma/api/lzma/version.h"))
        .expect("read xz version.h");
    let mut ver = Vec::new();
    for macro_name in ["MAJOR", "MINOR", "PATCH"] {
        ver.push(
            version_h
                .lines()
                .find_map(|l| {
                    l.trim()
                        .strip_prefix(&format!("#define LZMA_VERSION_{macro_name} "))
                })
                .map(|v| v.trim().to_string())
                .unwrap_or_else(|| "?".to_string()),
        );
    }
    let xz_pin = ver.join(".");
    let xz584_build = out_dir.join(format!("xz{xz_pin}-cmake"));
    let xz584_src_lib = [
        xz584_build.join("liblzma.a"),
        xz584_build.join("src/liblzma/liblzma.a"),
    ]
    .into_iter()
    .find(|p| p.exists());
    if xz584_src_lib.is_none() {
        run(
            Command::new("cmake").args([
                "-S",
                xz584_dir,
                "-B",
                xz584_build.to_str().unwrap(),
                "-DCMAKE_BUILD_TYPE=Release",
                "-DBUILD_SHARED_LIBS=OFF",
            ]),
            "cmake configure xz584",
        );
        run(
            Command::new("cmake")
                .arg("--build")
                .arg(xz584_build.to_str().unwrap())
                .args(["--target", "liblzma"]),
            "cmake build xz584 liblzma",
        );
    }
    let xz584_src_lib = [
        xz584_build.join("liblzma.a"),
        xz584_build.join("src/liblzma/liblzma.a"),
    ]
    .into_iter()
    .find(|p| p.exists())
    .expect("cmake produced xz584 liblzma.a");
    let xz584_lib = obj_dir.join("liblzma584.a");
    std::fs::copy(&xz584_src_lib, &xz584_lib).expect("copy xz584 liblzma.a");
    // The rename map: union of every member's defined symbols (nm prints
    // per-member blocks over the whole archive).
    {
        let output = Command::new("nm")
            .args(["-g", "--defined-only"])
            .arg(&xz584_lib)
            .output()
            .expect("nm xz584 archive");
        let mut syms: Vec<(String, String)> = Vec::new();
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let name = match line.split_whitespace().last() {
                Some(n) if !n.is_empty() => n.to_string(),
                _ => continue,
            };
            if name.starts_with("xz58_")
                || matches!(name.as_str(), "__bss_start" | "_edata" | "_end")
            {
                continue;
            }
            if syms.iter().all(|(old, _)| *old != name) {
                syms.push((name.clone(), format!("xz58_{name}")));
            }
        }
        let mut map = String::new();
        for (old, new) in &syms {
            map.push_str(&format!("{old} {new}\n"));
        }
        let map_path = obj_dir.join("liblzma584-rename-map.txt");
        std::fs::write(&map_path, &map).expect("write xz584 rename map");
        run(
            Command::new("objcopy")
                .arg(format!("--redefine-syms={}", map_path.display()))
                .arg(&xz584_lib),
            "objcopy xz584 archive symbol prefix",
        );
    }

    // ---- pack + link ----
    // Link order matters for static archives: the audit archive (with
    // bridge.o) is processed first and its undefined `lzma_*` symbols
    // resolve from liblzma behind it.
    let archive = out_dir.join("liblzmaaudit.a");
    let _ = std::fs::remove_file(&archive);
    {
        let mut c = Command::new("ar");
        c.arg("rcs").arg(&archive);
        for o in z7_objs
            .iter()
            .chain(p7_objs.iter())
            .chain(z726_objs.iter())
            .chain(std::iter::once(&bridge_obj))
            .chain(std::iter::once(&bridge26_obj))
            .chain(std::iter::once(&bridge58_obj))
        {
            c.arg(o);
        }
        run(&mut c, "ar pack audit archive");
    }

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-search=native={}", obj_dir.display());
    println!("cargo:rustc-link-lib=static=lzmaaudit");
    println!(
        "cargo:rustc-link-search=native={}",
        xz_lib.parent().unwrap().display()
    );
    // liblzma must sit behind liblzmaaudit so the bridge's `lzma_*`
    // references resolve; the renamed 5.8.4 archive behind it supplies the
    // bridge58's `xz58_*` names.
    println!("cargo:rustc-link-lib=static=lzma");
    println!("cargo:rustc-link-lib=static=lzma584");
}

fn install_git_hooks() {
    let git = std::path::Path::new(".git");
    if !git.is_dir() {
        return; // missing or a file (git worktree)
    }
    install_hook("scripts/pre-commit", ".git/hooks/pre-commit");
    install_hook("scripts/pre-push", ".git/hooks/pre-push");
}

fn install_hook(src: &str, dst: &str) {
    let src = std::path::Path::new(src);
    let dst = std::path::Path::new(dst);

    if !src.exists() {
        return;
    }

    let needs_update = !dst.exists() || {
        let src_mtime = src.metadata().and_then(|m| m.modified()).ok();
        let dst_mtime = dst.metadata().and_then(|m| m.modified()).ok();
        src_mtime > dst_mtime
    };

    if needs_update {
        let content = std::fs::read(src).unwrap_or_else(|_| panic!("read {}", src.display()));
        std::fs::write(dst, &content).unwrap_or_else(|_| panic!("write {}", dst.display()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dst, std::fs::Permissions::from_mode(0o755))
                .unwrap_or_else(|_| panic!("chmod +x {}", dst.display()));
        }
    }
}
