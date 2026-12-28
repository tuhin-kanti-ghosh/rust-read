fn main() {
    for lib in ["poppler-glib", "cairo", "glib-2.0", "gobject-2.0"] {
        pkg_config::Config::new()
            .atleast_version("0.0.1")
            .probe(lib)
            .unwrap_or_else(|e| panic!("missing system library {lib}: {e}"));
    }
    println!("cargo:rerun-if-changed=build.rs");
}
