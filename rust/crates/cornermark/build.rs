fn main() {
    // `identity::current()` reads it at compile time.
    println!("cargo:rerun-if-env-changed=CORNERMARK_RELEASE");
}
