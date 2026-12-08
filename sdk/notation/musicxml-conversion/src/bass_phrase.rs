// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Reversible recording-to-score alignment for an author-reviewed import draft.
//! This is conversion workflow arithmetic (KERN-015), not a new Kernel rule.
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    pub seconds: f64,
    pub quarter: f64,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub id: String,
    pub start: f64,
    pub end: f64,
    pub pitch: u8,
    pub pitch_curve: Vec<[f64; 2]>,
    pub source_ids: Vec<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub anchors: Vec<Anchor>,
    pub meter: [u32; 2],
    pub downbeat: f64,
    pub phrase: [f64; 2],
    pub grid: Option<f64>,
    pub key: Option<String>,
    pub notes: Vec<Event>,
}
fn require(test: bool, message: &str) -> Result<(), String> {
    if test {
        Ok(())
    } else {
        Err(message.into())
    }
}
impl Draft {
    pub fn validate(&self) -> Result<(), String> {
        require(
            (2..=100000).contains(&self.anchors.len()),
            "At least two timing anchors are required",
        )?;
        require(
            self.anchors.iter().all(|a| {
                a.seconds.is_finite()
                    && a.seconds >= 0.
                    && a.seconds <= 1e9
                    && a.quarter.is_finite()
                    && a.quarter.abs() <= 1e9
            }),
            "Nonfinite or negative recording time",
        )?;
        require(
            self.anchors
                .windows(2)
                .all(|a| a[0].seconds < a[1].seconds && a[0].quarter < a[1].quarter),
            "Anchors must increase in both seconds and quarters",
        )?;
        require(
            self.meter[0] > 0
                && self.meter[0] <= 32
                && self.meter[1].is_power_of_two()
                && self.meter[1] <= 64,
            "Select a valid explicit meter",
        )?;
        require(
            self.downbeat.is_finite()
                && self.phrase.iter().all(|t| t.is_finite())
                && self.phrase[0] < self.phrase[1]
                && self.phrase[1] - self.phrase[0] <= 4096.
                && self.downbeat.abs() <= 1e9,
            "Invalid phrase or downbeat",
        )?;
        require(
            self.grid
                .map_or(true, |g| g.is_finite() && g > 0. && g <= 16.),
            "Invalid explicit notation grid",
        )?;
        self.seconds(self.phrase[0])?;
        self.seconds(self.phrase[1])?;
        require(self.notes.len() <= 100000, "Too many phrase events")?;
        let mut ids = HashSet::new();
        for n in &self.notes {
            require(
                !n.id.is_empty() && ids.insert(&n.id),
                "Note identities must be nonempty and unique",
            )?;
            require(
                n.pitch <= 127
                    && n.start.is_finite()
                    && n.end.is_finite()
                    && n.start >= 0.
                    && n.end > n.start,
                "Invalid recorded note",
            )?;
            require(
                n.pitch_curve
                    .iter()
                    .all(|p| p[0].is_finite() && p[1].is_finite() && p[0] >= 0.)
                    && n.pitch_curve.windows(2).all(|p| p[0][0] < p[1][0]),
                "Invalid pitch curve",
            )?;
        }
        Ok(())
    }
    fn interpolate(&self, t: f64, inverse: bool) -> Result<f64, String> {
        require(t.is_finite(), "Nonfinite time")?;
        let coordinate = |a: &Anchor| {
            if inverse {
                (a.quarter, a.seconds)
            } else {
                (a.seconds, a.quarter)
            }
        };
        for pair in self.anchors.windows(2) {
            let (x0, y0) = coordinate(&pair[0]);
            let (x1, y1) = coordinate(&pair[1]);
            if t >= x0 && t <= x1 {
                return Ok(y0 + (t - x0) * (y1 - y0) / (x1 - x0));
            }
        }
        Err("Time is outside the reviewed map; add an anchor rather than extrapolating".into())
    }
    pub fn quarter(&self, t: f64) -> Result<f64, String> {
        self.interpolate(t, false)
    }
    pub fn seconds(&self, q: f64) -> Result<f64, String> {
        self.interpolate(q, true)
    }
}
#[derive(Debug, Serialize)]
pub struct ProposedEvent {
    pub id: String,
    pub pitch: u8,
    pub start_quarter: f64,
    pub end_quarter: f64,
    pub performed_start_quarter: f64,
    pub performed_end_quarter: f64,
    pub onset_shift_seconds: f64,
    pub end_shift_seconds: f64,
    pub bar: i64,
    pub beat: f64,
    pub clipped_start: bool,
    pub clipped_end: bool,
    pub pitch_curve: Vec<[f64; 2]>,
    pub source_ids: Vec<String>,
}
#[derive(Debug, Serialize)]
pub struct Proposal {
    pub notes: Vec<ProposedEvent>,
    pub conflicts: Vec<String>,
    pub loop_seconds: [f64; 2],
    pub quarters_per_bar: f64,
    pub phrase: [f64; 2],
    pub tempo_segments: Vec<serde_json::Value>,
    pub measures: Vec<serde_json::Value>,
}
pub fn propose(d: &Draft) -> Result<Proposal, String> {
    d.validate()?;
    let begin = d.seconds(d.phrase[0])?;
    let end = d.seconds(d.phrase[1])?;
    let qpb = f64::from(d.meter[0]) * 4. / f64::from(d.meter[1]);
    let snap = |q: f64| {
        d.grid
            .map_or(q, |g| d.downbeat + ((q - d.downbeat) / g).round() * g)
    };
    let mut out = Proposal {
        notes: vec![],
        conflicts: vec![],
        loop_seconds: [begin, end],
        quarters_per_bar: qpb,
        phrase: d.phrase,
        tempo_segments: vec![],
        measures: vec![],
    };
    let mut left = d.phrase[0];
    while left < d.phrase[1] - 1e-9 {
        let number = ((left - d.downbeat) / qpb + 1e-9).floor() as i64 + 1;
        let boundary = d.downbeat + number as f64 * qpb;
        let right = boundary.min(d.phrase[1]);
        out.measures.push(serde_json::json!({"start":left,"end":right,"number":number,"partial":right-left<qpb-1e-9,"padding_left":qpb-(boundary-left)}));
        left = right;
    }
    for n in &d.notes {
        if n.end <= begin || n.start >= end {
            continue;
        }
        let a = d.quarter(n.start.max(begin))?;
        let b = d.quarter(n.end.min(end))?;
        let qa = snap(a).max(d.phrase[0]).min(d.phrase[1]);
        let qb = snap(b).min(d.phrase[1]).max(d.phrase[0]);
        if qb <= qa {
            out.conflicts
                .push(format!("{} collapses on the selected grid", n.id));
        }
        let position = (qa - d.downbeat) / qpb;
        let bar = position.floor();
        out.notes.push(ProposedEvent {
            id: n.id.clone(),
            pitch: n.pitch,
            start_quarter: qa,
            end_quarter: qb,
            performed_start_quarter: a,
            performed_end_quarter: b,
            onset_shift_seconds: d.seconds(qa)? - n.start.max(begin),
            end_shift_seconds: d.seconds(qb)? - n.end.min(end),
            bar: bar as i64 + 1,
            beat: (qa - d.downbeat - bar * qpb) * f64::from(d.meter[1]) / 4. + 1.,
            clipped_start: n.start < begin,
            clipped_end: n.end > end,
            pitch_curve: n.pitch_curve.clone(),
            source_ids: n.source_ids.clone(),
        });
    }
    out.notes.sort_by(|a, b| {
        a.start_quarter
            .total_cmp(&b.start_quarter)
            .then(a.id.cmp(&b.id))
    });
    for pair in out.notes.windows(2) {
        if pair[0].end_quarter > pair[1].start_quarter + 1e-9 {
            out.conflicts.push(format!(
                "{} and {} overlap; review separate attacks or the ending",
                pair[0].id, pair[1].id
            ));
        }
    }
    for pair in d.anchors.windows(2) {
        let a = pair[0].quarter.max(d.phrase[0]);
        let b = pair[1].quarter.min(d.phrase[1]);
        if a < b {
            out.tempo_segments.push(serde_json::json!({"quarter":a,"seconds":d.seconds(a)?,"microseconds_per_quarter":1000000.*(pair[1].seconds-pair[0].seconds)/(pair[1].quarter-pair[0].quarter)}));
        }
    }
    Ok(out)
}
pub fn bass_phrase_v1_json(input: &str) -> Result<String, String> {
    let d: Draft = serde_json::from_str(input).map_err(|e| e.to_string())?;
    serde_json::to_string(&propose(&d)?).map_err(|e| e.to_string())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn draft() -> Draft {
        Draft {
            anchors: vec![
                Anchor {
                    seconds: 0.,
                    quarter: -1.,
                },
                Anchor {
                    seconds: 1.,
                    quarter: 1.,
                },
                Anchor {
                    seconds: 3.,
                    quarter: 3.,
                },
            ],
            meter: [4, 4],
            downbeat: 0.,
            phrase: [-1., 3.],
            grid: None,
            key: None,
            notes: vec![],
        }
    }
    #[test]
    fn bass_phrase_variable_tempo_inverse_and_half_time() {
        let mut d = draft();
        d.validate().unwrap();
        for i in 0..=300 {
            let t = i as f64 / 100.;
            assert!((d.seconds(d.quarter(t).unwrap()).unwrap() - t).abs() < 1e-12);
        }
        for a in &mut d.anchors {
            a.quarter *= 0.5;
        }
        assert_eq!(d.quarter(1.).unwrap(), 0.5);
    }
    #[test]
    fn bass_phrase_refuses_extrapolation() {
        assert!(draft().quarter(3.1).is_err());
        assert!(draft().seconds(-2.).is_err());
    }
}
