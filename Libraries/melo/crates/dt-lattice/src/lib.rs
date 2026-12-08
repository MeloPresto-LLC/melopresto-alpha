#![allow(non_snake_case)]
//! `dt-lattice` — the generic rank-2 `(period, generator)` lattice for Dynamic Tonality.
//!
//! Temperament- and note-layout-independent substrate: integer lattice coordinates,
//! their arithmetic, and a tuning-parameterized cents projection. It speaks only
//! `nPer`/`nGen`, period/generator, and cents — interval names and pitch-class
//! numbering belong to the naming crates that depend on it. See `NAM-005`.

use core::ops::{Add, Neg, Sub};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LatticeVec {
    pub nPer: i32,
    pub nGen: i32,
}

impl LatticeVec {
    pub const fn new(nPer: i32, nGen: i32) -> Self {
        Self { nPer, nGen }
    }

    pub const fn is_unison(self) -> bool {
        self.nPer == 0 && self.nGen == 0
    }

    pub fn regular_cents(self, period_cents: f64, generator_cents: f64) -> f64 {
        period_cents * self.nPer as f64 + generator_cents * self.nGen as f64
    }
}

impl Add for LatticeVec {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        Self::new(self.nPer + rhs.nPer, self.nGen + rhs.nGen)
    }
}

impl Sub for LatticeVec {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self::Output {
        Self::new(self.nPer - rhs.nPer, self.nGen - rhs.nGen)
    }
}

impl Neg for LatticeVec {
    type Output = Self;

    fn neg(self) -> Self::Output {
        Self::new(-self.nPer, -self.nGen)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LatticePoint {
    pub nPer: i32,
    pub nGen: i32,
}

impl LatticePoint {
    pub const fn new(nPer: i32, nGen: i32) -> Self {
        Self { nPer, nGen }
    }
}

impl Add<LatticeVec> for LatticePoint {
    type Output = Self;

    fn add(self, rhs: LatticeVec) -> Self::Output {
        Self::new(self.nPer + rhs.nPer, self.nGen + rhs.nGen)
    }
}

impl Sub for LatticePoint {
    type Output = LatticeVec;

    fn sub(self, rhs: Self) -> Self::Output {
        LatticeVec::new(self.nPer - rhs.nPer, self.nGen - rhs.nGen)
    }
}

pub const PERIOD_AXIS: LatticeVec = LatticeVec::new(1, 0);
pub const GENERATOR_AXIS: LatticeVec = LatticeVec::new(0, 1);
