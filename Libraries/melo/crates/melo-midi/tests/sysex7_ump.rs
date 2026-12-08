// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
use melo_midi::{sysex7_ump_encode, SysEx7Assembler};
#[test]
fn complete_and_fragmented_ci_messages_round_trip() {
    for length in [0, 1, 6, 7, 12, 13, 39, 512, 1024] {
        let mut message = vec![0xf0];
        message.extend((0..length).map(|i| (i % 128) as u8));
        message.push(0xf7);
        let packets = sysex7_ump_encode(&message, 0).unwrap();
        let mut receiver = SysEx7Assembler::<2048>::default();
        let mut complete = None;
        for packet in packets {
            if let Some(bytes) = receiver.ingest(packet).unwrap() {
                assert!(complete.is_none());
                complete = Some(bytes);
            }
        }
        assert_eq!(complete.unwrap(), message);
    }
}
#[test]
fn fragment_loss_and_group_interleaving_cannot_publish_partial_ci() {
    let packets = sysex7_ump_encode(&[0xf0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0xf7], 0).unwrap();
    let mut receiver = SysEx7Assembler::<32>::default();
    assert!(receiver.ingest(packets[1]).is_err());
    assert!(receiver.ingest(packets[0]).unwrap().is_none());
    assert!(receiver.ingest(packets[0]).is_err());
    assert!(receiver.ingest(packets[1]).is_err());
    assert!(sysex7_ump_encode(&[0xf0, 128, 0xf7], 0).is_err());
}
