// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Android only: the JNI (Java Native Interface) hand-over of the MeloPresto
//! Sound library text from `org.melopresto.jammer.synth.LibraryTextProvider`
//! (MeloPresto Jammer's module `synth-plugin`),
//! and the Android log.

use jni::objects::{JByteArray, JClass};
use jni::JNIEnv;
use std::ffi::{c_char, c_int, CString};

#[link(name = "log")]
extern "C" {
    fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

const ANDROID_LOG_INFO: c_int = 4;

pub fn log(line: &str) {
    let Ok(text) = CString::new(line.replace('\0', " ")) else {
        return;
    };
    // SAFETY: two NUL-terminated strings.
    unsafe {
        __android_log_write(
            ANDROID_LOG_INFO,
            b"MeloPrestoSynth\0".as_ptr() as *const c_char,
            text.as_ptr(),
        )
    };
}

/// `LibraryTextProvider.nativeSetLibraryText(byte[] utf8)`: true when the
/// text was taken (the first hand-over in the process).
#[no_mangle]
pub extern "system" fn Java_org_melopresto_jammer_synth_LibraryTextProvider_nativeSetLibraryText(
    env: JNIEnv,
    _class: JClass,
    utf8: JByteArray,
) -> jni::sys::jboolean {
    let Ok(bytes) = env.convert_byte_array(utf8) else {
        return 0;
    };
    let Ok(text) = String::from_utf8(bytes) else {
        log("the MeloPresto Sound library text is not UTF-8");
        return 0;
    };
    let length = text.len();
    let taken = crate::plugin::set_library_text(text);
    log(&format!(
        "library text handed over: {length} bytes, taken: {taken}"
    ));
    u8::from(taken)
}

/// `MeloPrestoSynthService.nativeReleaseAll()`: the service's last client is gone; every instance is
/// released ([`crate::plugin::release_all`]). Returns how many were.
#[no_mangle]
pub extern "system" fn Java_org_melopresto_jammer_synth_MeloPrestoSynthService_nativeReleaseAll(
    _env: JNIEnv,
    _class: JClass,
) -> jni::sys::jint {
    std::panic::catch_unwind(crate::plugin::release_all).map(|n| n as jni::sys::jint).unwrap_or(-1)
}
