//! Weighted scores for research evidence and for how well knowledge applies.
//!
//! A score orders optional knowledge. It is not a probability and grants no authority.

use adk_assurance::ControlError;
use adk_assurance::error::require;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EvidenceFactors {
    pub authority: f64,
    pub recency: f64,
    pub corroboration: f64,
    pub relevance: f64,
    pub maintenance: f64,
}

impl EvidenceFactors {
    pub fn score(&self) -> Result<f64, ControlError> {
        weighted(
            [
                (self.authority, 0.27),
                (self.recency, 0.16),
                (self.corroboration, 0.24),
                (self.relevance, 0.23),
                (self.maintenance, 0.10),
            ],
            "Evidence factors must be between 0 and 1",
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ApplicabilityFactors {
    pub domain_match: f64,
    pub architecture_match: f64,
    pub scale_match: f64,
    pub technology_match: f64,
    pub problem_match: f64,
}

impl ApplicabilityFactors {
    pub fn score(&self) -> Result<f64, ControlError> {
        weighted(
            [
                (self.domain_match, 0.23),
                (self.architecture_match, 0.18),
                (self.scale_match, 0.12),
                (self.technology_match, 0.17),
                (self.problem_match, 0.30),
            ],
            "Applicability factors must be between 0 and 1",
        )
    }
}

fn weighted(terms: [(f64, f64); 5], refusal: &str) -> Result<f64, ControlError> {
    let in_range = terms.iter().all(|(v, _)| (0.0..=1.0).contains(v));
    require(in_range, "INVALID_FACTOR", refusal)?;
    Ok(round4(py_sum(terms.map(|(value, weight)| value * weight))))
}

/// `sum()` of floats since Python 3.12, which carries the lost low-order bits. A plain
/// sum can fall on the other side of a rounding tie.
fn py_sum(terms: [f64; 5]) -> f64 {
    let mut total = 0.0_f64;
    let mut lost = 0.0_f64;
    for term in terms {
        let next = total + term;
        lost += if total.abs() >= term.abs() {
            (total - next) + term
        } else {
            (term - next) + total
        };
        total = next;
    }
    total + lost
}

/// `round(value, 4)`: both languages round the exact binary value, ties to even.
fn round4(value: f64) -> f64 {
    format!("{value:.4}").parse().unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_matches_python() {
        for (value, rounded) in [
            (0.03125, 0.0312),
            (0.09375, 0.0938),
            (0.15625, 0.1562),
            (0.28125, 0.2812),
            (0.99995, 1.0),
            (0.12345, 0.1235),
        ] {
            assert_eq!(round4(value), rounded, "{value}");
        }
    }

    #[test]
    fn the_sum_keeps_low_order_bits() {
        assert_eq!(py_sum([0.1; 5]), 0.5);
        assert_eq!(py_sum([1.0, 1e-16, 1e-16, 1e-16, 0.0]), 1.0000000000000002);
        assert_eq!(py_sum([1e-16, 1e-16, 1e-16, 0.0, 1.0]), 1.0000000000000002);
    }
}
