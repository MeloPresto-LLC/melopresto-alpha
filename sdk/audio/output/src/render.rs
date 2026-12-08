// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Rust preparation worker over the reusable VST3 host's narrow C ABI.
use std::{collections::HashMap,ffi::{c_char,CStr,CString},fs::{self,File},io::{BufReader,BufWriter,Read,Write},path::{Path,PathBuf},ptr,sync::atomic::{AtomicU64,Ordering}};
use melo_audio_contracts::{AudioEvent,AudioPlan};
use melo_api::{melo_realtime_projector_midi1,melo_realtime_projector_prepare,melo_realtime_projector_project,RealtimeProjectorError,RealtimeProjectorInput,RealtimeProjectorPolicy,RealtimeProjectorRecord,RealtimeProjectorRecordKind,RealtimeProjectorRoute,REALTIME_PROJECTOR_KEY_TABLE_CHANNELS,REALTIME_PROJECTOR_SETUP_RECORDS};
use melo_realtime_session::{receiver_profiles_from_json,select_hosted_plugin,HostedNoteTransport,HostedPluginReport};
use crate::error::report;
use crate::sound::{Host,Event,PluginFormat,SoundSetup};
type Cancel=extern "C" fn()->i32;
struct Temporary(PathBuf);
impl Drop for Temporary{fn drop(&mut self){let _=fs::remove_file(&self.0);}}
static NEXT:AtomicU64=AtomicU64::new(1);

/// How long a plug-in is given to act on its preparation messages.
const SETUP_SETTLE_MILLISECONDS:i32=100;
/// The VST3 note expression that carries a note's tuning.
const TUNING_EXPRESSION:i32=2;
/// The controller number the VST3 interface gives MIDI pitch bend.
const MIDI_PITCH_BEND:i32=129;
/// The host event that sets one key's pitch in one channel's tuning table.
const KEY_TABLE_WRITE:i32=7;
/// One host event at its place on the timeline.
#[derive(Clone,Copy,Debug)]
struct Timed {frame:i64,event:Event}
/// What the plan becomes for one plug-in.
#[derive(Debug)]
struct Selected {setup:Vec<Event>,events:Vec<Timed>,omitted_notes:usize,refused_pitch_changes:usize}

/// One projected record as the host event that carries it. `midi_bytes`
/// says the plug-in is sent MIDI 1.0 bytes, formed by the shared serializer:
/// a CLAP plug-in on the MPE route, or one whose note port takes nothing else.
/// A key-table write is not MIDI: it goes to the host as it is, either way.
fn host_event(record:&RealtimeProjectorRecord,midi_bytes:bool)->Result<Event,String>{
    if midi_bytes && record.kind!=RealtimeProjectorRecordKind::KeyTableWrite {
        let message=melo_realtime_projector_midi1(record).map_err(|e|e.to_string())?;
        let packed=i32::from(message.bytes[0])|i32::from(message.bytes[1])<<8|i32::from(message.bytes[2])<<16;
        return Ok(Event{kind:6,pitch_or_type:packed,..Event::default()});
    }
    Ok(match record.kind {
        RealtimeProjectorRecordKind::NoteOn=>Event{kind:1,note_id:record.note_id,pitch_or_type:i32::from(record.key_number),value:f64::from(record.velocity),tuning_cents:f64::from(record.tuning_cents),channel:i32::from(record.channel),..Event::default()},
        RealtimeProjectorRecordKind::NoteOff=>Event{kind:2,note_id:record.note_id,pitch_or_type:i32::from(record.key_number),channel:i32::from(record.channel),..Event::default()},
        RealtimeProjectorRecordKind::TuningExpression=>Event{kind:3,note_id:record.note_id,pitch_or_type:TUNING_EXPRESSION,value:record.value,tuning_cents:f64::from(record.tuning_cents),..Event::default()},
        RealtimeProjectorRecordKind::MidiControllerWrite=>Event{kind:5,pitch_or_type:i32::from(record.controller),value:record.value,channel:i32::from(record.channel),..Event::default()},
        RealtimeProjectorRecordKind::KeyTableWrite=>Event{kind:KEY_TABLE_WRITE,pitch_or_type:i32::from(record.key_number),tuning_cents:f64::from(record.tuning_cents),channel:i32::from(record.channel),..Event::default()},
    })
}

/// Profile transactions describe the shared tuning. Each note's pitch reaches
/// the plug-in in the form the shared projector was prepared for; the plan's
/// own tuning field and tuning expressions are that projector's input, never
/// sent as they stand. Fundamental changes also need per-note pitch changes,
/// serialized one sample after a coincident profile commit.
fn select_events(plan:&AudioPlan,parameters:&HashMap<i32,i32>,expressions:&std::collections::HashSet<i32>,policy:RealtimeProjectorPolicy,midi_bytes:bool)->Result<Selected,String>{
    let mut events=Vec::new();
    let releases:HashMap<_,_>=plan.events.iter().filter(|e|e.kind==2).map(|e|(e.note_id,e.frame)).collect();
    let profile_frames:std::collections::HashSet<_>=plan.tuning_profiles.iter().map(|p|p.frame).collect();
    let mut full_profile=false;
    if let Some(first)=plan.tuning_profiles.first(){
        let supported=first.points.iter().filter(|p|parameters.contains_key(&p.id)).count();
        if supported!=0 && supported!=first.points.len(){return Err("Plug-in advertises an incomplete tuning profile".into());}
        full_profile=supported==first.points.len();
        for transaction in &plan.tuning_profiles {
            if transaction.points.len()!=first.points.len() || transaction.points.iter().zip(&first.points).any(|(a,b)|a.id!=b.id || a.steps!=b.steps){return Err("Inconsistent profile transaction metadata".into());}
            if !full_profile {continue;}
            for point in &transaction.points {
                if parameters.get(&point.id)!=Some(&point.steps){return Err("Plug-in tuning profile parameter metadata disagrees".into());}
                events.push(Timed{frame:transaction.frame,event:Event{kind:4,pitch_or_type:point.id,value:point.value,..Event::default()}});
            }
        }
    }
    let mut projector=melo_realtime_projector_prepare(policy);
    let mut records=[RealtimeProjectorRecord::default();REALTIME_PROJECTOR_SETUP_RECORDS];
    let count=melo_realtime_projector_project(&mut projector,RealtimeProjectorInput::setup(),&mut records).map_err(|e|e.to_string())?;
    let setup=records[..count].iter().map(|record|host_event(record,midi_bytes)).collect::<Result<Vec<_>,_>>()?;
    // The plan's notes and its held-note pitch changes, in time order; at one
    // frame the notes come first, as the plan lists them.
    let mut timeline:Vec<(i64,bool,&AudioEvent)>=plan.events.iter().map(|event|(event.frame,false,event)).collect();
    for update in &plan.pitch_updates {
        if update.kind!=3 || update.pitch_or_type!=TUNING_EXPRESSION{return Err("A held-note pitch change must be a tuning expression".into());}
        let frame=update.frame+i64::from(full_profile && profile_frames.contains(&update.frame));
        if releases.get(&update.note_id).is_some_and(|release|*release<=frame){continue;}
        timeline.push((frame,true,update));
    }
    timeline.sort_by_key(|(frame,update,_)|(*frame,*update));
    // Each sounding note's offset at its start, and whether the plug-in was
    // sent a note-on of its own for it.
    let mut onset_cents:HashMap<i32,(f64,bool)>=HashMap::new();
    let mut omitted_notes=0;
    let mut refused_pitch_changes=0;
    for (frame,_,event) in timeline {
        let voice=u64::try_from(event.note_id).map_err(|_|"Invalid note identifier")?;
        let input=match event.kind {
            1=>{
                let key_number=i16::try_from(event.pitch_or_type).map_err(|_|"Invalid note projection")?;
                // A plan that states the note's lattice identity hands it on; only the key-table route reads it.
                match event.generators_from_re {
                    Some(generators)=>RealtimeProjectorInput::note_start_with_generators(voice,key_number,event.tuning_cents,event.value as f32,generators),
                    None=>RealtimeProjectorInput::note_start(voice,key_number,event.tuning_cents,event.value as f32),
                }
            }
            2=>RealtimeProjectorInput::note_end(voice),
            3 if event.pitch_or_type==TUNING_EXPRESSION=>{
                // The plan states how far the held note moves from its onset pitch.
                let Some((onset,_))=onset_cents.get(&event.note_id) else {continue;};
                RealtimeProjectorInput::pitch_change(voice,onset+(event.value-0.5)*24000.0)
            }
            3=>{
                if !expressions.contains(&event.pitch_or_type){
                    if full_profile{return Err("Plug-in tuning profile lacks structural note expressions".into());}
                    continue;
                }
                // A structural expression goes only to a note the plug-in holds under this id.
                if onset_cents.get(&event.note_id).is_some_and(|(_,sent)|*sent){events.push(Timed{frame,event:Event{kind:3,note_id:event.note_id,pitch_or_type:event.pitch_or_type,value:event.value,..Event::default()}});}
                continue;
            }
            _=>return Err("Unknown audio plan event kind".into()),
        };
        let count=match melo_realtime_projector_project(&mut projector,input,&mut records){
            Ok(count)=>count,
            // Every channel the plug-in offers is sounding: the new note is left out and counted.
            Err(RealtimeProjectorError::VoiceCapacityExhausted) if event.kind==1=>{omitted_notes+=1;continue;}
            // The key-table route: the note states no accidental class, or its key of its channel's table sounds at another offset. It is left out and counted.
            Err(RealtimeProjectorError::AccidentalClassUnknown|RealtimeProjectorError::KeyTableEntryInUse) if event.kind==1=>{omitted_notes+=1;continue;}
            // A held note that shares its key of its channel's table with another sounding note stays where it is.
            Err(RealtimeProjectorError::KeyTableEntryInUse)=>{refused_pitch_changes+=1;continue;}
            Err(RealtimeProjectorError::VoiceUnknown) if event.kind!=1=>continue,
            Err(RealtimeProjectorError::HeldNotePitchChangeUnsupported)=>return Err("This song retunes held notes; the plug-in does not support per-note tuning".into()),
            Err(error)=>return Err(error.to_string()),
        };
        match event.kind {1=>{onset_cents.insert(event.note_id,(event.tuning_cents,count>0));}2=>{onset_cents.remove(&event.note_id);}_=>{}}
        for record in &records[..count]{events.push(Timed{frame:frame+i64::from(record.after_note_on),event:host_event(record,midi_bytes)?});}
    }
    events.sort_by_key(|timed|timed.frame);
    Ok(Selected{setup,events,omitted_notes,refused_pitch_changes})
}

/// How many frames the next host block holds, `limit` at most. A key-table
/// write takes effect before the block it is in, so a block ends where the
/// next write after the block's first frame begins. `index` is the first
/// event not yet delivered. The result is never zero.
fn block_frames(selected:&[Timed],index:usize,position:i64,limit:i64)->i64{
    selected[index.min(selected.len())..].iter().take_while(|timed|timed.frame<position+limit)
        .find(|timed|timed.event.kind==KEY_TABLE_WRITE && timed.frame>position).map_or(limit,|timed|timed.frame-position)
}

/// The setup messages cut into host blocks. A block holds one write at most
/// for each controller on each channel: a plug-in may keep only the last
/// write to a parameter in a block (OB-Xf 1.1 was measured on 2026-11-23 to
/// lose a registered-parameter selection that shared a block with its reset).
fn setup_key(event:&Event)->(i32,i32){if event.kind==6{(0,event.pitch_or_type&0xFFFF)}else{(event.channel,event.pitch_or_type)}}
fn setup_blocks(setup:&[Event])->Vec<&[Event]>{
    let mut blocks=Vec::new();let mut start=0;
    for (index,event) in setup.iter().enumerate(){
        if index-start==256 || setup[start..index].iter().any(|earlier|setup_key(earlier)==setup_key(event)){blocks.push(&setup[start..index]);start=index;}
    }
    if start<setup.len(){blocks.push(&setup[start..]);}
    blocks
}

fn render(library:&str,sound:&str,plan:&str,destination:&str,backing_root:Option<&str>,profiles:Option<&str>,cancel:Option<Cancel>)->Result<String,String>{
    let setup=SoundSetup::parse(sound)?;
    if plan.len()>256*1024*1024{return Err("Audio plan exceeds preparation bounds".into());}
    let plan:AudioPlan=serde_json::from_str(plan).map_err(|e|e.to_string())?;plan.validate()?;
    let host=Host::open(library,&setup.instrument,plan.sample_rate,false)?;
    let parameters=host.parameters()?.into_iter().map(|p|(p.id as i32,p.steps)).collect();
    // Open and validate every effect before doing potentially lengthy preparation.
    let effects=setup.effects.iter().map(|s|Host::open(library,s,plan.sample_rate,true)).collect::<Result<Vec<_>,_>>()?;
    let mut supported=std::collections::HashSet::new();
    let requested:std::collections::BTreeSet<_>=plan.events.iter().chain(&plan.pitch_updates).filter(|e|e.kind==3).map(|e|e.pitch_or_type).collect();
    for id in requested {if host.expression(id)?{supported.insert(id);}}
    // One selection for the plug-in, shared with every app: its profile, if
    // one matches its name and version, and what the plug-in itself reports.
    let profiles=profiles.map(receiver_profiles_from_json).transpose()?.unwrap_or_default();
    let (name,version)=host.identity()?;
    let dialects=host.note_dialects()?;
    // Whether this process could be the MTS-ESP master is the host's own report.
    let report=match host.format {
        PluginFormat::Vst3=>HostedPluginReport::vst3(host.expression(TUNING_EXPRESSION)?,host.maps_midi(1,MIDI_PITCH_BEND)?),
        PluginFormat::Clap=>HostedPluginReport::clap(dialects&1!=0,dialects&2!=0),
    }.with_mts_esp_master(host.mts_master_available()?);
    let mut hosted=select_hosted_plugin(&name,&version,report,&profiles,"melopresto-keyboard-render")?;
    // The key-table route needs this process to be the master from before the
    // first note until the last block; the tables start at 12-TET. If another
    // master registered since the host was asked, the selection is made again
    // without one: a registered master is never displaced.
    let mut master=None;
    if matches!(hosted.policy.route,RealtimeProjectorRoute::KeyTablePerAccidentalClass{..}) {
        match host.mts_master_register(REALTIME_PROJECTOR_KEY_TABLE_CHANNELS as i32) {
            Ok(registered)=>master=Some(registered),
            Err(_)=>hosted=select_hosted_plugin(&name,&version,report.with_mts_esp_master(false),&profiles,"melopresto-keyboard-render")?,
        }
    }
    // A CLAP plug-in is sent MIDI bytes on the MPE route, and for key numbers alone when its note port takes nothing else.
    let midi_bytes=hosted.note_transport==HostedNoteTransport::MidiBytes;
    let Selected{setup,events:selected,omitted_notes,refused_pitch_changes}=select_events(&plan,&parameters,&supported,hosted.policy,midi_bytes)?;
    let profile_applied=plan.tuning_profiles.first().is_some_and(|p|p.points.iter().all(|point|parameters.contains_key(&point.id)));
    let destination=Path::new(destination);let parent=destination.parent().ok_or("Audio destination has no directory")?;
    fs::create_dir_all(parent).map_err(|e|e.to_string())?;
    let mut backing=crate::backing::BackingMix::prepare(&plan,backing_root.map(Path::new),parent,&||cancel.is_some_and(|callback|callback()!=0))?;
    let temporary=Temporary(parent.join(format!(".melo-render-{}-{}.f32",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed))));
    let mut output=BufWriter::new(File::options().write(true).create_new(true).open(&temporary.0).map_err(|e|e.to_string())?);
    let mut events=Vec::with_capacity(4096);let mut samples=[0f32;512];let mut raw=[0u8;2048];
    let instrument_latency=host.latency()?;let mut latency=instrument_latency;
    let mut index=0;let mut position=0;let mut peak=0f32;
    // What prepares the plug-in is delivered before the timeline starts, one
    // message per sample so that their order survives, and its sound is discarded.
    for block in setup_blocks(&setup){
        events.clear();events.extend(block.iter().enumerate().map(|(offset,event)|Event{offset:offset as i32,..*event}));
        host.process(256,&events,None,&mut samples)?;
    }
    // A plug-in may apply that preparation on the application's main message
    // loop (OB-Xf 1.1 does); it is given the time before the first note.
    if !setup.is_empty(){host.idle(SETUP_SETTLE_MILLISECONDS)?;}
    while position<plan.duration_frames+i64::from(instrument_latency) {
        if cancel.is_some_and(|callback|callback()!=0){return Err("Audio preparation cancelled".into());}
        // A block ends where a key-table write begins, so that the write is applied at its own frame.
        let frames=block_frames(&selected,index,position,(plan.duration_frames+i64::from(instrument_latency)-position).min(256)) as i32;events.clear();
        while let Some(event)=selected.get(index).filter(|e|e.frame<position+i64::from(frames)){
            index+=1;
            if events.len()>=4096{return Err("Too many audio events in one block".into());}
            events.push(Event{offset:(event.frame-position) as i32,..event.event});
        }
        host.process(frames as usize,&events,None,&mut samples)?;
        if host.latency()?!=instrument_latency{return Err("Plug-in changed latency during preparation".into());}
        let skip=(i64::from(instrument_latency)-position).clamp(0,i64::from(frames)) as usize;
        let aligned=&mut samples[skip*2..frames as usize*2];
        if !aligned.is_empty(){backing.mix(position+skip as i64-i64::from(instrument_latency),aligned)?;}
        for(i,sample)in aligned.iter().enumerate(){if !sample.is_finite(){return Err("VST3 output contains non-finite samples".into());}peak=peak.max(sample.abs());raw[i*4..i*4+4].copy_from_slice(&sample.to_le_bytes());}
        output.write_all(&raw[..aligned.len()*4]).map_err(|e|e.to_string())?;position+=i64::from(frames);
    }
    output.flush().map_err(|e|e.to_string())?;drop(output);
    // The instrument has sounded its last block: this process stops being the MTS-ESP master.
    drop(master);
    let initial_state=host.state()?;let mut state_bytes=initial_state.as_ref().map_or(0,Vec::len);
    let mut paths=vec![host.path.clone()];let mut states=vec![initial_state];
    let mut current=temporary;
    for effect in &effects{
        let next=Temporary(parent.join(format!(".melo-effect-{}-{}.f32",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed))));
        let effect_latency=effect.latency()?;
        peak=process_effect(effect,&current.0,&next.0,plan.duration_frames,effect_latency,cancel)?;
        latency=latency.checked_add(effect_latency).ok_or("Effect chain latency overflow")?;
        let state=effect.state()?;state_bytes+=state.as_ref().map_or(0,Vec::len);
        if state_bytes>16*1024*1024{return Err("Combined plug-in state exceeds 16 MiB".into());}
        paths.push(effect.path.clone());states.push(state);current=next;
    }
    let plugin_id=if paths.len()==1{paths.remove(0)}else{serde_json::to_string(&paths).map_err(|e|e.to_string())?};
    let plugin_state=if effects.is_empty(){states.remove(0)}else if states.iter().all(Option::is_some){
        let mut combined=b"MeloPrestoVST3Chain\x01".to_vec();combined.extend_from_slice(&(states.len() as u32).to_le_bytes());
        for state in states{let bytes=state.unwrap();combined.extend_from_slice(&(bytes.len() as u32).to_le_bytes());combined.extend(bytes);}Some(combined)
    }else{None};
    fs::rename(&current.0,destination).map_err(|e|e.to_string())?;
    Ok(serde_json::json!({"sample_rate":plan.sample_rate,"frames":plan.duration_frames,"count_in_frames":plan.count_in_frames,"peak":peak,"plugin_id":plugin_id,"plugin_latency_frames":latency,"profile_transactions":if profile_applied{plan.tuning_profiles.len()}else{0},"pitch_update_count":plan.pitch_updates.len(),"plugin_state":plugin_state,
        "output_mode":format!("{:?}",hosted.selection.mode.name),"receiver_profile":hosted.selection.mode.selected_profile,"omitted_notes":omitted_notes,"refused_pitch_changes":refused_pitch_changes,
        "note_identity":format!("{:?}",hosted.policy.identity),"plugin_name":name,"plugin_version":version}).to_string())
}
fn process_effect(host:&Host,source:&Path,target:&Path,duration:i64,latency:i32,cancel:Option<Cancel>)->Result<f32,String>{
    let mut reader=BufReader::new(File::open(source).map_err(|e|e.to_string())?);
    let mut writer=BufWriter::new(File::options().write(true).create_new(true).open(target).map_err(|e|e.to_string())?);
    let(mut raw,mut input,mut output)=([0u8;2048],[0f32;512],[0f32;512]);let mut position=0;let mut peak=0f32;
    while position<duration+i64::from(latency){
        if cancel.is_some_and(|f|f()!=0){return Err("Audio preparation cancelled".into());}
        let frames=(duration+i64::from(latency)-position).min(256) as usize;
        let available=(duration-position).clamp(0,frames as i64) as usize;
        input.fill(0.0);reader.read_exact(&mut raw[..available*8]).map_err(|e|e.to_string())?;
        for(i,bytes)in raw[..available*8].chunks_exact(4).enumerate(){input[i]=f32::from_le_bytes(bytes.try_into().unwrap());}
        host.process(frames,&[],Some(&input),&mut output)?;
        if host.latency()?!=latency{return Err("Effect changed latency during preparation".into());}
        let skip=(i64::from(latency)-position).clamp(0,frames as i64) as usize;
        for(i,sample)in output[skip*2..frames*2].iter().enumerate(){peak=peak.max(sample.abs());raw[i*4..i*4+4].copy_from_slice(&sample.to_le_bytes());}
        writer.write_all(&raw[..(frames-skip)*8]).map_err(|e|e.to_string())?;position+=frames as i64;
    }
    writer.flush().map_err(|e|e.to_string())?;Ok(peak)
}
unsafe fn argument<'a>(value:*const c_char)->Result<&'a str,String>{if value.is_null(){return Err("Missing render argument".into());}CStr::from_ptr(value).to_str().map_err(|e|e.to_string())}
/// `profiles` is null or a JSON array of receiver profiles, the app's loaded data.
#[no_mangle] pub unsafe extern "C" fn melo_output_render(library:*const c_char,plugin:*const c_char,plan:*const c_char,destination:*const c_char,backing_root:*const c_char,profiles:*const c_char,cancel:Option<Cancel>)->*mut c_char {
    let result=(||render(argument(library)?,argument(plugin)?,argument(plan)?,argument(destination)?,if backing_root.is_null(){None}else{Some(argument(backing_root)?)},if profiles.is_null(){None}else{Some(argument(profiles)?)},cancel))();
    match result{Ok(value)=>CString::new(value).unwrap().into_raw(),Err(error)=>{report(error);ptr::null_mut()}}
}
#[no_mangle] pub unsafe extern "C" fn melo_output_free_string(value:*mut c_char){if !value.is_null(){drop(CString::from_raw(value));}}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::parameter_events;
    #[test]
    #[ignore = "Requires the built VST3 host, installed instrument and upstream gain fixture"]
    fn real_effect_chain_and_saved_controls_process_the_complete_mix(){
        let library=std::env::var("MELO_TEST_HOST").unwrap();let instrument=std::env::var("MELO_TEST_INSTRUMENT").unwrap();let gain=std::env::var("MELO_TEST_EFFECT").unwrap();let delayed=std::env::var("MELO_TEST_LATENCY").unwrap();
        let directory=std::env::temp_dir().join(format!("melo-effects-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));fs::create_dir(&directory).unwrap();
        let mut setup=serde_json::json!({"version":1,"instrument":{"path":instrument},"effects":[]});
        use sha2::Digest;
        let backing=include_bytes!("../tests/fixtures/backing-tones.ogg");fs::write(directory.join("backing.ogg"),backing).unwrap();
        let source=serde_json::json!({"sample_rate":48000,"count_in_frames":0,"duration_frames":48127,"backing":[{"relative_path":"backing.ogg","sha256":format!("{:x}",sha2::Sha256::digest(backing)),"start_frame":777,"speed_milli":1000}],"events":[{"frame":1017,"kind":1,"note_id":1,"pitch_or_type":60,"value":0.8,"tuning_cents":0},{"frame":36101,"kind":2,"note_id":1,"pitch_or_type":60,"value":0,"tuning_cents":0}]}).to_string();
        let baseline=directory.join("dry.f32");let wet=directory.join("wet.f32");
        let dry:serde_json::Value=serde_json::from_str(&render(&library,&setup.to_string(),&source,baseline.to_str().unwrap(),directory.to_str(),None,None).unwrap()).unwrap();
        assert!(dry["peak"].as_f64().unwrap()>0.001);
        let config=crate::sound::PluginSetup{path:gain,state:None,parameters:Vec::new()};
        let host=Host::open(&library,&config,48000,true).unwrap();let gain_id=host.parameters().unwrap().into_iter().find(|p|p.title=="Gain").unwrap().id;
        let mut first=config.clone();first.parameters.push(crate::sound::ParameterValue{id:gain_id,value:0.5});
        host.process(1,&parameter_events(&first),Some(&[0.,0.]),&mut[0.,0.]).unwrap();first.state=host.state().unwrap();first.parameters.clear();assert!(first.state.is_some());drop(host);
        let mut second=config;second.parameters.push(crate::sound::ParameterValue{id:gain_id,value:0.25});
        setup["effects"]=serde_json::json!([first,second]);
        let result:serde_json::Value=serde_json::from_str(&render(&library,&setup.to_string(),&source,wet.to_str().unwrap(),directory.to_str(),None,None).unwrap()).unwrap();
        assert_ne!(result["plugin_id"],dry["plugin_id"]);assert_ne!(result["plugin_state"],dry["plugin_state"]);
        let dry_bytes=fs::read(&baseline).unwrap();let wet_bytes=fs::read(&wet).unwrap();assert_eq!(dry_bytes.len(),48127*8);assert_eq!(wet_bytes.len(),dry_bytes.len());
        let mut max_error=0f32;
        for(a,b)in dry_bytes.chunks_exact(4).zip(wet_bytes.chunks_exact(4)){let expected=f32::from_le_bytes(a.try_into().unwrap())*0.125;let actual=f32::from_le_bytes(b.try_into().unwrap());max_error=max_error.max((actual-expected).abs());}
        assert!(max_error<1e-6,"Serial saved-state/parameter gain mismatch: {max_error}");
        setup["effects"].as_array_mut().unwrap().insert(1,serde_json::json!({"path":delayed.clone()}));
        let delayed_result:serde_json::Value=serde_json::from_str(&render(&library,&setup.to_string(),&source,wet.to_str().unwrap(),directory.to_str(),None,None).unwrap()).unwrap();
        assert_eq!(delayed_result["plugin_latency_frames"].as_i64().unwrap(),result["plugin_latency_frames"].as_i64().unwrap()+17);
        assert_eq!(fs::read(&wet).unwrap(),wet_bytes,"Declared effect latency must preserve every sample, including the partial final block");
        let mut backing_only:serde_json::Value=serde_json::from_str(&source).unwrap();backing_only["events"]=serde_json::json!([]);
        let mut plain=setup.clone();plain["effects"]=serde_json::json!([]);
        render(&library,&plain.to_string(),&backing_only.to_string(),baseline.to_str().unwrap(),directory.to_str(),None,None).unwrap();
        let backing_expected=fs::read(&baseline).unwrap();plain["instrument"]=serde_json::json!({"path":delayed});
        render(&library,&plain.to_string(),&backing_only.to_string(),baseline.to_str().unwrap(),directory.to_str(),None,None).unwrap();
        assert_eq!(fs::read(&baseline).unwrap(),backing_expected,"Instrument latency compensation must leave the recorded backing aligned and complete");
        setup["effects"][0]["path"]=setup["instrument"]["path"].clone();
        assert!(render(&library,&setup.to_string(),&source,wet.to_str().unwrap(),None,None,None).unwrap_err().contains("input"));assert_eq!(fs::read(&wet).unwrap(),wet_bytes);
        println!("PASS synth plus OGG stereo serial effects: 48,127 frames, gain 0.125, max error {max_error}, 17-frame latency compensated byte-exactly, changed route identity/state, invalid effect preserves destination");
        fs::remove_dir_all(directory).unwrap();
    }
    use melo_api::{MpeEnable,MpePolicy,NoteIdentity,RealtimeProjectorRoute};
    fn policy(route:RealtimeProjectorRoute)->RealtimeProjectorPolicy{RealtimeProjectorPolicy{route,identity:NoteIdentity::NoteId}}
    fn kinds(selected:&Selected)->Vec<i32>{selected.events.iter().map(|timed|timed.event.kind).collect()}
    /// One note 30 cents above key 60 with its two structural expressions, a
    /// tuning profile committed at its start and again at frame 24000, and a
    /// held-note pitch change of 24 cents at that second commit.
    fn plan()->AudioPlan{
        let mut plan:AudioPlan=serde_json::from_value(serde_json::json!({"sample_rate":48000,"duration_frames":48000,"count_in_frames":0,
            "events":[{"frame":255,"kind":1,"note_id":1,"pitch_or_type":60,"value":0.5,"tuning_cents":30.0},{"frame":255,"kind":3,"note_id":1,"pitch_or_type":100,"value":0.5,"tuning_cents":0},
                {"frame":40000,"kind":2,"note_id":1,"pitch_or_type":60,"value":0,"tuning_cents":0}],
            "tuning_profiles":[{"frame":0,"points":[{"id":500,"steps":0,"value":0.1},{"id":501,"steps":1,"value":1}]}],
            "pitch_updates":[{"frame":24000,"kind":3,"note_id":1,"pitch_or_type":2,"value":0.501,"tuning_cents":0}]
        })).unwrap();
        let mut change=plan.tuning_profiles[0].clone();change.frame=24000;plan.tuning_profiles.push(change);
        plan.validate().unwrap();plan
    }
    #[test]
    fn profile_selection_is_complete_and_preserves_required_pitch_updates(){
        let plan=plan();
        let expression=policy(RealtimeProjectorRoute::Vst3TuningExpression);
        let expressions=[100,2].into_iter().collect();
        let full=select_events(&plan,&[(500,0),(501,1)].into_iter().collect(),&expressions,expression,false).unwrap();
        assert_eq!(kinds(&full),vec![4,4,1,3,3,4,4,3,2]);
        let update=full.events[7];
        assert_eq!(update.frame,24001,"The pitch change follows a coincident profile commit by one sample");
        let ordinary=select_events(&plan,&HashMap::new(),&expressions,expression,false).unwrap();
        assert_eq!(kinds(&ordinary),vec![1,3,3,3,2]);assert_eq!(ordinary.events[3].frame,24000);
        assert!(ordinary.setup.is_empty());assert_eq!(ordinary.omitted_notes,0);
        assert!(select_events(&plan,&[(500,0)].into_iter().collect(),&expressions,expression,false).unwrap_err().contains("incomplete"));
        assert!(select_events(&plan,&[(500,0),(501,0)].into_iter().collect(),&expressions,expression,false).unwrap_err().contains("metadata"));
        assert!(select_events(&plan,&[(500,0),(501,1)].into_iter().collect(),&[2].into_iter().collect(),expression,false).unwrap_err().contains("structural"));
    }
    #[test]
    fn a_tuning_expression_plug_in_is_sent_a_zero_field_and_the_whole_offset(){
        let selected=select_events(&plan(),&HashMap::new(),&[2].into_iter().collect(),policy(RealtimeProjectorRoute::Vst3TuningExpression),false).unwrap();
        assert_eq!(kinds(&selected),vec![1,3,3,2],"The unsupported structural expression is left out");
        let(on,at_start,moved)=(selected.events[0].event,selected.events[1].event,selected.events[2].event);
        assert_eq!((on.pitch_or_type,on.tuning_cents,on.note_id),(60,0.0,1));
        assert_eq!((at_start.pitch_or_type,at_start.value),(2,0.5+30.0/24000.0));
        assert_eq!(selected.events[1].frame,255,"The expression shares the note-on's sample");
        assert!((moved.value-(0.5+54.0/24000.0)).abs()<1e-12,"A held note is sent its whole new offset, 30 + 24 cents: {}",moved.value);
    }
    #[test]
    fn a_note_on_tuning_plug_in_is_sent_the_offset_in_the_field_and_cannot_be_retuned_while_held(){
        let mut plan=plan();
        let field=policy(RealtimeProjectorRoute::Vst3NoteOnTuning);
        assert!(select_events(&plan,&HashMap::new(),&[2].into_iter().collect(),field,false).unwrap_err().contains("held notes"));
        assert!(select_events(&plan,&HashMap::new(),&[2].into_iter().collect(),policy(RealtimeProjectorRoute::KeyNumberOnly),false).unwrap_err().contains("held notes"));
        plan.pitch_updates.clear();
        let selected=select_events(&plan,&HashMap::new(),&std::collections::HashSet::new(),field,false).unwrap();
        assert_eq!(kinds(&selected),vec![1,2]);
        assert_eq!(selected.events[0].event.tuning_cents,30.0);
        let plain=select_events(&plan,&HashMap::new(),&std::collections::HashSet::new(),policy(RealtimeProjectorRoute::KeyNumberOnly),false).unwrap();
        assert_eq!(plain.events[0].event.tuning_cents,0.0,"Key numbers alone carry no exact pitch");
    }
    #[test]
    fn an_mpe_plug_in_is_sent_each_note_on_its_own_channel_with_the_bend_placed_by_its_policy(){
        let plan=plan();
        let follows=policy(RealtimeProjectorRoute::Mpe(MpePolicy::new(15,2400,true,MpeEnable::AlreadyOn,false).unwrap()));
        let selected=select_events(&plan,&HashMap::new(),&std::collections::HashSet::new(),follows,false).unwrap();
        assert!(selected.setup.is_empty(),"A plug-in with MPE already on needs no preparation");
        assert_eq!(kinds(&selected),vec![1,5,5,2]);
        let(on,bend,moved,off)=(selected.events[0],selected.events[1],selected.events[2],selected.events[3]);
        assert_eq!((on.frame,on.event.channel,on.event.pitch_or_type,on.event.tuning_cents),(255,1,60,0.0));
        assert_eq!((bend.frame,bend.event.channel,bend.event.pitch_or_type),(256,1,129),"The bend follows the note-on by one sample, here into the next block");
        assert_eq!(bend.event.value,f64::from(8192_u16+102)/16383.0,"30 of 2,400 cents of the upper 8,191 steps");
        assert_eq!((moved.frame,moved.event.kind,moved.event.channel),(24000,5,1));
        assert_eq!(moved.event.value,f64::from(8192_u16+184)/16383.0,"54 of 2,400 cents");
        assert_eq!((off.event.channel,off.event.pitch_or_type),(1,60));

        let first=policy(RealtimeProjectorRoute::Mpe(MpePolicy::new(15,4800,false,MpeEnable::ConfigurationMessage,true).unwrap()));
        let selected=select_events(&plan,&HashMap::new(),&std::collections::HashSet::new(),first,false).unwrap();
        assert_eq!(selected.setup.len(),96,"The configuration message and the range on 15 channels");
        assert!(selected.setup.iter().all(|event|event.kind==5));
        assert_eq!((selected.setup[0].channel,selected.setup[0].pitch_or_type),(0,101));
        let blocks=setup_blocks(&selected.setup);
        assert_eq!(blocks.iter().map(|block|block.len()).sum::<usize>(),96,"Every message is delivered");
        assert_eq!(blocks.len(),17,"Each registered-parameter message's reset opens a new block");
        assert!(blocks.iter().all(|block|block.iter().enumerate().all(|(index,event)|block[..index].iter().all(|earlier|(earlier.channel,earlier.pitch_or_type)!=(event.channel,event.pitch_or_type)))));

        // The same route as MIDI bytes, for a CLAP plug-in: one MIDI 1.0 message per event.
        let bytes=select_events(&plan,&HashMap::new(),&std::collections::HashSet::new(),first,true).unwrap();
        assert!(bytes.setup.iter().chain(bytes.events.iter().map(|timed|&timed.event)).all(|event|event.kind==6));
        assert_eq!(bytes.setup[0].pitch_or_type,0xB0|101<<8,"Controller 101 with value 0 on the manager channel");
        assert_eq!(setup_blocks(&bytes.setup).len(),17);
        let on=bytes.events.iter().find(|timed|timed.event.pitch_or_type&0xF0==0x90).unwrap();
        assert_eq!(on.event.pitch_or_type,0x91|60<<8|64<<16,"Note On on member channel 2, key 60, strength 0.5");
        assert_eq!(kinds(&selected),vec![5,1,5,2]);
        assert_eq!((selected.events[0].frame,selected.events[1].frame),(255,255));
    }
    /// The route for an MTS-ESP client (MTS-ESP is ODDSound's shared tuning
    /// table) that reads a table per MIDI channel.
    fn key_table(held_notes_follow:bool)->RealtimeProjectorPolicy{policy(RealtimeProjectorRoute::KeyTablePerAccidentalClass{held_notes_follow})}
    /// A natural note (Re, 0 generators from Re) on key 62; then a sharp (6
    /// generators) and a flat (-6) that share key 68 and sound together.
    fn lattice_plan(extra:serde_json::Value)->AudioPlan{
        let mut events=vec![serde_json::json!({"frame":100,"kind":1,"note_id":1,"pitch_or_type":62,"value":0.5,"tuning_cents":0.0,"generators_from_re":0}),
            serde_json::json!({"frame":300,"kind":1,"note_id":2,"pitch_or_type":68,"value":0.5,"tuning_cents":-20.5,"generators_from_re":6}),
            serde_json::json!({"frame":300,"kind":1,"note_id":3,"pitch_or_type":68,"value":0.5,"tuning_cents":20.5,"generators_from_re":-6}),
            serde_json::json!({"frame":40000,"kind":2,"note_id":1,"pitch_or_type":62,"value":0,"tuning_cents":0}),
            serde_json::json!({"frame":40000,"kind":2,"note_id":2,"pitch_or_type":68,"value":0,"tuning_cents":0}),
            serde_json::json!({"frame":40000,"kind":2,"note_id":3,"pitch_or_type":68,"value":0,"tuning_cents":0})];
        events.extend(extra.as_array().unwrap().iter().cloned());
        let mut plan:AudioPlan=serde_json::from_value(serde_json::json!({"sample_rate":48000,"duration_frames":48000,"count_in_frames":0,"events":events})).unwrap();
        plan.events.sort_by_key(|event|event.frame);plan.validate().unwrap();plan
    }
    #[test]
    fn a_plan_note_on_may_state_its_generators_from_re_and_nothing_else_may(){
        let plan=|event:serde_json::Value|->Result<AudioPlan,String>{
            let plan:AudioPlan=serde_json::from_value(serde_json::json!({"sample_rate":48000,"count_in_frames":0,"duration_frames":48000,"events":[event]})).map_err(|e|e.to_string())?;
            plan.validate().map(|_|plan)
        };
        let on=serde_json::json!({"frame":10,"kind":1,"note_id":1,"pitch_or_type":68,"value":0.8,"tuning_cents":-20.5});
        assert_eq!(plan(on.clone()).unwrap().events[0].generators_from_re,None,"A plan that states no lattice identity is still a plan");
        assert!(!serde_json::to_string(&plan(on.clone()).unwrap()).unwrap().contains("generators_from_re"));
        let mut lattice=on;lattice["generators_from_re"]=serde_json::json!(6);
        let stated=plan(lattice).unwrap();
        assert_eq!(stated.events[0].generators_from_re,Some(6));
        assert!(serde_json::to_string(&stated).unwrap().contains("\"generators_from_re\":6"));
        let off=serde_json::json!({"frame":10,"kind":2,"note_id":1,"pitch_or_type":68,"value":0.0,"tuning_cents":0.0,"generators_from_re":6});
        assert!(plan(off).unwrap_err().contains("note-on"));
    }
    #[test]
    fn a_key_table_plug_in_is_sent_each_note_on_the_channel_of_its_accidental_class_after_its_table_write(){
        let selected=select_events(&lattice_plan(serde_json::json!([])),&HashMap::new(),&std::collections::HashSet::new(),key_table(true),false).unwrap();
        assert!(selected.setup.is_empty());assert_eq!((selected.omitted_notes,selected.refused_pitch_changes),(0,0));
        assert_eq!(kinds(&selected),vec![1,7,1,7,1,2,2,2],"The natural note's key is already at 12-TET; the other two are set first");
        let event=|index:usize|selected.events[index].event;
        assert_eq!((selected.events[0].frame,event(0).channel,event(0).pitch_or_type,event(0).tuning_cents),(100,0,62,0.0));
        assert_eq!((selected.events[1].frame,event(1).channel,event(1).pitch_or_type,event(1).tuning_cents),(300,2,68,-20.5),"The sharp's key on the third channel's table");
        assert_eq!((selected.events[2].frame,event(2).channel,event(2).pitch_or_type,event(2).note_id,event(2).tuning_cents),(300,2,68,2,0.0),"Its note-on carries no pitch of its own");
        assert_eq!((selected.events[3].frame,event(3).channel,event(3).tuning_cents),(300,1,20.5),"The flat's key on the second channel's table");
        assert_eq!((event(4).channel,event(4).pitch_or_type,event(4).note_id),(1,68,3));
        assert_eq!((event(5).channel,event(6).channel,event(7).channel),(0,2,1),"Each note-off names its note's channel");
        // A plug-in that takes notes as MIDI bytes: the notes are bytes, the table writes are not.
        let bytes=select_events(&lattice_plan(serde_json::json!([])),&HashMap::new(),&std::collections::HashSet::new(),key_table(true),true).unwrap();
        assert_eq!(kinds(&bytes),vec![6,7,6,7,6,6,6,6]);
        assert_eq!(bytes.events[2].event.pitch_or_type,0x92|68<<8|64<<16,"Note On on channel 3, key 68, strength 0.5");
    }
    #[test]
    fn a_key_table_plug_in_is_not_sent_a_note_without_generators_or_one_whose_key_sounds_at_another_offset(){
        // Note 4 states no generators from Re. Note 5 is a second sharp that needs key 68 at +41 cents while note 2 holds it at -20.5.
        let plan=lattice_plan(serde_json::json!([{"frame":500,"kind":1,"note_id":4,"pitch_or_type":65,"value":0.5,"tuning_cents":3.0},{"frame":41000,"kind":2,"note_id":4,"pitch_or_type":65,"value":0,"tuning_cents":0},
            {"frame":600,"kind":1,"note_id":5,"pitch_or_type":68,"value":0.5,"tuning_cents":41.0,"generators_from_re":5},{"frame":41000,"kind":2,"note_id":5,"pitch_or_type":68,"value":0,"tuning_cents":0}]));
        let selected=select_events(&plan,&HashMap::new(),&std::collections::HashSet::new(),key_table(true),false).unwrap();
        assert_eq!(selected.omitted_notes,2);
        assert_eq!(kinds(&selected),vec![1,7,1,7,1,2,2,2],"Neither left-out note, nor its release, is sent");
        // On every other route the same plan sends all five notes: the generators are read by the key-table route alone.
        let plain=select_events(&plan,&HashMap::new(),&std::collections::HashSet::new(),policy(RealtimeProjectorRoute::Vst3NoteOnTuning),false).unwrap();
        assert_eq!((plain.omitted_notes,plain.events.iter().filter(|timed|timed.event.kind==1).count()),(0,5));
    }
    #[test]
    fn a_key_table_plug_in_has_a_held_note_moved_by_a_table_write_with_every_sounding_of_the_same_note(){
        // Note 6 is note 1 sounded a second time: Re on key 62. Note 7, from frame 30000, is another note on that key of that channel.
        let mut plan=lattice_plan(serde_json::json!([{"frame":700,"kind":1,"note_id":6,"pitch_or_type":62,"value":0.5,"tuning_cents":0.0,"generators_from_re":0},{"frame":40000,"kind":2,"note_id":6,"pitch_or_type":62,"value":0,"tuning_cents":0},
            {"frame":30000,"kind":1,"note_id":7,"pitch_or_type":62,"value":0.5,"tuning_cents":4.0,"generators_from_re":2},{"frame":40000,"kind":2,"note_id":7,"pitch_or_type":62,"value":0,"tuning_cents":0}]));
        // The sharp moves 6.5 cents up at frame 20000. Notes 1 and 6 move 4 cents up together at 21000. At 31000 note 1 is asked to move again, while note 7 holds the key.
        plan.pitch_updates=serde_json::from_value(serde_json::json!([{"frame":20000,"kind":3,"note_id":2,"pitch_or_type":2,"value":0.5+6.5/24000.0,"tuning_cents":0},
            {"frame":21000,"kind":3,"note_id":1,"pitch_or_type":2,"value":0.5+4.0/24000.0,"tuning_cents":0},{"frame":21000,"kind":3,"note_id":6,"pitch_or_type":2,"value":0.5+4.0/24000.0,"tuning_cents":0},
            {"frame":31000,"kind":3,"note_id":1,"pitch_or_type":2,"value":0.5+9.0/24000.0,"tuning_cents":0}])).unwrap();
        plan.validate().unwrap();
        let selected=select_events(&plan,&HashMap::new(),&[2].into_iter().collect(),key_table(true),false).unwrap();
        let writes_at=|frame:i64|selected.events.iter().filter(|timed|timed.event.kind==7 && timed.frame==frame).map(|timed|timed.event).collect::<Vec<_>>();
        let moved=writes_at(20000);
        assert_eq!(moved.len(),1);
        assert_eq!((moved[0].channel,moved[0].pitch_or_type),(2,68));
        assert!((moved[0].tuning_cents-(-14.0)).abs()<1e-4,"The whole new offset, -20.5 + 6.5 cents: {}",moved[0].tuning_cents);
        let together=writes_at(21000);
        assert_eq!(together.len(),1,"One write moves both soundings of the note");
        assert_eq!((together[0].channel,together[0].pitch_or_type),(0,62));
        assert!((together[0].tuning_cents-4.0).abs()<1e-4);
        assert!(writes_at(30000).is_empty(),"Note 7 starts at the offset the key has");
        assert!(writes_at(31000).is_empty(),"The refused change sends nothing");
        assert_eq!((selected.omitted_notes,selected.refused_pitch_changes),(0,1));
        // A plug-in whose held notes do not follow the table cannot play a song that retunes held notes.
        assert!(select_events(&plan,&HashMap::new(),&[2].into_iter().collect(),key_table(false),false).unwrap_err().contains("held notes"));
    }
    #[test]
    fn a_block_is_cut_at_a_key_table_write_and_is_never_empty(){
        let timed=|frame:i64,kind:i32|Timed{frame,event:Event{kind,..Event::default()}};
        let events=[timed(10,1),timed(100,7),timed(100,1),timed(300,7),timed(300,1),timed(556,7),timed(600,2)];
        // From frame 0: the write at 100 opens the next block.
        assert_eq!(block_frames(&events,0,0,256),100);
        // From 100, where events 1 and 2 are due at offset 0: a full block would hold the write at 300, so it ends there.
        assert_eq!(block_frames(&events,1,100,256),200);
        assert_eq!(block_frames(&events,3,300,256),256,"A write at a block's first frame cuts nothing; the next is at the block's end");
        assert_eq!(block_frames(&events,5,556,256),256);
        assert_eq!(block_frames(&events,7,812,100),100,"No event is left: the block is as long as the caller allows");
        // Two writes at adjacent frames give a one-frame block, never a zero-frame one.
        let close=[timed(50,7),timed(51,7)];
        assert_eq!((block_frames(&close,0,0,256),block_frames(&close,0,50,256),block_frames(&close,1,51,256)),(50,1,256));
    }
    #[test]
    fn a_note_beyond_the_channels_an_mpe_plug_in_offers_is_left_out_and_counted(){
        let events:Vec<_>=(1..=16).flat_map(|id|[serde_json::json!({"frame":id,"kind":1,"note_id":id,"pitch_or_type":60,"value":0.5,"tuning_cents":0.0}),serde_json::json!({"frame":1000+id,"kind":2,"note_id":id,"pitch_or_type":60,"value":0,"tuning_cents":0})]).collect();
        let mut plan:AudioPlan=serde_json::from_value(serde_json::json!({"sample_rate":48000,"duration_frames":48000,"count_in_frames":0,"events":events})).unwrap();
        plan.events.sort_by_key(|event|event.frame);
        let mpe=policy(RealtimeProjectorRoute::Mpe(MpePolicy::new(15,2400,true,MpeEnable::AlreadyOn,false).unwrap()));
        let selected=select_events(&plan,&HashMap::new(),&std::collections::HashSet::new(),mpe,false).unwrap();
        assert_eq!(selected.omitted_notes,1);
        assert_eq!(selected.events.iter().filter(|timed|timed.event.kind==1).count(),15);
        assert_eq!(selected.events.iter().filter(|timed|timed.event.kind==2).count(),15,"The left-out note's release is not sent");
    }
}
