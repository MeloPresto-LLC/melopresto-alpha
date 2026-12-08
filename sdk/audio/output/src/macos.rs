// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Apple Audio Queue adapter, entirely Rust. The OS supplies sample/host pairs
//! and discontinuity detection. Only this module imports Mac framework types.
use crate::ring::Ring;
use crate::transport::{Gate,Span,SpanRing};
use melo_audio_contracts::transport::SourceTransition;
use coreaudio_sys::*;
use std::{ffi::{c_char,c_void,CStr}, fs::File, io::Read, ptr, sync::{Arc,atomic::{AtomicBool,AtomicI32,AtomicU64,Ordering}}, thread::{self,JoinHandle}, time::Duration};
use mach2::mach_time::{mach_absolute_time,mach_timebase_info,mach_timebase_info_data_t};
#[link(name="CoreFoundation",kind="framework")]
extern "C" {}

use crate::error::report;
fn check(status:i32,operation:&str)->Result<(),String>{if status==0 {Ok(())}else{Err(format!("{operation}: Core Audio status {status}"))}}
fn timebase()->mach_timebase_info_data_t {let mut value=mach_timebase_info_data_t::default();unsafe{mach_timebase_info(&mut value)};value}
fn ns(ticks:u64)->u64 {let base=timebase();(ticks as u128*base.numer as u128/base.denom as u128) as u64}
fn ticks(nanos:u64)->u64 {let base=timebase();(nanos as u128*base.denom as u128/base.numer as u128) as u64}
#[no_mangle] pub extern "C" fn melo_output_now_ns()->u64 {ns(unsafe{mach_absolute_time()})}

unsafe fn property<T:Copy>(object:AudioObjectID,selector:u32,scope:u32)->Result<T,String> {
    let address=AudioObjectPropertyAddress{mSelector:selector,mScope:scope,mElement:kAudioObjectPropertyElementMain};
    let mut value=std::mem::MaybeUninit::<T>::uninit();let mut size=std::mem::size_of::<T>() as u32;
    check(AudioObjectGetPropertyData(object,&address,0,ptr::null(),&mut size,value.as_mut_ptr().cast()),"Read output route")?;
    if size!=std::mem::size_of::<T>() as u32 {return Err("Audio route property has an unexpected size".into());}
    Ok(value.assume_init())
}
fn default_route()->Result<serde_json::Value,String> {
    unsafe {
        let device:u32=property(kAudioObjectSystemObject,kAudioHardwarePropertyDefaultOutputDevice,kAudioObjectPropertyScopeGlobal)?;
        if device==kAudioObjectUnknown{return Err("No default audio output is available".into());}
        let uid:CFStringRef=property(device,kAudioDevicePropertyDeviceUID,kAudioObjectPropertyScopeGlobal)?;
        if uid.is_null(){return Err("Audio output has no persistent identifier".into());}
        let mut text=[0i8;4096];let success=CFStringGetCString(uid,text.as_mut_ptr(),text.len() as _,kCFStringEncodingUTF8);
        CFRelease(uid.cast());
        if success==0{return Err("Audio output identifier could not be read".into());}
        let uid=CStr::from_ptr(text.as_ptr()).to_str().map_err(|e|e.to_string())?;
        let rate:f64=property(device,kAudioDevicePropertyNominalSampleRate,kAudioObjectPropertyScopeGlobal)?;
        let buffer:u32=property(device,kAudioDevicePropertyBufferFrameSize,kAudioObjectPropertyScopeGlobal)?;
        let latency:u32=property(device,kAudioDevicePropertyLatency,kAudioObjectPropertyScopeOutput)?;
        let safety:u32=property(device,kAudioDevicePropertySafetyOffset,kAudioObjectPropertyScopeOutput)?;
        if !rate.is_finite() || !(8000.0..=384000.0).contains(&rate) || buffer==0{return Err("Audio output configuration is unavailable".into());}
        Ok(serde_json::json!({"uid":uid,"sample_rate":rate,"buffer_frames":buffer,"latency_frames":latency,"safety_frames":safety,"queue_buffer_frames":512,"queue_buffer_count":4}))
    }
}

struct Context {count_in:Box<[f32]>,count_in_end:AtomicU64,ring:Ring,gate:Gate,spans:SpanRing,queued_frame:AtomicU64,eof:AtomicBool,stop:AtomicBool,error:AtomicI32}
pub struct Device {queue:AudioQueueRef,timeline:AudioQueueTimelineRef,context:Arc<Context>,worker:Option<JoinHandle<()>>,rate:u32,started:bool,last_span:Option<Span>,last_transition:Option<SourceTransition>,transitions:Vec<SourceTransition>,pause_requested:bool,frozen:Option<Span>,route:serde_json::Value,last_route_check:u64}

unsafe extern "C" fn refill(user:*mut c_void,queue:AudioQueueRef,buffer:AudioQueueBufferRef){
    // AudioQueueDispose waits for outstanding callbacks before Arc is released.
    let context=&*(user as *const Context);
    if context.stop.load(Ordering::Acquire){return;}
    let output=std::slice::from_raw_parts_mut((*buffer).mAudioData as *mut f32,(*buffer).mAudioDataBytesCapacity as usize/4);
    // Observe EOF before pop, so the producer's final publication cannot turn
    // an earlier empty read into a false end-of-file.
    let eof=context.eof.load(Ordering::Acquire);
    let device_frame=context.queued_frame.load(Ordering::Relaxed);
    let frames=output.len() as u64/2;
    let (source,leading,played)=context.gate.consume_at(device_frame,frames);
    let begin=leading as usize*2;
    output[..begin].fill(0.);
    crate::transport::count_in(&mut output[..begin],device_frame,context.count_in_end.load(Ordering::Acquire),&context.count_in);
    let count=context.ring.pop(&mut output[begin..begin+played as usize*2]);output[begin+count..].fill(0.);
    if count<played as usize*2 && !eof {context.error.compare_exchange(0,-1,Ordering::AcqRel,Ordering::Relaxed).ok();}
    (*buffer).mAudioDataByteSize=(*buffer).mAudioDataBytesCapacity;
    let mut actual:AudioTimeStamp=std::mem::zeroed();
    let status=AudioQueueEnqueueBufferWithParameters(queue,buffer,0,ptr::null(),0,0,0,ptr::null(),ptr::null(),&mut actual);
    if status!=0 {context.error.compare_exchange(0,status,Ordering::AcqRel,Ordering::Relaxed).ok();}
    else if actual.mFlags&kAudioTimeStampSampleTimeValid==0 || !actual.mSampleTime.is_finite() || actual.mSampleTime<0. || actual.mSampleTime.fract()!=0. {context.error.compare_exchange(0,-5,Ordering::AcqRel,Ordering::Relaxed).ok();}
    else if actual.mSampleTime as u64!=device_frame {context.error.compare_exchange(0,-7,Ordering::AcqRel,Ordering::Relaxed).ok();}
    else if !context.spans.push(Span{device_frame,source_frame:source,leading_frames:leading,played_frames:played,buffer_frames:frames}) {context.error.compare_exchange(0,-6,Ordering::AcqRel,Ordering::Relaxed).ok();}
    context.queued_frame.store(device_frame+frames,Ordering::Release);
}

impl Device {
    fn open(path:&str,rate:u32,peak:f32,gates:Vec<u64>,count_in_frames:u64)->Result<Self,String>{
        let route=default_route()?;
        if !(8000..=384000).contains(&rate)||!peak.is_finite()||peak<0. {return Err("Invalid audio format or gain".into());}
        let mut file=File::open(path).map_err(|e|e.to_string())?;
        let bytes=file.metadata().map_err(|e|e.to_string())?.len();
        if bytes==0||bytes%8!=0||bytes>rate as u64*86410*8{return Err("Invalid stereo float audio file size".into());}
        if gates.last().is_some_and(|frame|*frame>=bytes/8){return Err("Audio wait lies outside its prepared source".into());}
        if count_in_frames>=bytes/8 || count_in_frames>4_194_304{return Err("Count-in exceeds its source or prepared memory bound".into());}
        let gain=if peak>0.95{0.95/peak}else{1.};
        let mut count_in_raw=vec![0u8;count_in_frames as usize*8];
        File::open(path).and_then(|mut input|input.read_exact(&mut count_in_raw)).map_err(|e|e.to_string())?;
        let count_in=count_in_raw.chunks_exact(4).map(|bytes|f32::from_le_bytes(bytes.try_into().unwrap())*gain).collect::<Vec<_>>().into_boxed_slice();
        if count_in.iter().any(|sample|!sample.is_finite()){return Err("Count-in contains non-finite samples".into());}
        drop(count_in_raw);
        let context=Arc::new(Context{count_in,count_in_end:AtomicU64::new(0),ring:Ring::new(1<<18),gate:Gate::new(gates)?,spans:SpanRing::new(8192),queued_frame:AtomicU64::new(0),eof:AtomicBool::new(false),stop:AtomicBool::new(false),error:AtomicI32::new(0)});
        let producer=context.clone();let gain=if peak>0.95{0.95/peak}else{1.};
        let worker=thread::Builder::new().name("MeloPresto audio reader".into()).spawn(move||{
            let mut raw=[0u8;8192];let mut samples=[0f32;2048];let mut remaining=bytes;
            while remaining>0 && !producer.stop.load(Ordering::Acquire){
                let count=remaining.min(raw.len() as u64) as usize;
                if producer.ring.free()<count/4{thread::sleep(Duration::from_millis(1));continue;}
                if file.read_exact(&mut raw[..count]).is_err(){producer.error.store(-2,Ordering::Release);break;}
                for(i,chunk)in raw[..count].chunks_exact(4).enumerate(){let value=f32::from_le_bytes(chunk.try_into().unwrap());if !value.is_finite(){producer.error.store(-3,Ordering::Release);return;}samples[i]=value*gain;}
                if !producer.ring.push(&samples[..count/4]){producer.error.store(-4,Ordering::Release);break;}
                remaining-=count as u64;
            }
            producer.eof.store(true,Ordering::Release);
        }).map_err(|e|e.to_string())?;
        let mut result=Self{queue:ptr::null_mut(),timeline:ptr::null_mut(),context,worker:Some(worker),rate,started:false,last_span:None,last_transition:None,transitions:Vec::new(),pause_requested:false,frozen:None,route,last_route_check:0};
        // All file I/O and buffering complete before the session advertises READY.
        while result.context.ring.available()<(bytes/4).min(1<<17) as usize && result.context.error.load(Ordering::Acquire)==0 {thread::sleep(Duration::from_millis(1));}
        result.health()?;
        let format=AudioStreamBasicDescription{mSampleRate:rate as f64,mFormatID:kAudioFormatLinearPCM,mFormatFlags:kAudioFormatFlagIsFloat|kAudioFormatFlagIsPacked,mBytesPerPacket:8,mFramesPerPacket:1,mBytesPerFrame:8,mChannelsPerFrame:2,mBitsPerChannel:32,mReserved:0};
        unsafe {
            check(AudioQueueNewOutput(&format,Some(refill),Arc::as_ptr(&result.context) as *mut c_void,ptr::null_mut(),ptr::null(),0,&mut result.queue),"Open audio output")?;
            // Pin this queue to the route represented by its calibration receipt.
            // A default-route change requires preparation again, never silent reuse.
            let name=std::ffi::CString::new(result.route["uid"].as_str().unwrap()).map_err(|e|e.to_string())?;
            let uid=CFStringCreateWithCString(ptr::null(),name.as_ptr(),kCFStringEncodingUTF8);
            if uid.is_null(){return Err("Cannot retain output route identifier".into());}
            let status=AudioQueueSetProperty(result.queue,kAudioQueueProperty_CurrentDevice,(&uid as *const CFStringRef).cast(),std::mem::size_of::<CFStringRef>() as u32);
            CFRelease(uid.cast());check(status,"Select calibrated audio output")?;
            check(AudioQueueCreateTimeline(result.queue,&mut result.timeline),"Create audio timeline")?;
            for _ in 0..4 {let mut buffer=ptr::null_mut();check(AudioQueueAllocateBuffer(result.queue,512*8,&mut buffer),"Allocate audio buffer")?;refill(Arc::as_ptr(&result.context) as *mut c_void,result.queue,buffer);}
            result.health()?;
            check(AudioQueuePrime(result.queue,0,ptr::null_mut()),"Prime audio output")?;
        }
        result.check_route()?;Ok(result)
    }
    fn check_route(&mut self)->Result<(),String>{
        if default_route()?!=self.route{return Err("Audio route changed; prepare and calibrate the new setup".into());}
        self.last_route_check=melo_output_now_ns();Ok(())
    }
    fn health(&self)->Result<(),String>{match self.context.error.load(Ordering::Acquire){0=>Ok(()),-1=>Err("Audio output underrun".into()),-2=>Err("Audio source read failed".into()),-3=>Err("Audio source contains non-finite samples".into()),-5=>Err("Audio queue supplied no exact buffer sample position".into()),-6=>Err("Audio timeline consumer fell behind its bounded queue".into()),status=>Err(format!("Audio output failed ({status})"))}}
    fn collect_spans(&mut self)->Result<(),String> {
        self.health()?;
        while let Some(span)=self.context.spans.pop() {
            if self.pause_requested && self.frozen.is_none() && span.leading_frames==span.buffer_frames {self.frozen=Some(span);}
            if let Some(previous)=self.last_span {
                if span.device_frame!=previous.device_frame+previous.buffer_frames || span.source_frame!=previous.source_frame+previous.played_frames {return Err("Audio queue buffer timeline is discontinuous".into());}
            }
            let running=span.leading_frames==0 && span.played_frames>0;
            self.push_transition(SourceTransition{device_frame:span.device_frame as i64,source_frame:span.source_frame as i64,running});
            if span.leading_frames>0 && span.played_frames>0 {self.push_transition(SourceTransition{device_frame:(span.device_frame+span.leading_frames) as i64,source_frame:span.source_frame as i64,running:true});}
            if span.played_frames>0 && span.leading_frames+span.played_frames<span.buffer_frames {
                self.push_transition(SourceTransition{device_frame:(span.device_frame+span.leading_frames+span.played_frames) as i64,source_frame:(span.source_frame+span.played_frames) as i64,running:false});
            }
            self.last_span=Some(span);
        }
        Ok(())
    }
    fn push_transition(&mut self,point:SourceTransition){if self.last_transition.is_none_or(|last|last.running!=point.running){self.transitions.push(point);self.last_transition=Some(point);}}
    fn pause(&mut self,limit:u64)->Result<(),String>{self.collect_spans()?;if !self.started{return Err("Audio has not started".into());}self.frozen=None;self.pause_requested=true;self.context.count_in_end.store(0,Ordering::Release);self.context.gate.pause_before(limit);Ok(())}
    fn resume(&mut self,at:u64)->Result<u64,String>{
        if !self.started || at<melo_output_now_ns()+100_000_000{return Err("Audio resume needs a prepared future count-in".into());}
        let (host,frame)=self.clock()?;
        if frame<0 || at<=host{return Err("Audio resume precedes its device clock".into());}
        let target=frame as u64+((u128::from(at-host)*u128::from(self.rate)).div_ceil(1_000_000_000)) as u64;
        if target<=self.context.queued_frame.load(Ordering::Acquire){return Err("Audio resume is already queued".into());}
        if self.frozen.is_none(){return Err("Manual pause has not reached an audio buffer".into());}
        let count_frames=self.context.count_in.len() as u64/2;
        if target.saturating_sub(count_frames)<=self.context.queued_frame.load(Ordering::Acquire){return Err("Resume count-in is already queued".into());}
        self.context.gate.resume_at(target)?;self.context.count_in_end.store(target,Ordering::Release);self.pause_requested=false;Ok(target)
    }
    fn take_transitions(&mut self)->Result<Vec<SourceTransition>,String>{self.collect_spans()?;Ok(std::mem::take(&mut self.transitions))}
    fn start(&mut self,at:u64)->Result<(),String>{
        self.check_route()?;
        if self.started||at<=melo_output_now_ns(){return Err("Audio start must be a future time on a prepared device".into());}
        let mut stamp:AudioTimeStamp=unsafe{std::mem::zeroed()};stamp.mHostTime=ticks(at);stamp.mFlags=kAudioTimeStampHostTimeValid;
        unsafe{check(AudioQueueStart(self.queue,&stamp),"Start audio output")?;}
        self.started=true;Ok(())
    }
    fn clock(&mut self)->Result<(u64,i64),String>{
        if melo_output_now_ns().saturating_sub(self.last_route_check)>=100_000_000{self.check_route()?;}
        self.collect_spans()?;
        let mut stamp:AudioTimeStamp=unsafe{std::mem::zeroed()};let mut discontinuity=0;
        unsafe{check(AudioQueueGetCurrentTime(self.queue,self.timeline,&mut stamp,&mut discontinuity),"Read audio clock")?;}
        if discontinuity!=0{return Err("Audio device reported a timeline discontinuity".into());}
        if stamp.mFlags&(kAudioTimeStampHostTimeValid|kAudioTimeStampSampleTimeValid)!=(kAudioTimeStampHostTimeValid|kAudioTimeStampSampleTimeValid)||!stamp.mSampleTime.is_finite(){return Err("Audio device has no valid sample/host clock pair".into());}
        Ok((ns(stamp.mHostTime),stamp.mSampleTime.floor() as i64))
    }
}
impl Drop for Device {fn drop(&mut self){self.context.stop.store(true,Ordering::Release);if !self.queue.is_null(){unsafe{AudioQueueDispose(self.queue,1);}}if let Some(worker)=self.worker.take(){let _=worker.join();}}}

/// Callers serialize operations and close each returned handle exactly once.
#[no_mangle] pub unsafe extern "C" fn melo_output_open(path:*const c_char,rate:u32,peak:f32,gates:*const c_char,count_in_frames:u64)->*mut Device {
    if path.is_null()||gates.is_null(){report("Missing audio source or wait configuration");return ptr::null_mut();}
    let result=(||{let frames=serde_json::from_slice(CStr::from_ptr(gates).to_bytes()).map_err(|e|e.to_string())?;Device::open(CStr::from_ptr(path).to_str().map_err(|e|e.to_string())?,rate,peak,frames,count_in_frames)})();
    match result{Ok(device)=>Box::into_raw(Box::new(device)),Err(error)=>{report(error);ptr::null_mut()}}
}
#[no_mangle] pub unsafe extern "C" fn melo_output_start(device:*mut Device,at:u64)->i32 {match device.as_mut().ok_or("Missing audio output".to_string()).and_then(|d|d.start(at)){Ok(())=>1,Err(error)=>{report(error);0}}}
#[no_mangle] pub unsafe extern "C" fn melo_output_clock(device:*mut Device,host:*mut u64,frame:*mut i64)->i32 {
    if host.is_null()||frame.is_null(){report("Missing clock destination");return 0;}
    match device.as_mut().ok_or("Missing audio output".to_string()).and_then(Device::clock){Ok((h,f))=>{*host=h;*frame=f;1},Err(error)=>{report(error);0}}
}
#[no_mangle] pub unsafe extern "C" fn melo_output_release_gate(device:*mut Device,index:u32)->i32 {
    match device.as_ref().ok_or("Missing audio output".to_string()).and_then(|d|d.context.gate.release(index as usize)){Ok(())=>1,Err(error)=>{report(error);0}}
}
#[no_mangle] pub unsafe extern "C" fn melo_output_pause(device:*mut Device,limit:u64)->i32 {
    match device.as_mut().ok_or("Missing audio output".to_string()).and_then(|d|d.pause(limit)){Ok(())=>1,Err(error)=>{report(error);0}}
}
#[no_mangle] pub unsafe extern "C" fn melo_output_frozen(device:*mut Device)->*mut c_char {
    let result=device.as_mut().ok_or("Missing audio output".to_string()).and_then(|d|{d.collect_spans()?;Ok(d.frozen.map(|span|serde_json::json!({"device_frame":span.device_frame,"source_frame":span.source_frame})).unwrap_or(serde_json::Value::Null).to_string())});
    match result{Ok(value)=>std::ffi::CString::new(value).unwrap().into_raw(),Err(error)=>{report(error);ptr::null_mut()}}
}
#[no_mangle] pub unsafe extern "C" fn melo_output_resume(device:*mut Device,at:u64)->i64 {
    match device.as_mut().ok_or("Missing audio output".to_string()).and_then(|d|d.resume(at)){Ok(frame)=>frame as i64,Err(error)=>{report(error);-1}}
}
#[no_mangle] pub unsafe extern "C" fn melo_output_take_transitions(device:*mut Device)->*mut c_char {
    match device.as_mut().ok_or("Missing audio output".to_string()).and_then(Device::take_transitions).and_then(|points|serde_json::to_string(&points).map_err(|e|e.to_string())){Ok(value)=>std::ffi::CString::new(value).unwrap().into_raw(),Err(error)=>{report(error);ptr::null_mut()}}
}
#[no_mangle] pub unsafe extern "C" fn melo_output_close(device:*mut Device){if !device.is_null(){drop(Box::from_raw(device));}}

#[no_mangle] pub unsafe extern "C" fn melo_output_route(device:*mut Device)->*mut c_char {
    let result=device.as_mut().ok_or("Missing audio output".to_string()).and_then(|d|{d.check_route()?;Ok(d.route.to_string())});
    match result{Ok(value)=>std::ffi::CString::new(value).unwrap().into_raw(),Err(error)=>{report(error);ptr::null_mut()}}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    #[ignore = "requires a live Mac output device"]
    fn calibration_route_reports_actual_output_configuration() {
        let route=default_route().unwrap();
        assert!(!route["uid"].as_str().unwrap().is_empty());
        assert!(route["sample_rate"].as_f64().unwrap()>=8000.);
        assert!(route["buffer_frames"].as_u64().unwrap()>0);
        println!("actual Rust Core Audio route: {route}");
    }

    #[test]
    #[ignore = "requires a live Mac output device"]
    fn changed_route_receipt_prevents_a_prepared_device_from_starting() {
        let path=std::env::temp_dir().join(format!("melo-route-{}.f32",melo_output_now_ns()));
        struct Temporary(std::path::PathBuf);
        impl Drop for Temporary {fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
        let _temporary=Temporary(path.clone());std::fs::write(&path,vec![0u8;48000*8]).unwrap();
        let mut device=Device::open(path.to_str().unwrap(),48000,0.,vec![],0).unwrap();
        device.check_route().unwrap();
        // Fault injection changes only the saved expectation, never the user's
        // system output. Exercise the actual pre-start route comparison.
        device.route["uid"]=serde_json::json!("disconnected-previous-device");
        assert!(device.start(melo_output_now_ns()+500000000).unwrap_err().contains("Audio route changed"));
        assert!(!device.started);
    }

    #[test]
    #[ignore = "requires a live Mac audio device; run explicitly for transport acceptance"]
    fn manual_pause_resumes_at_the_scheduled_frame_on_a_continuous_clock() {
        let path=std::env::temp_dir().join(format!("melo-manual-pause-{}-{}.f32",std::process::id(),melo_output_now_ns()));
        struct Temporary(std::path::PathBuf);
        impl Drop for Temporary {fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
        let _temporary=Temporary(path.clone());
        let mut file=std::io::BufWriter::new(File::create(&path).unwrap());
        for frame in 0..480000 {
            let sample=(0.03*(std::f64::consts::TAU*440.*frame as f64/48000.).sin()) as f32;
            file.write_all(&sample.to_le_bytes()).unwrap();file.write_all(&sample.to_le_bytes()).unwrap();
        }
        file.flush().unwrap();drop(file);
        let mut device=Device::open(path.to_str().unwrap(),48000,0.03,vec![],4800).unwrap();
        let start=melo_output_now_ns()+100_000_000;device.start(start).unwrap();
        thread::sleep(Duration::from_millis(250));
        let mut points=device.take_transitions().unwrap();
        let mut last=device.clock().unwrap();
        let deadline=melo_output_now_ns()+5_000_000_000;
        for cycle in 0..3 {
            device.pause(u64::MAX).unwrap();
            let paused_index=points.len();
            loop {
                assert!(melo_output_now_ns()<deadline,"Manual pause did not reach output");
                let sample=device.clock().unwrap();points.extend(device.take_transitions().unwrap());
                assert!(sample.0>=last.0 && sample.1>=last.1);last=sample;
                if points.len()>paused_index && sample.1>=points[paused_index].device_frame+1024 {break;}
                thread::sleep(Duration::from_millis(5));
            }
            let paused=points[paused_index];assert!(!paused.running);
            assert_eq!(melo_audio_contracts::transport::source_position(&points,last.1.into(),1).unwrap(),i128::from(paused.source_frame));
            let at=melo_output_now_ns()+250_000_000;
            let resume=device.resume(at).unwrap();
            assert!(device.resume(at).is_err(),"Duplicate resume must be rejected");
            loop {
                assert!(melo_output_now_ns()<deadline,"Manual resume did not reach output");
                let sample=device.clock().unwrap();points.extend(device.take_transitions().unwrap());
                assert!(sample.0>=last.0 && sample.1>=last.1);
                let host_delta=sample.0-last.0;let audio_delta=(sample.1-last.1) as u64*1_000_000_000/48000;
                assert!(host_delta.abs_diff(audio_delta)<=5_000_000);last=sample;
                melo_audio_contracts::transport::validate(&points).unwrap();
                if sample.1>=resume as i64+1024 {break;}
                thread::sleep(Duration::from_millis(5));
            }
            let resumed=points[paused_index+1];assert!(resumed.running);
            assert_eq!(resumed.device_frame,resume as i64);assert_eq!(resumed.source_frame,paused.source_frame);
            println!("cycle {cycle}: paused={paused:?}; scheduled host={at}, exact resumed={resumed:?}");
        }
    }

    #[test]
    #[ignore = "requires a live Mac audio device; run explicitly for transport acceptance"]
    fn source_wait_preserves_device_clock_and_resumes_exact_source_frame() {
        let path=std::env::temp_dir().join(format!("melo-source-wait-{}-{}.f32",std::process::id(),melo_output_now_ns()));
        struct Temporary(std::path::PathBuf);
        impl Drop for Temporary {fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
        let _temporary=Temporary(path.clone());
        let mut file=std::io::BufWriter::new(File::create(&path).unwrap());
        for frame in 0..240000 {
            let sample=(0.03*(std::f64::consts::TAU*440.*frame as f64/48000.).sin()) as f32;
            file.write_all(&sample.to_le_bytes()).unwrap();file.write_all(&sample.to_le_bytes()).unwrap();
        }
        file.flush().unwrap();drop(file);
        let mut device=Device::open(path.to_str().unwrap(),48000,0.03,vec![24000],0).unwrap();
        let start=melo_output_now_ns()+100_000_000;device.start(start).unwrap();
        thread::sleep(Duration::from_millis(150));
        let mut points=Vec::new();let mut previous=None;let mut paused_at=None;let mut released=false;let mut samples=0;
        let deadline=melo_output_now_ns()+3_000_000_000;
        loop {
            assert!(melo_output_now_ns()<deadline,"Source did not wait and resume within the acceptance deadline");
            let sample=device.clock().unwrap();points.extend(device.take_transitions().unwrap());
            if let Some((host,frame))=previous {
                assert!(sample.0>host && sample.1>frame,"Device clock must keep running while the source waits");
                let host_delta=sample.0-host;let audio_delta=(sample.1-frame) as u64*1_000_000_000/48000;
                assert!(host_delta.abs_diff(audio_delta)<=5_000_000,"Device clock exceeded the continuity budget");
            }
            previous=Some(sample);samples+=1;
            melo_audio_contracts::transport::validate(&points).unwrap();
            let source=melo_audio_contracts::transport::source_position(&points,i128::from(sample.1),1).unwrap();
            if points.len()>=2 && sample.1>=points[1].device_frame+1024 && !released {
                assert_eq!(source,24000,"No source samples may be consumed during the wait");
                let at=*paused_at.get_or_insert(sample.0);
                if sample.0-at>=200_000_000 {device.context.gate.release(0).unwrap();released=true;}
            }
            if released && points.len()==3 && sample.1>=points[2].device_frame+1024 {
                assert_eq!(points[1].source_frame,24000);assert_eq!(points[2].source_frame,24000);
                assert!(source>24000);assert!(points[2].device_frame-points[1].device_frame>=9600);
                println!("verified {samples} continuous hardware clock samples; source transitions={points:?}");break;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
}
