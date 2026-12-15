//! Embed the curated MDI SVGs from `assets/icons/mdi/` at build time,
//! mirroring the Qt build: only tracked assets ship, nothing is fetched.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let icons_dir = manifest.join("../../assets/icons/mdi");
    println!("cargo:rerun-if-changed={}", icons_dir.display());

    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(read) = fs::read_dir(&icons_dir) {
        for entry in read.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "svg")
                && let Some(name) = path.file_stem().and_then(|s| s.to_str())
            {
                entries.push((name.to_string(), path));
            }
        }
    }
    entries.sort();

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("out dir"));
    // Fresh clones have no fetched icons yet (the directories are
    // git-ignored): emit a match-free stub so the crate still
    // compiles warning-free, instead of a one-arm match whose only
    // arm diverges (`return None`), which clippy rejects.
    let mut code = if entries.is_empty() {
        String::from(
            "pub fn svg_for(name: &str) -> Option<&'static str> {\n    let _ = name;\n    None\n}\n\npub const ICON_NAMES: &[&str] = &[",
        )
    } else {
        let mut code = String::from(
            "pub fn svg_for(name: &str) -> Option<&'static str> {\n    match name {\n",
        );
        for (name, path) in &entries {
            code.push_str(&format!(
                "        {:?} => Some(include_str!({:?})),\n",
                name,
                path.display().to_string()
            ));
        }
        code.push_str("        _ => None,\n    }\n}");
        code.push_str("\n\npub const ICON_NAMES: &[&str] = &[");
        code
    };
    for (name, _) in &entries {
        code.push_str(&format!("{:?},", name));
    }
    code.push_str("];\n");

    let dest = out_dir.join("mdi_icons.rs");
    fs::write(&dest, code).expect("write generated icons");
    println!("cargo:rerun-if-changed={}", dest.display());
    let _ = Path::new(&dest);
}
