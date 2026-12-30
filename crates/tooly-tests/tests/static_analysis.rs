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
                "rs" | "toml" | "md" | "manifest" | "ps1" | "sh" | "yml" | "yaml"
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
    assert!(
        !root.join("installer").join("tooly.iss").exists(),
        "Legacy Inno Setup installer must stay removed in favor of built-in auto-update"
    );
}

#[test]
fn no_synchronous_rfd_file_dialogs_outside_off_thread_shell_helper() {
    let app_src = repo_root().join("crates").join("tooly-app").join("src");
    let mut files = Vec::new();
    walk_source_files(&app_src, &mut files);

    for file in files {
        let rel = file.strip_prefix(&app_src).unwrap().to_string_lossy();
        if rel.ends_with("shell.rs") {
            continue;
        }
        let text = fs::read_to_string(&file).unwrap();
        assert!(
            !text.contains("rfd::FileDialog"),
            "Direct synchronous rfd::FileDialog found in {rel}; route through ToolyWorkbench::pick_path_async to prevent GPUI RefCell re-entrancy panics"
        );
    }
}

#[test]
fn titlebar_controls_stop_mouse_down_propagation_and_log_streams_do_not_resubscribe() {
    let app_src = repo_root().join("crates").join("tooly-app").join("src");
    let shell = fs::read_to_string(app_src.join("ui").join("shell.rs")).unwrap();
    assert!(
        shell.contains("on_any_mouse_down") && shell.contains("cx.stop_propagation()"),
        "Interactive controls inside TitleBar must stop MouseDown propagation so Windows HTCAPTION does not swallow clicks"
    );

    let mut files = Vec::new();
    walk_source_files(&app_src, &mut files);
    for file in files {
        let rel = file.strip_prefix(&app_src).unwrap().to_string_lossy();
        let text = fs::read_to_string(&file).unwrap();
        assert!(
            !text.contains(".resubscribe()"),
            "Found broadcast `.resubscribe()` in {rel}; resubscribing inside a loop silently drops activity log entries"
        );
    }
}

#[test]
fn no_dead_code_allow_suppressions_in_production_crates() {
    let crates_root = repo_root().join("crates");
    for crate_name in ["tooly-core", "tooly-win", "tooly-app"] {
        let mut files = Vec::new();
        walk_source_files(&crates_root.join(crate_name).join("src"), &mut files);
        for file in files {
            let text = fs::read_to_string(&file).unwrap();
            assert!(
                !text.contains("allow(dead_code)"),
                "Dead-code suppression found in {}; remove unused code instead of silencing warnings",
                file.display()
            );
        }
    }
}
