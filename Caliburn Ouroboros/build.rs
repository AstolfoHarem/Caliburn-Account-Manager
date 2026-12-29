//! Puts the icon, the version and the manifest into the program.
fn main() {
    println!("cargo:rerun-if-changed=assets/app.res");
    println!("cargo:rustc-link-arg-bins={}/assets/app.res", std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
}
