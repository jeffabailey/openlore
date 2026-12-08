//! The build toolchain is one exact version, written once in rust-toolchain.toml,
//! and mise reads that file instead of naming a version of its own.

use std::path::PathBuf;

fn read(relative: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{path:?}: {err}"))
}

fn channel(toolchain_file: &str) -> Option<&str> {
    toolchain_file
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix("channel = "))
        .map(|value| value.trim_matches('"'))
}

fn is_exact_version(channel: &str) -> bool {
    let parts: Vec<&str> = channel.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

#[test]
fn rust_toolchain_toml_pins_one_exact_version() {
    let file = read("rust-toolchain.toml");
    let pinned = channel(&file).expect("rust-toolchain.toml names a channel");
    assert!(
        is_exact_version(pinned),
        "rust-toolchain.toml must pin an exact x.y.z toolchain, not `{pinned}`"
    );
    for component in ["\"rustfmt\"", "\"clippy\""] {
        assert!(
            file.contains(component),
            "rust-toolchain.toml installs {component}"
        );
    }
}

#[test]
fn mise_reads_rust_toolchain_toml_and_names_no_rust_version_of_its_own() {
    let mise = read("mise.toml");
    let rows: Vec<&str> = mise
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .collect();
    assert!(
        rows.contains(&r#"idiomatic_version_file_enable_tools = ["rust"]"#),
        "mise.toml must let mise read rust-toolchain.toml"
    );
    assert!(
        !rows
            .iter()
            .any(|line| line.starts_with("rust ") || line.starts_with("rust=")),
        "mise.toml must not pin rust itself: a second version would override rust-toolchain.toml"
    );
}

#[test]
fn an_exact_version_is_three_numbers() {
    assert!(is_exact_version("1.100.1"));
    for floating in ["stable", "1.100", "nightly-2026-12-01", "1.100.x", ""] {
        assert!(!is_exact_version(floating), "{floating}");
    }
}
