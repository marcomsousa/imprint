fn main() {
    let cups3 = pkg_config::Config::new()
        .atleast_version("3.0")
        .cargo_metadata(false)
        .probe("cups3")
        .expect("libcups 3.0+ (cups3.pc) is required");

    let mut build = cc::Build::new();
    build.file("csrc/cups3_shim.c");
    build.include("csrc");
    for path in &cups3.include_paths {
        build.include(path);
    }
    build.flag_if_supported("-Wall");
    build.flag_if_supported("-Wextra");
    build.compile("cups3_shim");

    // Emit cups3 link flags after cups3_shim so single-pass GNU ld resolves
    // cups3_shim's libcups3 symbols cleanly under --as-needed.
    pkg_config::Config::new()
        .atleast_version("3.0")
        .probe("cups3")
        .expect("libcups 3.0+ (cups3.pc) is required");

    println!("cargo:rerun-if-changed=csrc/cups3_shim.c");
    println!("cargo:rerun-if-changed=csrc/cups3_shim.h");
}
