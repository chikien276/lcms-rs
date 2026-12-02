//! Builds the C reference: src/*.c ONLY (GPL plugins are never compiled).
//! Shim TUs in c/shim_*.c that #include a src/*.c file replace that file.
use std::{collections::HashSet, fs, path::PathBuf};

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    // The C reference is the upstream Little-CMS checkout in the `littlecms` git submodule.
    let root = manifest.parent().unwrap().join("littlecms");
    let src = root.join("src");
    if !src.join("cmsxform.c").exists() {
        panic!(
            "C reference sources not found in {}; run `git submodule update --init` (or clone with --recurse-submodules)",
            root.display()
        );
    }
    let cdir = manifest.join("c");

    // shims: collect replaced sources
    let mut shims = Vec::new();
    let mut replaced = HashSet::new();
    for e in fs::read_dir(&cdir).unwrap() {
        let p = e.unwrap().path();
        let n = p.file_name().unwrap().to_string_lossy().to_string();
        if n.starts_with("shim_") && n.ends_with(".c") {
            let text = fs::read_to_string(&p).unwrap();
            for l in text.lines() {
                if let Some(i) = l.find("#include \"../../littlecms/src/") {
                    let rest = &l[i + "#include \"../../littlecms/src/".len()..];
                    if let Some(j) = rest.find('"') {
                        replaced.insert(rest[..j].to_string());
                    }
                }
            }
            shims.push(p);
        }
    }

    let mut build = cc::Build::new();
    build
        .include(&src)
        .include(root.join("include"))
        // utils/transicc/transicc.c (shim_utils_common.c) includes "utils.h", which lives in utils/common.
        .include(root.join("utils").join("common"))
        .opt_level(2)
        .warnings(false)
        .std("c99")
        .flag_if_supported("-ffp-contract=off")
        .flag_if_supported("-fno-fast-math")
        .flag_if_supported("-fno-strict-aliasing")
        .define("CMS_NO_REGISTER_KEYWORD", None)
        .flag("-include")
        .flag(cdir.join("ref_libm.h").to_str().unwrap());
    // CMS_DONT_USE_FAST_FLOOR / CMS_NO_HALF_SUPPORT / CMS_USE_BIG_ENDIAN intentionally undefined.
    if std::env::var("CARGO_CFG_TARGET_ARCH").unwrap() == "x86_64" {
        build.flag("-msse2").flag("-mfpmath=sse");
    }

    let mut files: Vec<PathBuf> = fs::read_dir(&src)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().map_or(false, |x| x == "c"))
        .filter(|p| !replaced.contains(p.file_name().unwrap().to_str().unwrap()))
        .collect();
    files.sort();
    shims.sort();
    for f in files.iter().chain(shims.iter()) {
        build.file(f);
    }
    build.compile("lcms2ref");

    build_stock(&root);

    println!("cargo:rerun-if-changed={}", src.display());
    println!("cargo:rerun-if-changed={}", cdir.display());
    println!("cargo:rerun-if-changed=build.rs");
}

/// The "stock" reference: src/*.c compiled exactly as upstream would be (no shims, NO `ref_libm.h`, no fixed
/// clock), so its `pow`/`exp`/... calls resolve to the platform libm. Used by tests/stock_c_fidelity.rs.
///
/// Its symbols would collide with the shimmed `lcms2ref` library (same names), so every external symbol is
/// renamed `lcmsstock_<name>` with `-Dname=lcmsstock_name`. The symbol list is not guessed from headers: pass 1
/// compiles the objects and reads their defined global symbols with `nm`, pass 2 recompiles with the macros.
/// Requires `nm` on PATH (binutils or Apple's). Source files are not modified.
fn build_stock(root: &PathBuf) {
    let src = root.join("src");
    let mut files: Vec<PathBuf> = fs::read_dir(&src)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().map_or(false, |x| x == "c"))
        .collect();
    files.sort();
    let make = || {
        let mut b = cc::Build::new();
        b.include(&src)
            .include(root.join("include"))
            .opt_level(2)
            .warnings(false)
            .std("c99")
            .flag_if_supported("-ffp-contract=off")
            .flag_if_supported("-fno-fast-math")
            .flag_if_supported("-fmath-errno")
            .flag_if_supported("-fno-strict-aliasing")
            .define("CMS_NO_REGISTER_KEYWORD", None);
        if std::env::var("CARGO_CFG_TARGET_ARCH").unwrap() == "x86_64" {
            b.flag("-msse2").flag("-mfpmath=sse");
        }
        for f in &files {
            b.file(f);
        }
        b
    };
    // Pass 1: objects only (separate output dir so they are not linked into the final lib).
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let pass1 = out.join("stock_pass1");
    fs::create_dir_all(&pass1).unwrap();
    let mut b1 = make();
    b1.out_dir(&pass1);
    let objs = b1.compile_intermediates();
    let apple = std::env::var("CARGO_CFG_TARGET_VENDOR").unwrap() == "apple";
    let mut syms = std::collections::BTreeSet::new();
    for o in &objs {
        let r = std::process::Command::new("nm").arg("-g").arg(o).output().expect("`nm` is required for the stock C build");
        assert!(r.status.success(), "nm failed on {}", o.display());
        for l in String::from_utf8_lossy(&r.stdout).lines() {
            let f: Vec<&str> = l.split_whitespace().collect();
            // "<addr> <type> <name>"; defined global symbols have an uppercase type other than U/w/v.
            if f.len() == 3 && f[1].len() == 1 && f[1].chars().all(|c| c.is_ascii_uppercase() && c != 'U' && c != 'W' && c != 'V') {
                let n = if apple { f[2].strip_prefix('_').unwrap_or(f[2]) } else { f[2] };
                syms.insert(n.to_string());
            }
        }
    }
    assert!(syms.contains("cmsCreateContext"), "nm symbol scan found nothing useful: {syms:?}");
    // Pass 2: renamed.
    let mut b2 = make();
    for s in &syms {
        b2.define(s, Some(format!("lcmsstock_{s}").as_str()));
    }
    b2.compile("lcms2stock");
}
