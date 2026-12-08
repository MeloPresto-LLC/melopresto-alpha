// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn collect(root: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(root).expect("read Kernel sources") {
        let path = entry.expect("source entry").path();
        if path.is_dir() {
            collect(&path, files);
        } else if matches!(
            path.extension().and_then(|s| s.to_str()),
            Some("rs" | "toml")
        ) {
            files.push(path);
        }
    }
}

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let mut files = vec![root.join("Cargo.toml"), root.join("Cargo.lock")];
    for entry in fs::read_dir(root.join("crates")).unwrap() {
        let package = entry.unwrap().path();
        if !package.is_dir() {
            continue;
        }
        println!("cargo:rerun-if-changed={}", package.display());
        for name in ["Cargo.toml", "build.rs", "src", "examples"] {
            let path = package.join(name);
            if path.exists() {
                println!("cargo:rerun-if-changed={}", path.display());
            }
            if path.is_dir() {
                collect(&path, &mut files);
            } else if path.is_file() {
                files.push(path);
            }
        }
    }
    files.sort_by_key(|path| {
        path.strip_prefix(&root)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string()
    });
    let mut digest = Sha256::new();
    for path in files {
        println!("cargo:rerun-if-changed={}", path.display());
        digest.update(
            path.strip_prefix(&root)
                .unwrap()
                .to_str()
                .unwrap()
                .as_bytes(),
        );
        digest.update([0]);
        digest.update(fs::read(&path).unwrap());
        digest.update([0]);
    }
    println!(
        "cargo:rustc-env=MELO_KERNEL_SOURCE_SHA256={:x}",
        digest.finalize()
    );
}
