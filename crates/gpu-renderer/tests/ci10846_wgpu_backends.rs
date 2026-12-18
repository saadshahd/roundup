#![allow(clippy::expect_used)]

use std::fs;
use std::path::Path;

fn wgpu_features(manifest: &str, table: &str) -> Vec<String> {
    let mut in_table = false;
    for line in manifest.lines() {
        if line.starts_with('[') {
            in_table = line.trim() == table;
        } else if in_table && line.starts_with("wgpu") {
            let list = line.split("features = [").nth(1).expect("features");
            let list = list.split(']').next().expect("list");
            return list
                .split(',')
                .map(|f| f.trim().trim_matches('"').to_string())
                .collect();
        }
    }
    Vec::new()
}

fn manifests() -> Vec<String> {
    ["gpu-renderer", "gpu-terminal-engine"]
        .iter()
        .map(|c| {
            let p = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join(c)
                .join("Cargo.toml");
            fs::read_to_string(p).expect("manifest")
        })
        .collect()
}

#[test]
fn ci10846a_macos_compiles_only_the_metal_backend() {
    for m in manifests() {
        assert!(wgpu_features(&m, "[dependencies]").is_empty());
        let f = wgpu_features(&m, "[target.'cfg(target_os = \"macos\")'.dependencies]");
        assert_eq!(f, ["std", "wgsl", "metal"]);
    }
}

#[test]
fn ci10846b_linux_and_windows_keep_their_backends() {
    for m in manifests() {
        let linux = wgpu_features(&m, "[target.'cfg(target_os = \"linux\")'.dependencies]");
        assert_eq!(linux, ["std", "wgsl", "vulkan"]);
        let win = wgpu_features(&m, "[target.'cfg(target_os = \"windows\")'.dependencies]");
        assert_eq!(win, ["std", "wgsl", "vulkan", "dx12"]);
    }
}
