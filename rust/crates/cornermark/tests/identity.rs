//! The dev build keeps the Swift dev build's identity (scripts/build-app.sh), so macOS treats
//! it as the same app: same permissions, same link scheme.

use cornermark::identity::{self, Identity};

#[test]
fn dev_build_has_the_swift_dev_identity() {
    assert_eq!(
        identity::DEV,
        Identity { name: "Cornermark Dev", bundle_id: "local.emretufan.cornermark.dev", url_scheme: "cornermark-dev" }
    );
}

#[test]
fn release_build_has_the_swift_release_identity() {
    assert_eq!(identity::RELEASE, Identity { name: "Cornermark", bundle_id: "local.emretufan.cornermark", url_scheme: "cornermark" });
}

#[test]
fn builds_without_the_release_flag_are_dev() {
    // CORNERMARK_RELEASE is set only by the release bundle script, never by `cargo test`.
    assert_eq!(identity::current(), identity::DEV);
}
