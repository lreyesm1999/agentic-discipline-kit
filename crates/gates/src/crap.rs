//! `crap.py`.

use crate::error::{GateError, Result};
use std::hint::black_box;

/// The Change Risk Anti-Patterns score.
pub fn crap_score(complexity: f64, coverage_percent: f64) -> Result<f64> {
    // Written like Python's `min` and `max`, which keep the first when nothing is less.
    let share = coverage_percent / 100.0;
    let share = if share < 1.0 { share } else { 1.0 };
    let covered = if share > 0.0 { share } else { 0.0 };
    // `**` calls the system's `pow`; a constant exponent would become a product.
    let square = complexity.powf(black_box(2.0));
    if square.is_infinite() && complexity.is_finite() {
        let reason = if cfg!(windows) {
            "Result too large"
        } else {
            "Numerical result out of range"
        };
        return Err(GateError::Crash(format!("OverflowError: (34, '{reason}')")));
    }
    Ok(square * (1.0 - covered).powf(black_box(3.0)) + complexity)
}
