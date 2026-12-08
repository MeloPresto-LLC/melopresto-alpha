// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Source consumption gates. The hardware clock continues through inserted
//! silence; only the source cursor stops. The audio callback never allocates.
use std::sync::atomic::{AtomicU64,AtomicUsize,Ordering};

pub(crate) struct Gate {
    frames:Vec<u64>,released:AtomicUsize,source:AtomicU64,resume:AtomicU64,pause_limit:AtomicU64,
}
const RUNNING:u64=u64::MAX;
const PAUSED:u64=u64::MAX-1;
/// Copy the already rendered count-in into inserted silence. Source audio is
/// untouched, and the callback performs no file access or allocation.
pub(crate) fn count_in(output:&mut [f32],device_frame:u64,end:u64,samples:&[f32]) {
    let frames=(samples.len()/2) as u64;
    if frames==0 || end<frames{return;}
    let start=end-frames;
    let from=device_frame.max(start);let to=(device_frame+output.len() as u64/2).min(end);
    if to<=from{return;}
    let offset=(from-device_frame) as usize*2;let source=(from-start) as usize*2;let count=(to-from) as usize*2;
    output[offset..offset+count].copy_from_slice(&samples[source..source+count]);
}
impl Gate {
    pub fn new(frames:Vec<u64>)->Result<Self,String> {
        if frames.len()>4_000_000 || frames.windows(2).any(|w|w[0]>=w[1]) || frames.last().is_some_and(|f|*f>384000*86410) {return Err("Invalid or unordered audio source gates".into());}
        Ok(Self{frames,released:AtomicUsize::new(0),source:AtomicU64::new(0),resume:AtomicU64::new(RUNNING),pause_limit:AtomicU64::new(u64::MAX)})
    }
    #[cfg(test)]
    pub fn consume(&self,frames:u64)->(u64,u64) {
        let (source,_,played)=self.consume_at(0,frames);(source,played)
    }
    // One serialized callback consumes. Control changes atomic gates only.
    // Return source start, leading silence, then source frames. Any remainder
    // is trailing silence at a required-note gate.
    pub fn consume_at(&self,device_frame:u64,frames:u64)->(u64,u64,u64) {
        let source=self.source.load(Ordering::Relaxed);
        let mut resume=self.resume.load(Ordering::Acquire);
        if resume==PAUSED && source>=self.pause_limit.load(Ordering::Acquire) {
            self.resume.compare_exchange(PAUSED,RUNNING,Ordering::AcqRel,Ordering::Acquire).ok();resume=RUNNING;
        }
        let leading=match resume {RUNNING=>0,PAUSED=>frames,at=>at.saturating_sub(device_frame).min(frames)};
        if resume<PAUSED && leading<frames {self.resume.compare_exchange(resume,RUNNING,Ordering::AcqRel,Ordering::Acquire).ok();}
        let limit=self.frames.get(self.released.load(Ordering::Acquire)).copied().unwrap_or(u64::MAX);
        let played=(frames-leading).min(limit.saturating_sub(source));
        self.source.store(source+played,Ordering::Release);
        (source,leading,played)
    }
    pub fn pause_before(&self,limit:u64) {self.pause_limit.store(limit,Ordering::Release);self.resume.store(PAUSED,Ordering::Release);}
    #[cfg(test)]
    pub fn pause(&self) {self.pause_before(u64::MAX);}
    pub fn resume_at(&self,frame:u64)->Result<(),String> {
        if frame>=PAUSED {return Err("Invalid audio resume frame".into());}
        self.resume.compare_exchange(PAUSED,frame,Ordering::AcqRel,Ordering::Acquire).map(|_|()).map_err(|_|"Audio is not manually paused".into())
    }
    pub fn release(&self,index:usize)->Result<(),String> {
        if index>=self.frames.len(){return Err("Audio source gate does not exist".into());}
        self.released.compare_exchange(index,index+1,Ordering::AcqRel,Ordering::Acquire).map(|_|()).map_err(|_|"Audio source gate release is stale or out of order".into())
    }
}

#[derive(Clone,Copy,Debug)]
pub(crate) struct Span {pub device_frame:u64,pub source_frame:u64,pub leading_frames:u64,pub played_frames:u64,pub buffer_frames:u64}
pub(crate) struct SpanRing {fields:Box<[AtomicU64]>,read:AtomicUsize,written:AtomicUsize,capacity:usize}
impl SpanRing {
    pub fn new(capacity:usize)->Self {
        assert!(capacity.is_power_of_two());
        Self{fields:(0..capacity*5).map(|_|AtomicU64::new(0)).collect(),read:AtomicUsize::new(0),written:AtomicUsize::new(0),capacity}
    }
    pub fn push(&self,span:Span)->bool {
        let at=self.written.load(Ordering::Relaxed);
        if at.wrapping_sub(self.read.load(Ordering::Acquire))>=self.capacity{return false;}
        let index=(at&(self.capacity-1))*5;
        for (i,value) in [span.device_frame,span.source_frame,span.leading_frames,span.played_frames,span.buffer_frames].into_iter().enumerate(){self.fields[index+i].store(value,Ordering::Relaxed);}
        self.written.store(at.wrapping_add(1),Ordering::Release);true
    }
    pub fn pop(&self)->Option<Span> {
        let at=self.read.load(Ordering::Relaxed);
        if at==self.written.load(Ordering::Acquire){return None;}
        let index=(at&(self.capacity-1))*5;
        let values=std::array::from_fn::<_,5,_>(|i|self.fields[index+i].load(Ordering::Relaxed));
        self.read.store(at.wrapping_add(1),Ordering::Release);
        Some(Span{device_frame:values[0],source_frame:values[1],leading_frames:values[2],played_frames:values[3],buffer_frames:values[4]})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pause_after_the_song_end_cannot_freeze_the_decay_or_invent_an_interruption() {
        let gate=Gate::new(vec![]).unwrap();assert_eq!(gate.consume_at(0,512),(0,0,512));
        gate.pause_before(500);assert_eq!(gate.consume_at(512,512),(512,0,512));
        assert!(gate.resume_at(2000).is_err());
        gate.pause_before(1500);assert_eq!(gate.consume_at(1024,512),(1024,512,0));
    }
    #[test]
    fn resume_count_in_copies_original_samples_across_buffer_edges() {
        let source=[1.,1.,2.,2.,3.,3.,4.,4.];
        let mut before=[0.;8];count_in(&mut before,2,8,&source);assert_eq!(before,[0.,0.,0.,0.,1.,1.,2.,2.]);
        let mut after=[0.;8];count_in(&mut after,6,8,&source);assert_eq!(after,[3.,3.,4.,4.,0.,0.,0.,0.]);
    }
    #[test]
    fn manual_pause_and_scheduled_resume_preserve_every_source_frame() {
        let gate=Gate::new(vec![13]).unwrap();
        assert_eq!(gate.consume_at(0,8),(0,0,8));
        gate.pause();
        assert_eq!(gate.consume_at(8,8),(8,8,0));
        assert_eq!(gate.consume_at(16,8),(8,8,0));
        gate.resume_at(27).unwrap();
        assert!(gate.resume_at(30).is_err());
        assert_eq!(gate.consume_at(24,8),(8,3,5));
        assert_eq!(gate.consume_at(32,8),(13,0,0));
        gate.release(0).unwrap();
        assert_eq!(gate.consume_at(40,8),(13,0,8));
        gate.pause();
        assert_eq!(gate.consume_at(48,8),(21,8,0));
        gate.resume_at(56).unwrap();
        assert_eq!(gate.consume_at(56,8),(21,0,8));
    }
    #[test]
    fn holds_inside_buffers_without_consuming_or_losing_source_samples() {
        let gate=Gate::new(vec![3,7]).unwrap();
        assert_eq!(gate.consume(8), (0,3));
        assert_eq!(gate.consume(8), (3,0));
        assert_eq!(gate.consume(8), (3,0));
        assert!(gate.release(1).is_err());
        gate.release(0).unwrap();
        assert!(gate.release(0).is_err());
        assert_eq!(gate.consume(8), (3,4));
        assert_eq!(gate.consume(8), (7,0));
        gate.release(1).unwrap();
        assert_eq!(gate.consume(8), (7,8));
        assert_eq!(gate.consume(8), (15,8));
    }
    #[test]
    fn early_correct_input_releases_only_its_own_gate() {
        let gate=Gate::new(vec![100,200]).unwrap();
        gate.release(0).unwrap();
        assert_eq!(gate.consume(512),(0,200));
        assert_eq!(gate.consume(512),(200,0));
    }
    #[test]
    fn gate_order_and_dimensions_are_validated() {
        assert!(Gate::new(vec![1,1]).is_err());
        assert!(Gate::new(vec![2,1]).is_err());
        assert_eq!(Gate::new(vec![0]).unwrap().consume(512),(0,0));
        assert_eq!(Gate::new(vec![]).unwrap().consume(512),(0,512));
    }
    #[test]
    fn bounded_span_queue_preserves_exact_integer_frames_across_wraps() {
        let ring=SpanRing::new(4);
        for round in 0..1000 {
            for i in 0..4 {assert!(ring.push(Span{device_frame:round*2048+i*512,source_frame:round*1024+i*256,leading_frames:0,played_frames:256,buffer_frames:512}));}
            assert!(!ring.push(Span{device_frame:0,source_frame:0,leading_frames:0,played_frames:0,buffer_frames:512}));
            for i in 0..4 {let span=ring.pop().unwrap();assert_eq!(span.device_frame,round*2048+i*512);assert_eq!(span.source_frame,round*1024+i*256);assert_eq!(span.played_frames,256);}
            assert!(ring.pop().is_none());
        }
    }
}
