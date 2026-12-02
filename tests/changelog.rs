//! Every version in Cargo.toml needs release notes, since the release
//! workflow publishes the CHANGELOG.md section for the tag.

#[test]
fn changelog_has_notes_for_this_version() {
    let log = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/CHANGELOG.md")).unwrap();
    let v = env!("CARGO_PKG_VERSION");
    assert!(log.contains(&format!("\n## [{v}] - ")), "CHANGELOG.md needs a dated `## [{v}] - YYYY-MM-DD` section");
    assert!(log.contains(&format!("\n[{v}]: https://")), "CHANGELOG.md needs a `[{v}]: ` link at the bottom");
    assert!(log.contains("\n## [Unreleased]"), "keep an `## [Unreleased]` section for upcoming changes");
}
