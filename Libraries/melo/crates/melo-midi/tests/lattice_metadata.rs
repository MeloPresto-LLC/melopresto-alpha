// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
use melo_midi::{sysex7_ump_encode, LatticeMetadata, SysEx7Assembler};

#[test]
fn coordinates_are_atomic_exact_signed_and_addressed_without_controller_ids() {
    let value = LatticeMetadata {
        group: 2,
        channel: 3,
        key: 63,
        voice: 7,
        sequence: 11,
        n_per: -4,
        n_gen: 7,
    };
    let bytes = value.encode().unwrap();
    assert_eq!(
        &bytes[..14],
        &[0xf0, 0x7d, b'M', b'e', b'l', b'o', b'P', b'r', b'e', b's', b't', b'o', b'L', 1]
    );
    assert_eq!(&bytes[37..42], &[124, 127, 127, 127, 15]);
    assert_eq!(LatticeMetadata::decode(&bytes).unwrap(), value);
    let mut assembler = SysEx7Assembler::<64>::default();
    let packets = sysex7_ump_encode(&bytes, value.group).unwrap();
    let mut decoded = None;
    for p in packets {
        assert_eq!(p.words()[0] >> 28, 3);
        if let Some(b) = assembler.ingest(p).unwrap() {
            decoded = Some(LatticeMetadata::decode(&b).unwrap());
        }
    }
    assert_eq!(decoded, Some(value));
    for (n_per, n_gen) in [(i32::MIN, i32::MAX), (0, 0), (63, -17)] {
        let v = LatticeMetadata {
            n_per,
            n_gen,
            voice: u64::MAX,
            sequence: u64::MAX,
            ..value
        };
        assert_eq!(LatticeMetadata::decode(&v.encode().unwrap()).unwrap(), v);
    }
    for i in 0..bytes.len() {
        let mut damaged = bytes.clone();
        damaged[i] ^= 1;
        assert!(
            LatticeMetadata::decode(&damaged).is_err(),
            "corruption at {i}"
        );
    }
    assert!(LatticeMetadata::decode(&bytes[..bytes.len() - 1]).is_err());
    assert!(LatticeMetadata { voice: 0, ..value }.encode().is_err());
    assert!(LatticeMetadata {
        channel: 16,
        ..value
    }
    .encode()
    .is_err());
}
