// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Exact mapping from a continuously running device to a source that may wait.
use serde::{Deserialize,Serialize};

#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceTransition {pub device_frame:i64,pub source_frame:i64,pub running:bool}

pub fn validate(transitions:&[SourceTransition])->Result<(),String> {
    if transitions.is_empty() || transitions.len()>8_000_001 {return Err("Invalid source timeline dimensions".into());}
    let first=transitions[0];
    if first.device_frame<0 || first.source_frame!=0 {return Err("Source timeline must begin at the original source start".into());}
    for pair in transitions.windows(2) {
        let (before,after)=(pair[0],pair[1]);
        let delta=i128::from(after.device_frame)-i128::from(before.device_frame);
        let expected=i128::from(before.source_frame)+if before.running{delta}else{0};
        if delta<=0 || before.running==after.running || expected!=i128::from(after.source_frame) {return Err("Source timeline skips, repeats or reorders source samples".into());}
    }
    Ok(())
}

/// Retain rational frames through interpolation and sample-to-time conversion.
/// The caller validates once and supplies a nonnegative device position.
pub fn source_position(transitions:&[SourceTransition],device_numerator:i128,denominator:i128)->Result<i128,String> {
    if denominator<=0 || device_numerator<0 {return Err("Invalid device frame fraction".into());}
    let at=transitions.partition_point(|t|i128::from(t.device_frame)*denominator<=device_numerator);
    let point=transitions.get(at.checked_sub(1).ok_or("Device time precedes source timeline")?).ok_or("Missing source timeline")?;
    Ok(i128::from(point.source_frame)*denominator+if point.running{device_numerator-i128::from(point.device_frame)*denominator}else{0})
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture()->[SourceTransition;3] {[
        SourceTransition{device_frame:16,source_frame:0,running:true},
        SourceTransition{device_frame:116,source_frame:100,running:false},
        SourceTransition{device_frame:500,source_frame:100,running:true},
    ]}
    #[test] fn fractional_captures_cross_pause_boundaries_without_inventing_source_motion() {
        let points=fixture();validate(&points).unwrap();
        assert!(source_position(&points,15,1).is_err());
        assert_eq!(source_position(&points,231,2).unwrap(),199);
        assert_eq!(source_position(&points,233,2).unwrap(),200);
        assert_eq!(source_position(&points,999,2).unwrap(),200);
        assert_eq!(source_position(&points,1001,2).unwrap(),201);
    }
    #[test] fn hidden_seek_and_false_pause_motion_are_rejected() {
        let mut points=fixture();points[2].source_frame+=1;assert!(validate(&points).is_err());
        let mut points=fixture();points[1].device_frame-=1;assert!(validate(&points).is_err());
        let mut points=fixture();points[2].running=false;assert!(validate(&points).is_err());
    }
}
