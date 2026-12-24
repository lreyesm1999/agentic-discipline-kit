from agentic_intelligence.scoring import (
    ApplicabilityFactors,
    ApplicabilityScorer,
    EvidenceFactors,
    EvidenceScorer,
)


def test_evidence_score_in_range():
    score = EvidenceScorer.score(EvidenceFactors(1.0, 0.8, 0.9, 1.0, 0.8))
    assert 0.8 < score <= 1.0


def test_applicability_prioritizes_problem_match():
    a = ApplicabilityScorer.score(ApplicabilityFactors(1, 1, 1, 1, 1))
    b = ApplicabilityScorer.score(ApplicabilityFactors(1, 1, 1, 1, 0))
    assert a > b
