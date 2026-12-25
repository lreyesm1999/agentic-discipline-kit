from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True, slots=True)
class EvidenceFactors:
    authority: float
    recency: float
    corroboration: float
    relevance: float
    maintenance: float


class EvidenceScorer:
    WEIGHTS = {
        "authority": 0.27,
        "recency": 0.16,
        "corroboration": 0.24,
        "relevance": 0.23,
        "maintenance": 0.10,
    }

    @classmethod
    def score(cls, f: EvidenceFactors) -> float:
        values = {
            "authority": f.authority,
            "recency": f.recency,
            "corroboration": f.corroboration,
            "relevance": f.relevance,
            "maintenance": f.maintenance,
        }
        if any(not 0.0 <= v <= 1.0 for v in values.values()):
            raise ValueError("Evidence factors must be between 0 and 1")
        return round(sum(values[k] * cls.WEIGHTS[k] for k in values), 4)


@dataclass(frozen=True, slots=True)
class ApplicabilityFactors:
    domain_match: float
    architecture_match: float
    scale_match: float
    technology_match: float
    problem_match: float


class ApplicabilityScorer:
    WEIGHTS = {
        "domain_match": 0.23,
        "architecture_match": 0.18,
        "scale_match": 0.12,
        "technology_match": 0.17,
        "problem_match": 0.30,
    }

    @classmethod
    def score(cls, f: ApplicabilityFactors) -> float:
        values = {
            "domain_match": f.domain_match,
            "architecture_match": f.architecture_match,
            "scale_match": f.scale_match,
            "technology_match": f.technology_match,
            "problem_match": f.problem_match,
        }
        if any(not 0.0 <= v <= 1.0 for v in values.values()):
            raise ValueError("Applicability factors must be between 0 and 1")
        return round(sum(values[k] * cls.WEIGHTS[k] for k in values), 4)
