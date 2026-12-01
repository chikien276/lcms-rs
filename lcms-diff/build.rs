//! Builds the C reference: src/*.c ONLY (GPL plugins are never compiled).
//! Shim TUs in c/shim_*.c that #include a src/*.c file replace that file.
use std::{collections::HashSet, fs, path::PathBuf};

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.parent().unwrap().parent().unwrap().to_path_buf();
    let src = root.join("src");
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
                if let Some(i) = l.find("#include \"../../../src/") {
                    let rest = &l[i + "#include \"../../../src/".len()..];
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

    println!("cargo:rerun-if-changed={}", src.display());
    println!("cargo:rerun-if-changed={}", cdir.display());
    println!("cargo:rerun-if-changed=build.rs");
}
