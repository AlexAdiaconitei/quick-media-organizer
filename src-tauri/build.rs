use std::process::Command;

const MANIFEST: &str = "windows-app-manifest.xml";

/// Resolves the repository this build comes from, so the app can link to it
/// without anyone hardcoding a fork's URL: GITHUB_REPOSITORY in CI, the git
/// "origin" remote otherwise.
fn repository_url() -> Option<String> {
    if let Ok(slug) = std::env::var("GITHUB_REPOSITORY") {
        if !slug.trim().is_empty() {
            return Some(format!("https://github.com/{}", slug.trim()));
        }
    }

    let output = Command::new("git")
        .args(["remote", "get-url", "origin"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }

    let remote = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let remote = remote.strip_suffix(".git").unwrap_or(&remote).to_string();

    // git@github.com:owner/repo -> https://github.com/owner/repo
    if let Some(path) = remote.strip_prefix("git@github.com:") {
        return Some(format!("https://github.com/{path}"));
    }
    remote.starts_with("http").then_some(remote)
}

/// tauri-build only attaches the application manifest to the app binary. Test
/// binaries that link the dialogs need it as well: without Common Controls v6
/// Windows refuses to load them (STATUS_ENTRYPOINT_NOT_FOUND). Cargo cannot
/// target the unit-test binary alone, so the linker embeds the same manifest
/// in everything and tauri-build is told not to add a second copy.
fn embed_manifest_with_the_linker() -> bool {
    let target = |name: &str| std::env::var(name).unwrap_or_default();
    if target("CARGO_CFG_TARGET_OS") != "windows" || target("CARGO_CFG_TARGET_ENV") != "msvc" {
        return false;
    }
    let manifest = std::path::Path::new(&target("CARGO_MANIFEST_DIR")).join(MANIFEST);
    println!("cargo:rerun-if-changed={MANIFEST}");
    println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
    true
}

fn main() {
    println!("cargo:rerun-if-env-changed=GITHUB_REPOSITORY");
    if let Some(url) = repository_url() {
        println!("cargo:rustc-env=QMO_REPOSITORY_URL={url}");
    }

    let mut attributes = tauri_build::Attributes::new();
    if embed_manifest_with_the_linker() {
        attributes = attributes
            .windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest());
    }
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
