//! The design system's gallery: `cargo run -p cornermark-design -- --snap gallery.png --scale 2`.
//! With `--icons`, the icon sheet instead.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--icons") {
        cornermark_design::gallery::icon_sheet().args(args.into_iter().filter(|a| a != "--icons")).run();
    } else {
        cornermark_design::gallery::app().run();
    }
}
