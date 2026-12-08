// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Words kept for a later block, whole packets only: the one mechanism by
//! which the plug-in keeps input it cannot read yet. A block that meets the
//! instance held by a control call keeps its words for the next block
//! (`plugin::Instance::render`), and MeloPresto Support keeps the native
//! words that arrive while a stated state is being prepared until its port
//! is installed (`native::NativeLink`).

use crate::wire::packet_words;

/// Whole UMP (Universal MIDI Packet) packets, in order, up to a bound fixed
/// when made. Allocation-free after `new`.
pub struct KeptWords {
    words: Vec<u32>,
}

impl KeptWords {
    pub fn new(capacity: usize) -> Self {
        Self {
            words: Vec::with_capacity(capacity),
        }
    }

    /// Keep the whole packets of `words` behind those kept, in order, with
    /// or without their JR Timestamp packets. A packet cut short at the end
    /// of `words` is not kept; once a packet does not fit, neither it nor
    /// any later packet of `words` is kept, so what is kept is always a
    /// prefix of what was sent. Returns the words not kept.
    pub fn keep(&mut self, words: &[u32], timestamps: bool) -> usize {
        let mut at = 0;
        while at < words.len() {
            let size = packet_words(words[at]);
            if at + size > words.len() {
                return words.len() - at;
            }
            let packet = &words[at..at + size];
            if !timestamps && packet[0] >> 28 == 0 {
                at += size;
                continue;
            }
            if self.words.len() + size > self.words.capacity() {
                return words.len() - at;
            }
            self.words.extend_from_slice(packet);
            at += size;
        }
        0
    }

    pub fn as_slice(&self) -> &[u32] {
        &self.words
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    pub fn clear(&mut self) {
        self.words.clear();
    }
}
