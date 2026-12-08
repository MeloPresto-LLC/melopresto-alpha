// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

/// Single producer/single consumer. No allocation, locks or file access in pop.
pub(crate) struct Ring {
    samples: Box<[AtomicU32]>,
    read: AtomicUsize,
    written: AtomicUsize,
}
impl Ring {
    pub fn new(capacity: usize) -> Self {
        assert!(capacity.is_power_of_two());
        Self { samples: (0..capacity).map(|_| AtomicU32::new(0)).collect(), read: AtomicUsize::new(0), written: AtomicUsize::new(0) }
    }
    pub fn available(&self) -> usize {self.written.load(Ordering::Acquire).wrapping_sub(self.read.load(Ordering::Acquire))}
    pub fn free(&self) -> usize {self.samples.len()-self.available()}
    pub fn push(&self, input: &[f32]) -> bool {
        if input.len()>self.free() {return false;}
        let at=self.written.load(Ordering::Relaxed);
        for (i, sample) in input.iter().enumerate() {self.samples[(at+i)&(self.samples.len()-1)].store(sample.to_bits(),Ordering::Relaxed);}
        self.written.store(at.wrapping_add(input.len()),Ordering::Release);true
    }
    pub fn pop(&self, output: &mut [f32]) -> usize {
        let n=output.len().min(self.available());let at=self.read.load(Ordering::Relaxed);
        for (i, sample) in output[..n].iter_mut().enumerate(){*sample=f32::from_bits(self.samples[(at+i)&(self.samples.len()-1)].load(Ordering::Relaxed));}
        self.read.store(at.wrapping_add(n),Ordering::Release);n
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn wrapping_preserves_order_and_never_overwrites_unread_audio(){
        let ring=Ring::new(8);assert!(ring.push(&[1.,2.,3.,4.,5.,6.]));assert!(!ring.push(&[7.,8.,9.]));
        let mut out=[0.;4];assert_eq!(ring.pop(&mut out),4);assert_eq!(out,[1.,2.,3.,4.]);
        assert!(ring.push(&[7.,8.,9.,10.]));assert_eq!(ring.pop(&mut out),4);assert_eq!(out,[5.,6.,7.,8.]);
        assert_eq!(ring.pop(&mut out),2);assert_eq!(&out[..2],&[9.,10.]);assert_eq!(ring.pop(&mut out),0);
    }
    #[test] fn producer_and_consumer_keep_every_sample_across_many_wraps(){
        let ring=std::sync::Arc::new(Ring::new(128));let producer=ring.clone();
        let worker=std::thread::spawn(move||{for i in 0..100_000{while !producer.push(&[i as f32]){std::thread::yield_now();}}});
        let mut sample=[0.];
        for i in 0..100_000{while ring.pop(&mut sample)==0{std::thread::yield_now();}assert_eq!(sample[0],i as f32);}
        worker.join().unwrap();assert_eq!(ring.available(),0);
    }
}
