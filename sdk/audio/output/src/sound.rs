// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Bounded, reusable VST3 sound configuration. No musical facts live here.
use std::{collections::HashSet,ffi::{c_char,c_void,CStr,CString},fs,path::Path,ptr};
use libloading::Library;
use serde::{Deserialize,Serialize};

#[repr(C)]
#[derive(Clone,Copy,Debug,Default)]
pub(crate) struct Event {pub kind:i32,pub offset:i32,pub note_id:i32,pub pitch_or_type:i32,pub value:f64,pub tuning_cents:f64,pub channel:i32,pub reserved:i32}
#[repr(C)]
struct NativeParameter {id:u32,steps:i32,flags:i32,title:[u16;128],units:[u16;128],value:f64,default_value:f64}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ParameterValue {pub id:u32,pub value:f64}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PluginSetup {pub path:String,#[serde(default)]pub state:Option<Vec<u8>>,#[serde(default)]pub parameters:Vec<ParameterValue>}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SoundSetup {pub version:u32,pub instrument:PluginSetup,#[serde(default)]pub effects:Vec<PluginSetup>}
impl SoundSetup {
    pub fn parse(source:&str)->Result<Self,String>{
        if source.len()>64*1024*1024{return Err("Sound settings exceed 64 MiB".into());}
        let result:Self=serde_json::from_str(source).map_err(|e|e.to_string())?;
        if result.version!=1 || result.effects.len()>8{return Err("Unsupported sound version or more than eight effects".into());}
        for plugin in std::iter::once(&result.instrument).chain(&result.effects){
            if plugin.path.is_empty() || plugin.path.len()>4096 || plugin.state.as_ref().is_some_and(|s|s.len()>16*1024*1024) || plugin.parameters.len()>4096{return Err("Plug-in configuration exceeds bounds".into());}
            let mut ids=HashSet::new();
            for p in &plugin.parameters{if !ids.insert(p.id) || !p.value.is_finite() || !(0.0..=1.0).contains(&p.value){return Err("Invalid or duplicate sound parameter".into());}}
        }
        Ok(result)
    }
}
#[derive(Serialize)]
pub(crate) struct Parameter {pub id:u32,pub steps:i32,pub flags:i32,pub title:String,pub units:String,pub value:f64,pub default_value:f64}
type Close=unsafe extern "C" fn(*mut c_void);
type Process=unsafe extern "C" fn(*mut c_void,i32,*const Event,i32,*const f32,*mut f32)->i32;
/// The plug-in interface a bundle is hosted through, told by the bundle's kind.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum PluginFormat {Vst3,Clap}
impl PluginFormat {
    pub fn of(path:&str)->Result<Self,String>{
        match Path::new(path).extension().and_then(|e|e.to_str()).map(str::to_ascii_lowercase).as_deref(){
            Some("vst3")=>Ok(Self::Vst3),Some("clap")=>Ok(Self::Clap),
            _=>Err(format!("{path}: choose a VST3 (.vst3) or CLAP (.clap) plug-in")),
        }
    }
}
/// The host library for a plug-in: the caller names the VST3 host library,
/// and the CLAP host library is the file beside it with `clap` in its name.
pub(crate) fn host_library(vst3_host:&str,format:PluginFormat)->Result<String,String>{
    if format==PluginFormat::Vst3{return Ok(vst3_host.to_owned());}
    let path=Path::new(vst3_host);
    let name=path.file_name().and_then(|n|n.to_str()).filter(|n|n.contains("melo_vst3_host")).ok_or("The host library's name does not contain melo_vst3_host, so the CLAP host beside it cannot be found")?;
    Ok(path.with_file_name(name.replace("melo_vst3_host","melo_clap_host")).to_string_lossy().into_owned())
}
pub(crate) struct Host {handle:*mut c_void,close:Close,process:Process,library:Library,pub path:String,pub format:PluginFormat}
impl Drop for Host{fn drop(&mut self){unsafe{(self.close)(self.handle)}}}
impl Host {
    unsafe fn symbol<T:Copy>(&self,name:&[u8])->Result<T,String>{Ok(*self.library.get::<T>(name).map_err(|e|e.to_string())?)}
    fn error(&self)->String{unsafe{self.symbol::<unsafe extern "C" fn()->*const c_char>(b"melo_host_error\0").map(|f|{let p=f();if p.is_null(){"VST3 host failed".into()}else{CStr::from_ptr(p).to_string_lossy().into_owned()}}).unwrap_or_else(|e|e)}}
    pub fn open(library:&str,setup:&PluginSetup,rate:i32,effect:bool)->Result<Self,String>{unsafe{
        let path=fs::canonicalize(&setup.path).map_err(|e|format!("{}: {e}",setup.path))?.to_str().ok_or("Plug-in path is not UTF-8")?.to_owned();
        let format=PluginFormat::of(&path)?;
        let library=host_library(library,format)?;
        let library=Library::new(&library).map_err(|e|format!("{library}: {e}"))?;
        let open=*library.get::<unsafe extern "C" fn(*const c_char,f64,i32)->*mut c_void>(b"melo_host_open\0").map_err(|e|e.to_string())?;
        let close=*library.get::<Close>(b"melo_host_close\0").map_err(|e|e.to_string())?;
        let process=*library.get::<Process>(b"melo_host_process\0").map_err(|e|e.to_string())?;
        let handle=open(CString::new(path.as_str()).map_err(|e|e.to_string())?.as_ptr(),rate as f64,256);
        let host=Self{handle,close,process,library,path,format};
        if handle.is_null(){return Err(host.error());}
        let channels=host.symbol::<unsafe extern "C" fn(*mut c_void)->i32>(b"melo_host_input_channels\0")?(handle);
        if effect && !(1..=2).contains(&channels){return Err("Choose an effect with a mono or stereo main audio input".into());}
        if let Some(state)=&setup.state{
            if host.symbol::<unsafe extern "C" fn(*mut c_void,*const u8,i32)->i32>(b"melo_host_restore\0")?(handle,state.as_ptr(),state.len() as i32)!=1{return Err(host.error());}
        }
        let parameters=host.parameters()?;
        for p in &setup.parameters{let info=parameters.iter().find(|info|info.id==p.id).ok_or("Saved sound names an unavailable plug-in parameter")?;
            if info.flags&2!=0{return Err(format!("{} is read-only",info.title));}
            if info.steps>0 && ((p.value*info.steps as f64).round()-p.value*info.steps as f64).abs()>1e-6{return Err(format!("{} requires a discrete value",info.title));}
        }
        // Saved control values are flushed without advancing the timeline.
        // With none saved there is nothing to flush and no call is made: an
        // empty zero-length call made Dexed 1.1.0 emit non-finite audio in
        // its next block in 9 of 24 loads on 2026-11-23, and never without it
        // in 40.
        let saved=parameter_events(setup);
        if !saved.is_empty(){host.process(0,&saved,None,&mut[])?;}
        Ok(host)
    }}
    pub fn parameters(&self)->Result<Vec<Parameter>,String>{unsafe{
        let count=self.symbol::<unsafe extern "C" fn(*mut c_void)->i32>(b"melo_host_parameter_count\0")?(self.handle);
        if !(0..=65536).contains(&count){return Err("Invalid plug-in parameter count".into());}
        let get=self.symbol::<unsafe extern "C" fn(*mut c_void,i32,*mut NativeParameter)->i32>(b"melo_host_parameter\0")?;
        let string=|s:&[u16]|String::from_utf16_lossy(&s[..s.iter().position(|c|*c==0).unwrap_or(s.len())]);
        let mut result=Vec::new();let mut ids=HashSet::new();
        for i in 0..count{let mut p=std::mem::zeroed::<NativeParameter>();if get(self.handle,i,&mut p)!=1{return Err(self.error());}if !ids.insert(p.id){return Err("Duplicate plug-in parameter identifier".into());}
            result.push(Parameter{id:p.id,steps:p.steps,flags:p.flags,title:string(&p.title),units:string(&p.units),value:p.value,default_value:p.default_value});}
        Ok(result)
    }}
    pub fn expression(&self,id:i32)->Result<bool,String>{unsafe{let result=self.symbol::<unsafe extern "C" fn(*mut c_void,i32)->i32>(b"melo_host_has_expression\0")?(self.handle,id);if result<0{Err(self.error())}else{Ok(result==1)}}}
    /// Time for what plug-ins defer to the application's main message loop.
    pub fn idle(&self,milliseconds:i32)->Result<(),String>{unsafe{self.symbol::<unsafe extern "C" fn(i32)>(b"melo_host_idle\0")?(milliseconds);Ok(())}}
    /// The forms in which the plug-in takes notes: bit 0 its format's note events, bit 1 MIDI bytes.
    pub fn note_dialects(&self)->Result<i32,String>{unsafe{let result=self.symbol::<unsafe extern "C" fn(*mut c_void)->i32>(b"melo_host_note_dialects\0")?(self.handle);if result<0{Err(self.error())}else{Ok(result)}}}
    /// Whether the plug-in maps a parameter to a MIDI controller on a channel (VST3 `IMidiMapping`; a CLAP plug-in maps none).
    pub fn maps_midi(&self,channel:i32,controller:i32)->Result<bool,String>{unsafe{let mut id=0_u32;let result=self.symbol::<unsafe extern "C" fn(*mut c_void,i32,i32,*mut u32)->i32>(b"melo_host_midi_parameter\0")?(self.handle,channel,controller,&mut id);if result<0{Err(self.error())}else{Ok(result==1)}}}
    /// The name and version the plug-in states for itself.
    pub fn identity(&self)->Result<(String,String),String>{unsafe{
        let get=self.symbol::<unsafe extern "C" fn(*mut c_void,*mut c_char,i32,*mut c_char,i32)->i32>(b"melo_host_identity\0")?;
        let(mut name,mut version)=([0 as c_char;256],[0 as c_char;64]);
        if get(self.handle,name.as_mut_ptr(),name.len() as i32,version.as_mut_ptr(),version.len() as i32)!=1{return Err(self.error());}
        Ok((CStr::from_ptr(name.as_ptr()).to_string_lossy().into_owned(),CStr::from_ptr(version.as_ptr()).to_string_lossy().into_owned()))
    }}
    pub fn latency(&self)->Result<i32,String>{unsafe{let latency=self.symbol::<unsafe extern "C" fn(*mut c_void)->i32>(b"melo_host_latency\0")?(self.handle);if !(0..=3840000).contains(&latency){Err("Plug-in latency exceeds preparation bounds".into())}else{Ok(latency)}}}
    pub fn state(&self)->Result<Option<Vec<u8>>,String>{unsafe{
        let get=self.symbol::<unsafe extern "C" fn(*mut c_void,*mut u8,i32)->i32>(b"melo_host_state\0")?;
        let size=get(self.handle,ptr::null_mut(),0);if size<0{return Ok(None)}if size>16*1024*1024{return Err("Plug-in state exceeds bounds".into())}
        let mut state=vec![0;size as usize];if get(self.handle,state.as_mut_ptr(),size)!=size{return Err(self.error())}Ok(Some(state))
    }}
    /// Whether this process could register as MTS-ESP master now (MTS-ESP is ODDSound's shared tuning table, which a master program sets and client synthesizers read): ODDSound's library is installed and no master is registered.
    pub fn mts_master_available(&self)->Result<bool,String>{unsafe{Ok(self.symbol::<unsafe extern "C" fn()->i32>(b"melo_host_mts_master_available\0")?()==1)}}
    /// Registers this process as MTS-ESP master with every table at 12-TET and a table for each of the first `channels` MIDI channels. The master is deregistered when the returned value is dropped.
    pub fn mts_master_register(&self,channels:i32)->Result<MtsMaster<'_>,String>{unsafe{
        let deregister=self.symbol::<unsafe extern "C" fn()>(b"melo_host_mts_master_deregister\0")?;
        if self.symbol::<unsafe extern "C" fn(i32)->i32>(b"melo_host_mts_master_register\0")?(channels)!=1{return Err(self.error());}
        Ok(MtsMaster{deregister,_host:self})
    }}
    pub fn process(&self,frames:usize,events:&[Event],input:Option<&[f32]>,output:&mut[f32])->Result<(),String>{
        if frames>256 || events.len()>4096 || output.len()<frames*2 || input.is_some_and(|s|s.len()<frames*2){return Err("Invalid host block".into())}
        if unsafe{(self.process)(self.handle,frames as i32,events.as_ptr(),events.len() as i32,input.map_or(ptr::null(),|s|s.as_ptr()),output.as_mut_ptr())}!=1{Err(self.error())}else{Ok(())}
    }
}
/// This process as MTS-ESP master, for as long as the value lives.
pub(crate) struct MtsMaster<'a> {deregister:unsafe extern "C" fn(),_host:&'a Host}
impl Drop for MtsMaster<'_>{fn drop(&mut self){unsafe{(self.deregister)()}}}
pub(crate) fn parameter_events(setup:&PluginSetup)->Vec<Event>{setup.parameters.iter().map(|p|Event{kind:4,pitch_or_type:p.id as i32,value:p.value,..Event::default()}).collect()}
fn inspect(library:&str,source:&str,effect:bool)->Result<String,String>{
    let setup=SoundSetup::parse(source)?;let config=&setup.instrument;
    let host=Host::open(library,config,48000,effect)?;
    // Opening flushes control changes without advancing the sample timeline.
    let mut configured=config.clone();configured.path=host.path.clone();configured.state=host.state()?;
    Ok(serde_json::json!({"plugin":configured,"parameters":host.parameters()?,"latency_frames":host.latency()?,"name":Path::new(&host.path).file_name().and_then(|s|s.to_str()).unwrap_or("Plug-in")}).to_string())
}
fn snapshot(library:&str,source:&str)->Result<String,String>{
    let mut setup=SoundSetup::parse(source)?;
    let mut total_state=0usize;
    for (index,config) in std::iter::once(&mut setup.instrument).chain(setup.effects.iter_mut()).enumerate(){
        let host=Host::open(library,config,48000,index>0)?;config.path=host.path.clone();config.state=host.state()?;
        total_state+=config.state.as_ref().map_or(0,Vec::len);if total_state>16*1024*1024{return Err("Combined plug-in state exceeds 16 MiB".into());}
        if config.state.is_none(){
            config.parameters=host.parameters()?.into_iter().filter(|p|p.flags&2==0).map(|p|ParameterValue{id:p.id,value:p.value}).collect();
            if config.parameters.len()>4096{return Err("This plug-in has no saved state and too many controls to save".into());}
        }
    }
    let result=serde_json::to_string(&setup).map_err(|e|e.to_string())?;SoundSetup::parse(&result)?;Ok(result)
}
#[no_mangle] pub unsafe extern "C" fn melo_output_snapshot_sound(library:*const c_char,source:*const c_char)->*mut c_char{
    let result=(||{if library.is_null() || source.is_null(){return Err("Missing sound snapshot argument".into())}snapshot(CStr::from_ptr(library).to_str().map_err(|e|e.to_string())?,CStr::from_ptr(source).to_str().map_err(|e|e.to_string())?)})();
    match result{Ok(s)=>CString::new(s).unwrap().into_raw(),Err(e)=>{crate::error::report(e);ptr::null_mut()}}
}
#[no_mangle] pub unsafe extern "C" fn melo_output_inspect_sound(library:*const c_char,source:*const c_char,effect:i32)->*mut c_char{
    let result=(||{if library.is_null() || source.is_null(){return Err("Missing sound inspection argument".into())}inspect(CStr::from_ptr(library).to_str().map_err(|e|e.to_string())?,CStr::from_ptr(source).to_str().map_err(|e|e.to_string())?,effect!=0)})();
    match result{Ok(s)=>CString::new(s).unwrap().into_raw(),Err(e)=>{crate::error::report(e);ptr::null_mut()}}
}

#[cfg(test)]mod tests {
    use super::*;
    #[test]fn sound_settings_reject_ambiguous_and_unbounded_control_requests(){
        let base=serde_json::json!({"version":1,"instrument":{"path":"/test.vst3","parameters":[{"id":2,"value":0.5}]},"effects":[]});
        assert!(SoundSetup::parse(&base.to_string()).is_ok());
        let mut duplicate=base.clone();duplicate["instrument"]["parameters"].as_array_mut().unwrap().push(serde_json::json!({"id":2,"value":0.8}));assert!(SoundSetup::parse(&duplicate.to_string()).is_err());
        let mut range=base.clone();range["instrument"]["parameters"][0]["value"]=serde_json::json!(1.1);assert!(SoundSetup::parse(&range.to_string()).is_err());
        let mut chain=base.clone();chain["effects"]=serde_json::json!(vec![base["instrument"].clone();9]);assert!(SoundSetup::parse(&chain.to_string()).is_err());
        let mut unknown=base;unknown["ignored_setting"]=serde_json::json!(true);assert!(SoundSetup::parse(&unknown.to_string()).is_err());
    }
}
