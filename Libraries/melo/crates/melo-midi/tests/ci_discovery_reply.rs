// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
use melo_midi::CiDiscovery;
#[test]
fn discovery_reply_accepts_required_version_two_function_block_field() {
    // M2-101-UM v1.2 Table 8: a reply has a Function Block byte after
    // Output Path Id; 0x7f explicitly means no declared Function Block.
    let bytes = [
        0xf0, 0x7e, 0x7f, 0x0d, 0x71, 2, 1, 0, 0, 0, 2, 0, 0, 0, 0x7d, 0, 0, 0x4a, 0, 1, 0, 1, 0,
        0, 0, 0x0c, 0, 32, 0, 0, 0, 0x7f, 0xf7,
    ];
    let decoded = CiDiscovery::decode(&bytes).expect("standard 33-byte discovery reply");
    assert_eq!(decoded.encode().unwrap().bytes(), bytes);
    assert!(CiDiscovery::decode(&bytes[..32]).is_err());
}
