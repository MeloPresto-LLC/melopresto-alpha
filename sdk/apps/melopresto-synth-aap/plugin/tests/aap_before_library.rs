// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Its own test binary, so that nothing has handed over the MeloPresto Sound
//! library text yet: the factory then refuses to make an instance.

use melopresto_synth_aap::aap::AndroidAudioPluginHost;
use melopresto_synth_aap::plugin::GetAndroidAudioPluginFactory;
use std::ffi::c_char;

#[test]
fn instantiate_before_the_library_text_is_handed_over_makes_no_instance() {
    let factory = unsafe { &mut *GetAndroidAudioPluginFactory() };
    let mut host = AndroidAudioPluginHost {
        context: std::ptr::null_mut(),
        get_extension: None,
        request_process: None,
    };
    let plugin = (factory.instantiate)(
        factory,
        b"urn:org.melopresto/synth\0".as_ptr() as *const c_char,
        &mut host,
    );
    assert!(plugin.is_null());
}
