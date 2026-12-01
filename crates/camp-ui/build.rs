fn main() {
    // rust-embed tracks existing files, but adding an asset must also rebuild
    // the embedded directory listing in release binaries.
    println!("cargo:rerun-if-changed=assets");
}
