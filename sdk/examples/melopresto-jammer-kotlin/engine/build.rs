// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        println!("cargo:rerun-if-env-changed=ANDROID_NDK_HOME");
        if let Some(lib) = android_cxx_shared_lib() {
            println!("cargo:rustc-link-arg={}", lib.display());
        }
    }
}

fn android_cxx_shared_lib() -> Option<std::path::PathBuf> {
    let ndk_home = std::path::PathBuf::from(std::env::var("ANDROID_NDK_HOME").ok()?);
    let target = std::env::var("TARGET").ok()?;
    let ndk_arch = match target.as_str() {
        "aarch64-linux-android" => "aarch64-linux-android",
        "armv7-linux-androideabi" => "arm-linux-androideabi",
        "i686-linux-android" => "i686-linux-android",
        "x86_64-linux-android" => "x86_64-linux-android",
        _ => return None,
    };
    let prebuilt = ndk_home.join("toolchains/llvm/prebuilt");
    let host_dir = std::fs::read_dir(prebuilt)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.is_dir())?;
    Some(
        host_dir
            .join("sysroot/usr/lib")
            .join(ndk_arch)
            .join("libc++_shared.so"),
    )
}
