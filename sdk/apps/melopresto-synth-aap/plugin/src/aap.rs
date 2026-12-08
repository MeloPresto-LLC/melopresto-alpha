// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! `#[repr(C)]` mirrors of the AAP (Audio Plugins For Android) 0.12.2 C
//! interface a plug-in implements, written from the headers inside the
//! approved library file `androidaudioplugin-release.aar`
//! (`prefab/modules/androidaudioplugin/include/aap/`). Each item names the
//! header it mirrors. Only what this plug-in uses is mirrored. The layout is
//! asserted at compile time for the pointer width of the target.
#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_void};

/// `enum aap_port_direction` (`aap/plugin-meta-info.h`).
pub const AAP_PORT_DIRECTION_INPUT: c_int = 0;
pub const AAP_PORT_DIRECTION_OUTPUT: c_int = 1;

/// `enum aap_midi_mapping_policy` (`aap/ext/midi.h`): the plug-in consumes
/// Assignable Controllers, Control Changes, or AAP's Universal SysEx8 by
/// itself, so AAP's MIDI device service does not turn them into parameter
/// changes (or, for SysEx8, does not use them for parameter changes).
pub const AAP_PARAMETERS_MAPPING_POLICY_ACC: c_int = 1;
pub const AAP_PARAMETERS_MAPPING_POLICY_CC: c_int = 2;
pub const AAP_PARAMETERS_MAPPING_POLICY_SYSEX8: c_int = 4;

/// Extension URIs (`aap/ext/*.h`).
pub const AAP_MIDI_EXTENSION_URI: &[u8] = b"urn://androidaudioplugin.org/extensions/midi2/v3";
pub const AAP_PRESETS_EXTENSION_URI: &[u8] = b"urn://androidaudioplugin.org/extensions/presets/v4";
pub const AAP_STATE_EXTENSION_URI: &[u8] = b"urn://androidaudioplugin.org/extensions/state/v4";
pub const AAP_PLUGIN_INFO_EXTENSION_URI: &[u8] =
    b"urn://androidaudioplugin.org/extensions/plugin-info/v3\0";

/// `AAP_PRESETS_EXTENSION_MAX_NAME_LENGTH` (`aap/ext/presets.h`).
pub const AAP_PRESETS_EXTENSION_MAX_NAME_LENGTH: usize = 256;

/// `AAPMidiBufferHeader` (`aap/ext/midi.h`): the event buffer starts with
/// this header; Universal MIDI Packet words follow it.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct AAPMidiBufferHeader {
    pub time_options: i32,
    pub length: u32,
    pub reserved: [u32; 6],
}

/// `aap_buffer_t` (`aap/android-audio-plugin.h`).
#[repr(C)]
pub struct aap_buffer_t {
    pub impl_: *mut c_void,
    pub num_frames: Option<extern "C" fn(*mut aap_buffer_t) -> i32>,
    pub num_ports: Option<extern "C" fn(*mut aap_buffer_t) -> i32>,
    pub get_buffer: Option<extern "C" fn(*mut aap_buffer_t, i32) -> *mut c_void>,
    pub get_buffer_size: Option<extern "C" fn(*mut aap_buffer_t, i32) -> i32>,
    pub get_bus_count: Option<extern "C" fn(*mut aap_buffer_t, c_int, c_int) -> i32>,
    pub get_audio_channel_count: Option<extern "C" fn(*mut aap_buffer_t, c_int, i32) -> i32>,
    pub get_audio_channels: Option<extern "C" fn(*mut aap_buffer_t, c_int, i32) -> *mut *mut f32>,
    pub get_event_buffer: Option<extern "C" fn(*mut aap_buffer_t, c_int, i32) -> *mut c_void>,
    pub get_event_buffer_capacity: Option<extern "C" fn(*mut aap_buffer_t, c_int, i32) -> i32>,
}

/// `AndroidAudioPluginHost` (`aap/android-audio-plugin.h`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AndroidAudioPluginHost {
    pub context: *mut c_void,
    pub get_extension:
        Option<extern "C" fn(*mut AndroidAudioPluginHost, *const c_char) -> *mut c_void>,
    pub request_process: Option<extern "C" fn(*mut AndroidAudioPluginHost)>,
}

/// `aap_plugin_info_t` (`aap/plugin-meta-info.h`): a context pointer and
/// twelve function pointers. The plug-in only passes it through from the
/// host, so the members stay opaque.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct aap_plugin_info_t {
    pub members: [*mut c_void; 13],
}

/// `aap_host_plugin_info_extension_t` (`aap/ext/plugin-info.h`).
#[repr(C)]
pub struct aap_host_plugin_info_extension_t {
    pub get: Option<
        extern "C" fn(
            *mut aap_host_plugin_info_extension_t,
            *mut AndroidAudioPluginHost,
            *const c_char,
        ) -> aap_plugin_info_t,
    >,
}

/// `AndroidAudioPlugin` (`aap/android-audio-plugin.h`).
#[repr(C)]
pub struct AndroidAudioPlugin {
    pub plugin_specific: *mut c_void,
    pub prepare: extern "C" fn(*mut AndroidAudioPlugin, c_int, *mut aap_buffer_t),
    pub activate: extern "C" fn(*mut AndroidAudioPlugin),
    pub process: extern "C" fn(*mut AndroidAudioPlugin, *mut aap_buffer_t, i32, i64),
    pub deactivate: extern "C" fn(*mut AndroidAudioPlugin),
    pub get_extension: extern "C" fn(*mut AndroidAudioPlugin, *const c_char) -> *mut c_void,
    pub get_plugin_info: extern "C" fn(*mut AndroidAudioPlugin) -> aap_plugin_info_t,
}

/// `AndroidAudioPluginFactory` (`aap/android-audio-plugin.h`).
#[repr(C)]
pub struct AndroidAudioPluginFactory {
    pub instantiate: extern "C" fn(
        *mut AndroidAudioPluginFactory,
        *const c_char,
        *mut AndroidAudioPluginHost,
    ) -> *mut AndroidAudioPlugin,
    pub release: extern "C" fn(*mut AndroidAudioPluginFactory, *mut AndroidAudioPlugin),
    pub factory_context: *mut c_void,
}

/// `aap_midi_extension_t` (`aap/ext/midi.h`).
#[repr(C)]
pub struct aap_midi_extension_t {
    pub aapxs_context: *mut c_void,
    pub get_mapping_policy:
        extern "C" fn(*mut aap_midi_extension_t, *mut AndroidAudioPlugin) -> c_int,
}

/// `aap_preset_t` (`aap/ext/presets.h`).
#[repr(C)]
pub struct aap_preset_t {
    pub id: i32,
    pub name: [c_char; AAP_PRESETS_EXTENSION_MAX_NAME_LENGTH],
}

/// `aapxs_completion_callback` (`aap/android-audio-plugin.h`).
pub type aapxs_completion_callback = Option<extern "C" fn(*mut c_void, *mut c_void)>;

/// `aap_presets_extension_t` (`aap/ext/presets.h`).
#[repr(C)]
pub struct aap_presets_extension_t {
    pub aapxs_context: *mut c_void,
    pub get_preset_count:
        extern "C" fn(*mut aap_presets_extension_t, *mut AndroidAudioPlugin) -> i32,
    pub get_preset: extern "C" fn(
        *mut aap_presets_extension_t,
        *mut AndroidAudioPlugin,
        i32,
        *mut aap_preset_t,
        aapxs_completion_callback,
        *mut c_void,
    ),
    pub set_preset_index: extern "C" fn(*mut aap_presets_extension_t, *mut AndroidAudioPlugin, i32),
}

/// `aap_state_t` (`aap/ext/state.h`).
#[repr(C)]
pub struct aap_state_t {
    pub data: *mut c_void,
    pub data_size: usize,
}

/// `aap_state_extension_t` (`aap/ext/state.h`).
#[repr(C)]
pub struct aap_state_extension_t {
    pub aapxs_context: *mut c_void,
    pub get_state_size: extern "C" fn(*mut aap_state_extension_t, *mut AndroidAudioPlugin) -> usize,
    pub get_state:
        extern "C" fn(*mut aap_state_extension_t, *mut AndroidAudioPlugin, *mut aap_state_t),
    pub set_state:
        extern "C" fn(*mut aap_state_extension_t, *mut AndroidAudioPlugin, *mut aap_state_t),
}

const P: usize = std::mem::size_of::<usize>();
const _: () = assert!(std::mem::size_of::<AAPMidiBufferHeader>() == 32);
const _: () = assert!(std::mem::size_of::<aap_buffer_t>() == 10 * P);
const _: () = assert!(std::mem::size_of::<AndroidAudioPluginHost>() == 3 * P);
const _: () = assert!(std::mem::size_of::<aap_plugin_info_t>() == 13 * P);
const _: () = assert!(std::mem::size_of::<AndroidAudioPlugin>() == 7 * P);
const _: () = assert!(std::mem::offset_of!(AndroidAudioPlugin, get_plugin_info) == 6 * P);
const _: () = assert!(std::mem::size_of::<AndroidAudioPluginFactory>() == 3 * P);
const _: () = assert!(std::mem::size_of::<aap_midi_extension_t>() == 2 * P);
const _: () = assert!(std::mem::size_of::<aap_preset_t>() == 260);
const _: () = assert!(std::mem::size_of::<aap_presets_extension_t>() == 4 * P);
const _: () = assert!(std::mem::size_of::<aap_state_t>() == 2 * P);
const _: () = assert!(std::mem::size_of::<aap_state_extension_t>() == 4 * P);
