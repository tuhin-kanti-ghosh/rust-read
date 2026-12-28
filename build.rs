use std::{env, path::PathBuf, process::Command};

fn main() {
    let mut native = cc::Build::new();
    for lib in ["poppler-glib", "cairo", "glib-2.0", "gobject-2.0"] {
        let pkg = pkg_config::Config::new()
            .probe(lib)
            .unwrap_or_else(|e| panic!("missing system library {lib}: {e}"));
        native.includes(pkg.include_paths);
    }
    native.file("src/outline.c").compile("outline");
    println!("cargo:rerun-if-changed=src/outline.c");
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_windows_icon();
    }
}

fn embed_windows_icon() {
    let target = env::var("TARGET").expect("Cargo must set TARGET");
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo must set OUT_DIR"));
    let assets =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("missing manifest directory"))
            .join("packaging/icons");
    println!("cargo:rerun-if-changed=packaging/icons/rust-read.rc");
    println!("cargo:rerun-if-changed=packaging/icons/rust-read.ico");

    let (mut compiler, resource) = if target.ends_with("-msvc") {
        let tool = cc::windows_registry::find_tool(&target, "rc.exe")
            .expect("Windows SDK resource compiler (rc.exe) is required");
        let resource = out_dir.join("rust-read.res");
        let mut compiler = tool.to_command();
        compiler
            .arg("/nologo")
            .arg("/fo")
            .arg(&resource)
            .arg("rust-read.rc");
        (compiler, resource)
    } else {
        println!("cargo:rerun-if-env-changed=WINDRES");
        let tool = env::var_os("WINDRES").unwrap_or_else(|| "windres".into());
        let resource = out_dir.join("rust-read-icon.o");
        let mut compiler = Command::new(tool);
        compiler
            .args(["-i", "rust-read.rc", "-O", "coff", "-o"])
            .arg(&resource);
        (compiler, resource)
    };
    let status = compiler
        .current_dir(assets)
        .status()
        .expect("could not run the Windows resource compiler");
    assert!(status.success(), "could not embed the Windows app icon");
    println!("cargo:rustc-link-arg-bin=rust-read={}", resource.display());
}
