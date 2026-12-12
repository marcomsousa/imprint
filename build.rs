fn main() {
    let cups3 = pkg_config::Config::new()
        .atleast_version("3.0")
        .cargo_metadata(false)
        .probe("cups3")
        .expect("libcups 3.0+ (cups3.pc) is required");

    let poppler = pkg_config::Config::new()
        .atleast_version("0.80")
        .cargo_metadata(false)
        .probe("poppler-glib")
        .expect("poppler-glib >= 0.80 is required");

    let mut build = cc::Build::new();
    build.file("csrc/cups3_shim.c");
    build.file("csrc/pdf_shim.c");
    build.include("csrc");
    for path in cups3.include_paths.iter().chain(&poppler.include_paths) {
        build.include(path);
    }
    build.flag_if_supported("-Wall");
    build.flag_if_supported("-Wextra");
    build.compile("cups3_shim");

    // Emit native library link flags after cups3_shim so single-pass GNU ld
    // resolves shim symbols cleanly under --as-needed.
    pkg_config::Config::new()
        .atleast_version("3.0")
        .probe("cups3")
        .expect("libcups 3.0+ (cups3.pc) is required");
    pkg_config::Config::new()
        .atleast_version("0.80")
        .probe("poppler-glib")
        .expect("poppler-glib >= 0.80 is required");

    println!("cargo:rerun-if-changed=csrc/cups3_shim.c");
    println!("cargo:rerun-if-changed=csrc/cups3_shim.h");
    println!("cargo:rerun-if-changed=csrc/pdf_shim.c");
    println!("cargo:rerun-if-changed=csrc/pdf_shim.h");

    compile_gettext_catalogs();
}

fn compile_gettext_catalogs() {
    let out_dir = std::path::PathBuf::from(
        std::env::var_os("OUT_DIR").expect("OUT_DIR should be set by Cargo"),
    );
    let locale_dir = out_dir.join("locale");
    let _ = std::fs::create_dir_all(&locale_dir);
    println!("cargo:rustc-env=IMPRINT_BUILD_LOCALEDIR={}", locale_dir.display());
    println!("cargo:rerun-if-changed=po/LINGUAS");

    let Ok(linguas) = std::fs::read_to_string("po/LINGUAS") else {
        return;
    };

    for line in linguas.lines() {
        let lang = line.trim();
        if lang.is_empty() || lang.starts_with('#') {
            continue;
        }
        let po_path = format!("po/{lang}.po");
        println!("cargo:rerun-if-changed={po_path}");
        if !std::path::Path::new(&po_path).exists() {
            continue;
        }

        let mo_dir = locale_dir.join(lang).join("LC_MESSAGES");
        std::fs::create_dir_all(&mo_dir).expect("create locale output dir");
        let mo_path = mo_dir.join("imprint.mo");

        let status = std::process::Command::new("msgfmt")
            .args(["--check", "--strict", &po_path, "-o"])
            .arg(&mo_path)
            .status()
            .expect("msgfmt should be available to compile translation catalogs");
        assert!(status.success(), "msgfmt failed compiling {po_path}");
    }
}
