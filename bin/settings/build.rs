// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use std::{fs, path::Path, path::PathBuf};

use cxx_qt_build::{CxxQtBuilder, QmlFile, QmlModule};

/// Every QML file below `dir`, in a stable order
fn qml_files(dir: &Path, files: &mut Vec<PathBuf>) {
    println!("cargo::rerun-if-changed={}", dir.display());
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .expect("the qml directory can be read")
        .map(|entry| entry.expect("the entry can be read").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            qml_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "qml") {
            println!("cargo::rerun-if-changed={}", path.display());
            files.push(path);
        }
    }
}

fn main() {
    println!("cargo::rerun-if-env-changed=FLUO_INSTALL_QMLDIR");

    let mut files = Vec::new();
    qml_files(Path::new("qml"), &mut files);
    let files = files.into_iter().map(|path| {
        // qmlformat keeps the pragma, which only the qmldir can act on
        let singleton = fs::read_to_string(&path)
            .expect("the QML file can be read")
            .lines()
            .any(|line| line.trim() == "pragma Singleton");
        QmlFile::from(path).singleton(singleton)
    });

    // SAFETY: the closure only adds a compiler flag
    unsafe {
        CxxQtBuilder::new_qml_module(
            QmlModule::new("io.liri.Fluo.Settings")
                .version(1, 0)
                .qml_files(files),
        )
        .qt_module("Qml")
        .file("src/application.rs")
        .crate_include_root(Some("cpp".to_owned()))
        // GCC 16 flags a pattern in Qt's own headers, which we can't fix
        .cc_builder(|cc| {
            cc.flag_if_supported("-Wno-sfinae-incomplete");
        })
        .build();
    }
}
