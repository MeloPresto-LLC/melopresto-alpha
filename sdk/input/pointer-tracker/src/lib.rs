// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Pointer tracking over a MeloPresto button-field: turns the button a moving
//! pointer is over into press, hold, slide and release events, and names the
//! action a hit stands for.
//!
//! This is SDK code, not Kernel code (`KERN-002`, `KERN-006`): how an app
//! follows a mouse or a finger is input handling. Which button a point is in
//! is musical geometry, and stays in the Kernel (`melo_api::hex_field_hit_test`).

use std::collections::HashMap;

use melo_api::{ButtonFieldSpecDto, ButtonShapeKindDto, HexHitDto, LatticePointDto};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum HexFieldActionDto {
    Note { lattice_point: LatticePointDto },
    Deferred { reason: String },
    Unsupported { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HexFieldEventKind {
    Pressed,
    Held,
    Released,
    Moved,
    Entered,
    Exited,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HexFieldEvent {
    pub kind: HexFieldEventKind,
    pub pointer_id: String,
    pub point: Option<LatticePointDto>,
    pub previous_point: Option<LatticePointDto>,
    pub pressure: Option<f64>,
}

#[derive(Debug, Default, Clone)]
pub struct PointerTracker {
    active: HashMap<String, LatticePointDto>,
}

impl PointerTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    pub fn active_point(&self, pointer_id: &str) -> Option<LatticePointDto> {
        self.active.get(pointer_id).copied()
    }

    pub fn press(
        &mut self,
        pointer_id: &str,
        hit: Option<HexHitDto>,
        pressure: Option<f64>,
    ) -> Vec<HexFieldEvent> {
        let Some(hit) = hit else {
            return Vec::new();
        };
        let point = hit.lattice_point;
        let previous = self.active.insert(pointer_id.to_string(), point);
        let kind = if previous == Some(point) {
            HexFieldEventKind::Held
        } else {
            HexFieldEventKind::Pressed
        };
        vec![HexFieldEvent {
            kind,
            pointer_id: pointer_id.to_string(),
            point: Some(point),
            previous_point: previous,
            pressure,
        }]
    }

    pub fn move_to(
        &mut self,
        pointer_id: &str,
        hit: Option<HexHitDto>,
        pressure: Option<f64>,
    ) -> Vec<HexFieldEvent> {
        let previous = self.active_point(pointer_id);
        match (previous, hit.map(|h| h.lattice_point)) {
            (None, None) => Vec::new(),
            (None, Some(point)) => {
                self.active.insert(pointer_id.to_string(), point);
                vec![self.event(
                    HexFieldEventKind::Entered,
                    pointer_id,
                    Some(point),
                    None,
                    pressure,
                )]
            }
            (Some(previous_point), None) => {
                self.active.remove(pointer_id);
                vec![self.event(
                    HexFieldEventKind::Exited,
                    pointer_id,
                    None,
                    Some(previous_point),
                    pressure,
                )]
            }
            (Some(previous_point), Some(point)) if previous_point == point => vec![self.event(
                HexFieldEventKind::Held,
                pointer_id,
                Some(point),
                Some(previous_point),
                pressure,
            )],
            (Some(previous_point), Some(point)) => {
                self.active.insert(pointer_id.to_string(), point);
                vec![
                    self.event(
                        HexFieldEventKind::Exited,
                        pointer_id,
                        None,
                        Some(previous_point),
                        pressure,
                    ),
                    self.event(
                        HexFieldEventKind::Entered,
                        pointer_id,
                        Some(point),
                        Some(previous_point),
                        pressure,
                    ),
                    self.event(
                        HexFieldEventKind::Moved,
                        pointer_id,
                        Some(point),
                        Some(previous_point),
                        pressure,
                    ),
                ]
            }
        }
    }

    pub fn release(&mut self, pointer_id: &str) -> Vec<HexFieldEvent> {
        let Some(previous_point) = self.active.remove(pointer_id) else {
            return Vec::new();
        };
        vec![self.event(
            HexFieldEventKind::Released,
            pointer_id,
            None,
            Some(previous_point),
            None,
        )]
    }

    fn event(
        &self,
        kind: HexFieldEventKind,
        pointer_id: &str,
        point: Option<LatticePointDto>,
        previous_point: Option<LatticePointDto>,
        pressure: Option<f64>,
    ) -> HexFieldEvent {
        HexFieldEvent {
            kind,
            pointer_id: pointer_id.to_string(),
            point,
            previous_point,
            pressure,
        }
    }
}

pub fn action_for_hit(field: ButtonFieldSpecDto, hit: HexHitDto) -> HexFieldActionDto {
    match field.button_shape.kind {
        ButtonShapeKindDto::Hexagon => HexFieldActionDto::Note {
            lattice_point: hit.lattice_point,
        },
        ButtonShapeKindDto::Whobawi => HexFieldActionDto::Deferred {
            reason: "WHOBAWI policy deferred until an authoritative local spec defines it"
                .to_string(),
        },
        ButtonShapeKindDto::Circle => HexFieldActionDto::Unsupported {
            reason: "circle field action mapping is not part of this hex-field slice".to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use melo_api::{
        hex_field_cells, hex_field_hit_test, ButtonFieldProjectionDto, ButtonShapeDto,
        HexFieldRangeDto, HexFieldSpecDto, Vec2Dto,
    };

    /// A small hexagonal field for these tests.
    fn default_hex_field_spec() -> HexFieldSpecDto {
        HexFieldSpecDto {
            field: ButtonFieldSpecDto {
                center_spacing: Vec2Dto {
                    x: 100.0,
                    y: 86.60254037844386,
                },
                row_offset: 50.0,
                button_shape: ButtonShapeDto {
                    kind: ButtonShapeKindDto::Hexagon,
                    size: Vec2Dto {
                        x: 100.0,
                        y: 86.60254037844386,
                    },
                },
            },
            projection: ButtonFieldProjectionDto::Layout,
            range: HexFieldRangeDto {
                min_row: 1,
                max_row: 4,
                min_column: 0,
                max_column: 10,
            },
        }
    }

    #[test]
    fn pointer_tracker_reports_multi_pointer_transitions() {
        let spec = default_hex_field_spec();
        let home_cell = hex_field_cells(spec)
            .expect("cells")
            .into_iter()
            .find(|cell| cell.lattice_point == LatticePointDto { nPer: 0, nGen: 0 })
            .expect("home");
        let next_cell = hex_field_cells(spec)
            .expect("cells")
            .into_iter()
            .find(|cell| cell.lattice_point == LatticePointDto { nPer: 0, nGen: 1 })
            .expect("next");
        let home_hit = hex_field_hit_test(spec, home_cell.center.x, home_cell.center.y)
            .expect("hit")
            .expect("home hit");
        let next_hit = hex_field_hit_test(spec, next_cell.center.x, next_cell.center.y)
            .expect("hit")
            .expect("next hit");

        let mut tracker = PointerTracker::new();
        assert_eq!(
            tracker.press("mouse:1", Some(home_hit), Some(0.5))[0].kind,
            HexFieldEventKind::Pressed
        );
        assert_eq!(
            tracker.press("touch:2", Some(home_hit), None)[0].kind,
            HexFieldEventKind::Pressed
        );
        assert_eq!(tracker.active_count(), 2);
        assert_eq!(
            tracker.move_to("mouse:1", Some(home_hit), None)[0].kind,
            HexFieldEventKind::Held
        );
        let moved = tracker.move_to("mouse:1", Some(next_hit), None);
        assert_eq!(
            moved.iter().map(|event| &event.kind).collect::<Vec<_>>(),
            vec![
                &HexFieldEventKind::Exited,
                &HexFieldEventKind::Entered,
                &HexFieldEventKind::Moved
            ]
        );
        assert_eq!(
            tracker.release("mouse:1")[0].kind,
            HexFieldEventKind::Released
        );
        assert_eq!(tracker.active_count(), 1);
    }

    #[test]
    fn whobawi_action_policy_is_explicitly_deferred() {
        let mut spec = default_hex_field_spec();
        let hit = hex_field_hit_test(spec, 600.0, -173.20508075688772)
            .expect("hit test")
            .expect("home hit");
        assert!(matches!(
            action_for_hit(spec.field, hit),
            HexFieldActionDto::Note { .. }
        ));

        spec.field.button_shape.kind = ButtonShapeKindDto::Whobawi;
        assert!(hex_field_cells(spec).is_err());
        assert!(matches!(
            action_for_hit(spec.field, hit),
            HexFieldActionDto::Deferred { .. }
        ));
    }
}
