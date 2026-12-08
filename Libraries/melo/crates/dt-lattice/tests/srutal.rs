#![allow(non_snake_case)]
//! Srutal proves the cents projection is temperament-general: it depends only on
//! the supplied `period_cents`/`generator_cents`, with no built-in assumption that
//! the period equals the 2:1. In srutal the period is 600¢, so `(2,0)` lands at 1200¢.

use dt_lattice::LatticeVec;

#[test]
fn srutal_period_arithmetic() {
    // Srutal: period = 600¢, generator ≈ 105¢. LatticeVec(2,0) maps to 1200¢.
    let period = LatticeVec::new(1, 0);
    let two_periods = LatticeVec::new(2, 0);
    assert_eq!(period.regular_cents(600.0, 105.0), 600.0);
    assert_eq!(two_periods.regular_cents(600.0, 105.0), 1200.0);
    // Result is determined solely by period_cents, independent of generator_cents.
    assert_eq!(period.regular_cents(600.0, 0.0), 600.0);
}
