//! Automated repository hygiene, 7-bit ASCII, zero UTF-8 BOM, naming, and architecture gates.

use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn walk_source_files(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if matches!(name.as_str(), "target" | ".git" | "Logs" | "Backups") {
                continue;
            }
            walk_source_files(&path, out);
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            let low = ext.to_ascii_lowercase();
            if matches!(
                low.as_str(),
                "rs" | "toml" | "md" | "manifest" | "ps1" | "sh" | "yml" | "yaml" | "iss"
            ) {
                out.push(path);
            }
        }
    }
}

#[test]
fn all_text_files_are_strictly_7bit_ascii_and_without_utf8_bom() {
    let root = repo_root();
    let mut files = Vec::new();
    walk_source_files(&root, &mut files);
    assert!(!files.is_empty());

    let mut violations = Vec::new();
    for file in files {
        let bytes = fs::read(&file).unwrap();
        if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            violations.push(format!("UTF-8 BOM found in {}", file.display()));
        }
        if let Some((idx, &b)) = bytes.iter().enumerate().find(|(_, b)| **b > 127) {
            violations.push(format!(
                "Non-ASCII byte 0x{b:02X} at offset {idx} in {}",
                file.display()
            ));
        }
    }
    assert!(
        violations.is_empty(),
        "ASCII/BOM violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn workspace_enforces_rust_1_101_edition_2024_and_deny_warnings() {
    let root = repo_root();
    let cargo_toml = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    assert!(cargo_toml.contains(r#"edition = "2024""#));
    assert!(cargo_toml.contains(r#"rust-version = "1.101.0""#));
    assert!(cargo_toml.contains(r#"warnings = "deny""#));
    assert!(cargo_toml.contains(r#"unsafe_op_in_unsafe_fn = "deny""#));
    assert!(cargo_toml.contains(r#"all = "deny""#));
}

#[test]
fn zero_legacy_csharp_or_itoolkit_residue_in_codebase() {
    let root = repo_root();
    let mut files = Vec::new();
    walk_source_files(&root, &mut files);

    for file in files {
        let rel = file.strip_prefix(&root).unwrap().to_string_lossy();
        if rel.ends_with("static_analysis.rs") {
            continue;
        }
        let text = fs::read_to_string(&file).unwrap();
        assert!(
            !text.to_ascii_lowercase().contains("itoolkit"),
            "Legacy iToolKit branding residue found in {rel}"
        );
    }

    assert!(!root.join("IToolkit.sln").exists());
}
