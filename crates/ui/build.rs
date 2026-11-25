use std::fs;
use std::path::{Path, PathBuf};

use cxx_qt_build::{CxxQtBuilder, QResource, QResources, QmlFile, QmlModule};
use qt_build_utils::QResourceFile;

const BRIDGES: [&str; 8] = [
    "src/app.rs",
    "src/archive_model.rs",
    "src/devices_model.rs",
    "src/image_viewer.rs",
    "src/places_model.rs",
    "src/qml_debug.rs",
    "src/tabs_model.rs",
    "src/theme_bridge.rs",
];

fn main() {
    println!("cargo::rerun-if-changed=qml");
    println!("cargo::rerun-if-changed=assets");

    let mut files = Vec::new();
    let mut singletons = Vec::new();
    collect_qml(Path::new("qml"), &mut files, &mut singletons);

    let module = QmlModule::new("Aperture")
        .qml_files(files)
        .qml_files(singletons);

    let has_icons = fs::read_dir("../../assets/icons/mdi")
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .any(|entry| entry.path().extension().is_some_and(|ext| ext == "svg"))
        })
        .unwrap_or(false);
    assert!(
        has_icons,
        "MDI icons are missing. Run `python3 scripts/fetch-assets.py` before building."
    );

    let assets = collect_assets();
    let resources = QResource::new().prefix("/").files(assets);

    CxxQtBuilder::new_qml_module(module)
        .files(BRIDGES)
        .qrc_resources(QResources::new().resource(resources))
        .build();
}

fn collect_qml(dir: &Path, files: &mut Vec<QmlFile>, singletons: &mut Vec<QmlFile>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_qml(&path, files, singletons);
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) != Some("qml") {
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy();
        println!("cargo::rerun-if-changed={}", path.display());
        if matches!(
            name.as_ref(),
            "Theme.qml" | "Icons.qml" | "Paths.qml" | "IconMetrics.qml"
        ) {
            singletons.push(QmlFile::from(path).singleton(true));
        } else {
            files.push(QmlFile::from(path));
        }
    }
}

fn collect_assets() -> Vec<QResourceFile> {
    let mut files = Vec::new();
    for root in ["../../assets/fonts", "../../assets/icons/mdi"] {
        collect(Path::new(root), &mut files);
    }
    files
        .into_iter()
        .map(|path| {
            let alias = path
                .strip_prefix("../../")
                .unwrap_or(&path)
                .to_string_lossy()
                .into_owned();
            QResourceFile::new(path).alias(alias)
        })
        .collect()
}

fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, files);
        } else {
            println!("cargo::rerun-if-changed={}", path.display());
            files.push(path);
        }
    }
}
