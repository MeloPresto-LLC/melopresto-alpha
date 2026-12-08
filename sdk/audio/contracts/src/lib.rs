// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Device-independent prepared audio contract. Musical projection is upstream.
use serde::{Deserialize, Serialize};
pub mod transport;
#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioEvent {
    pub frame:i64,pub kind:i32,pub note_id:i32,pub pitch_or_type:i32,
    pub value:f64,pub tuning_cents:f64,
    /// On a note-on (kind 1): the note's generators from Re (`nGen`), when
    /// the plan states the note's lattice identity. A receiver that is sent
    /// each note on the channel of its accidental class needs it; a note
    /// without it is not sent to such a receiver.
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub generators_from_re:Option<i32>,
}
#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioPlan {
    pub sample_rate:i32,pub count_in_frames:i64,pub duration_frames:i64,pub events:Vec<AudioEvent>,
    #[serde(default)]
    pub tuning_profiles:Vec<ParameterTransaction>,
    #[serde(default)]
    pub pitch_updates:Vec<AudioEvent>,
    #[serde(default)]
    pub backing:Vec<RecordedBacking>,
}
#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordedBacking {pub relative_path:String,pub sha256:String,pub start_frame:i64,pub speed_milli:u16}
#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParameterPoint {pub id:i32,pub steps:i32,pub value:f64}
#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParameterTransaction {pub frame:i64,pub points:Vec<ParameterPoint>}
impl AudioPlan {
    pub fn validate(&self)->Result<(),String>{
        if self.backing.len()>32 {return Err("At most 32 recorded backing assets can be prepared together".into());}
        for asset in &self.backing {
            if asset.relative_path.is_empty() || asset.relative_path.contains('\\') || !std::path::Path::new(&asset.relative_path).components().all(|c|matches!(c,std::path::Component::Normal(_))) || asset.sha256.len()!=64 || !asset.sha256.bytes().all(|b|b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) || !(500..=1000).contains(&asset.speed_milli) || asset.start_frame.unsigned_abs()>u64::from(self.sample_rate.unsigned_abs())*172800 {return Err("Invalid recorded backing descriptor".into());}
        }
        if !(8000..=384000).contains(&self.sample_rate)||self.duration_frames<=0||self.duration_frames>i64::from(self.sample_rate)*86410||self.count_in_frames<0||self.count_in_frames>self.duration_frames||self.events.len()+self.pitch_updates.len()>4_000_000||self.tuning_profiles.len()>65536{return Err("Invalid prepared audio dimensions".into());}
        for events in [&self.events,&self.pitch_updates] {
        let mut previous=0;
        for event in events {
            if event.frame<previous||event.frame>=self.duration_frames||!(1..=4).contains(&event.kind)||!event.value.is_finite()||!event.tuning_cents.is_finite(){return Err("Invalid or unordered prepared audio event".into());}
            if event.generators_from_re.is_some() && event.kind!=1 {return Err("Only a note-on states generators from Re".into());}
            previous=event.frame;
        }
        }
        let mut previous=0;
        for transaction in &self.tuning_profiles {
            if transaction.frame<previous || transaction.frame>=self.duration_frames || transaction.points.is_empty() || transaction.points.len()>128 {return Err("Invalid parameter transaction".into());}
            let mut ids=std::collections::BTreeSet::new();
            for point in &transaction.points {if !ids.insert(point.id) || point.steps<0 || !point.value.is_finite() || !(0.0..=1.0).contains(&point.value){return Err("Invalid parameter transaction point".into());}}
            previous=transaction.frame;
        }
        if self.pitch_updates.iter().any(|event|event.kind!=3 || !(0.0..=1.0).contains(&event.value)){return Err("Invalid fallback tuning expression".into());}
        Ok(())
    }
}
