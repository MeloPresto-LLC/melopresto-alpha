//! `dt-layouts` — concrete note-layout instances for rank-2 button-fields.
//!
//! A note-layout maps integer keyboard positions `(row, column)` to lattice
//! points `(nPer, nGen)` and back. This crate holds the concrete layout
//! matrices; the generic geometry that projects through them lives in
//! `dt-geometry`. No tuning, pitch-naming, or pedagogy vocabulary.

use dt_geometry::{NoteLayout, NoteLayoutPosition};
use dt_lattice::LatticePoint;

/// The note-layouts this crate ships. The single shipped instance is the
/// staggered isomorphic layout (each column step along a row adds the lattice
/// vector `(-1, +2)`; the period sits two rows up).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoteLayoutKind {
    /// The staggered isomorphic layout.
    Wicki,
}

impl NoteLayoutKind {
    /// The generic [`NoteLayout`] value (the pair of lattice <-> position maps)
    /// that `dt-geometry` projects through.
    pub fn layout(self) -> NoteLayout {
        match self {
            Self::Wicki => NoteLayout::new(wicki_lattice_point, wicki_position),
        }
    }

    pub fn lattice_point_for_position(self, position: NoteLayoutPosition) -> LatticePoint {
        self.layout().lattice_point_for_position(position)
    }

    pub fn position_for_lattice_point(self, point: LatticePoint) -> NoteLayoutPosition {
        self.layout().position_for_lattice_point(point)
    }
}

fn wicki_lattice_point(position: NoteLayoutPosition) -> LatticePoint {
    let row_parity = position.row.rem_euclid(2);
    LatticePoint::new(
        4 + position.row.div_euclid(2) - position.column,
        -10 + 2 * position.column + row_parity,
    )
}

fn wicki_position(point: LatticePoint) -> NoteLayoutPosition {
    let row_parity = (point.nGen + 10).rem_euclid(2);
    let column = (point.nGen + 10 - row_parity).div_euclid(2);
    let half_row = point.nPer - 4 + column;
    NoteLayoutPosition::new(2 * half_row + row_parity, column)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wicki_layout_round_trips() {
        let layout = NoteLayoutKind::Wicki;
        for point in [
            LatticePoint::new(0, 0),
            LatticePoint::new(3, -5),
            LatticePoint::new(-2, 4),
            LatticePoint::new(7, 11),
        ] {
            let position = layout.position_for_lattice_point(point);
            assert_eq!(layout.lattice_point_for_position(position), point);
        }
    }
}
