// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Reusable Rust device output. Synthesis remains in hosted VST3 instruments.
//! Platform implementations own the device sample clock; UI never pumps audio.
mod ring;
mod error;
mod render;
mod sound;
mod backing;
mod transport;
#[cfg(target_os = "macos")]
mod macos;
