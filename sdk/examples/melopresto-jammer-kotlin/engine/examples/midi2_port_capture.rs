// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Offline driver of the EXACT Jammer port adapter and mailbox state types.
//! Input: [{"time":seconds,"op":"on|off|state","voice":n,"hz":frequency,
//! "pitches":[[voice,hz]],"expression":[arousal,blue,vibrato,tremolo]}].
//! Output: timestamp followed by two network-order native MIDI2 words.
#![allow(dead_code)]
#[path = "../src/continuous_state.rs"] mod continuous_state;
#[path = "../src/midi_port.rs"] mod midi_port;
use std::io::Read;
use melo_api::{ExportEventDto,ExportEventKindDto,ExpressionSnapshotDto,SoundingPitchDto,DtTuningDto};
use continuous_state::{ContinuousState,VoicePitch};
fn emit(time:f64,packets:Vec<melo_realtime_session::MidiPortPacket>){for p in packets{assert_eq!(p.bytes.len(),8);let w:Vec<u32>=p.bytes.chunks_exact(4).map(|b|u32::from_be_bytes(b.try_into().unwrap())).collect();println!("{time:.9} {:08x} {:08x}",w[0],w[1]);}}
fn main(){
 let mut input=String::new();std::io::stdin().read_to_string(&mut input).unwrap();let events:Vec<serde_json::Value>=serde_json::from_str(&input).unwrap();
 let(mut port,description)=midi_port::JammerMidiPort::open("offline Mac","","test:UMP","UMP","[]",r#"{"kind":"midi2_absolute_pitch"}"#).unwrap();eprintln!("{description}");
 let mut sequence=0;let mut revision=0;let mut cursor=0;let mut expression=ExpressionSnapshotDto{arousal:0.0,blue_axis:0.0,motion_vibrato_intensity:0.0,tremolo_intensity:0.0};
 let end=events.last().unwrap()["time"].as_f64().unwrap()+2.0;
 for tick in 0..=(end*1000.0).ceil() as u64{let time=tick as f64/1000.0;
  while cursor<events.len()&&events[cursor]["time"].as_f64().unwrap()<=time+1e-9{
   let e=&events[cursor];let op=e["op"].as_str().unwrap();
   if let Some(values)=e["expression"].as_array(){expression=ExpressionSnapshotDto{arousal:values[0].as_f64().unwrap() as f32,blue_axis:values[1].as_f64().unwrap() as f32,motion_vibrato_intensity:values[2].as_f64().unwrap() as f32,tremolo_intensity:values[3].as_f64().unwrap() as f32};}
   if op=="state"{revision+=1;let pitches=e["pitches"].as_array().unwrap();let state=ContinuousState{revision,effective_sequence:sequence,tuning:DtTuningDto{period_cents:1200.0,generator_cents:700.0,reference_tone_hz:293.66,tone_diamond_x:0.0,tone_diamond_y:0.0},expression,voices:std::array::from_fn(|i|pitches.get(i).map(|p|VoicePitch{voice:p[0].as_u64().unwrap(),frequency_hz:p[1].as_f64().unwrap()}))};emit(time,port.continuous_at(Some(&state),tick*1_000_000));}
   else{sequence+=1;let event=ExportEventDto{sequence,kind:match op{"on"=>ExportEventKindDto::NoteStart,"off"=>ExportEventKindDto::NoteEnd,_=>panic!("unknown event")},voice_token:e["voice"].as_u64(),lattice:e.get("lattice").map(|p|melo_api::LatticePointDto{nPer:i32::try_from(p[0].as_i64().unwrap()).unwrap(),nGen:i32::try_from(p[1].as_i64().unwrap()).unwrap()}),sounding_pitch:e["hz"].as_f64().map(|frequency_hz|SoundingPitchDto{frequency_hz}),strength:Some(0.6),expression:Some(expression),snapshot_revision:revision};emit(time,port.packets_for(&event));}
   cursor+=1;
  }
  emit(time,port.continuous_at(None,tick*1_000_000));
 }
 assert_eq!(port.omitted_notes(),0);assert!(port.release_all().is_empty(),"all input notes must be released");
}
