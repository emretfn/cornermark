//! `cargo run -p l10n-check`: checks the Rust code's strings and the 40 catalogs in
//! `Localization/` against each other. Prints `RESULT ok`, or the problems and exits 1.

fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(3).expect("repository root");
    let report = l10n_check::check_repo(root);
    print!("{}", report.render());
    if !report.problems.is_empty() {
        std::process::exit(1);
    }
}
