from __future__ import annotations

from dataclasses import dataclass
from enum import StrEnum


class ResearchDepth(StrEnum):
    LIGHT = "light"
    STANDARD = "standard"
    DEEP = "deep"
    CRITICAL = "critical"


@dataclass(frozen=True, slots=True)
class ResearchBudget:
    depth: ResearchDepth
    max_sources: int
    require_primary_sources: bool
    stop_after_zero_novelty_sources: int
    rationale: str


class ResearchBudgeter:
    @staticmethod
    def plan(*, risk: float, novelty: float, irreversibility: float,
             domain_criticality: float = 0, security_relevance: float = 0,
             financial_relevance: float = 0, data_integrity_relevance: float = 0) -> ResearchBudget:
        values = (risk, novelty, irreversibility, domain_criticality, security_relevance,
                  financial_relevance, data_integrity_relevance)
        if any(not 0 <= value <= 1 for value in values):
            raise ValueError("research risk dimensions must be 0..1")
        base = 0.40 * risk + 0.20 * novelty + 0.20 * irreversibility + 0.20 * domain_criticality
        critical_area = max(security_relevance, financial_relevance, data_integrity_relevance)
        score = max(base, 0.65 * critical_area + 0.20 * risk,
                    0.85 * min(financial_relevance, data_integrity_relevance))
        if score >= 0.85:
            return ResearchBudget(ResearchDepth.CRITICAL, 30, True, 3, f"research score={score:.2f}")
        if score >= 0.65:
            return ResearchBudget(ResearchDepth.DEEP, 18, True, 3, f"research score={score:.2f}")
        if score >= 0.35:
            return ResearchBudget(ResearchDepth.STANDARD, 10, risk >= 0.6, 2, f"research score={score:.2f}")
        return ResearchBudget(ResearchDepth.LIGHT, 5, False, 2, f"research score={score:.2f}")


class SaturationTracker:
    def __init__(self, stop_after_zero_novelty_sources: int = 2):
        self.limit = stop_after_zero_novelty_sources
        self._zero_streak = 0

    def observe(self, new_findings: int, *, new_patterns: int = 0,
                new_contradictions: int = 0, new_constraints: int = 0,
                new_risks: int = 0, missing_required_categories: bool = False) -> bool:
        novelty = new_findings + new_patterns + new_contradictions + new_constraints + new_risks
        if novelty < 0:
            raise ValueError("Novelty counts cannot be negative")
        self._zero_streak = self._zero_streak + 1 if novelty == 0 else 0
        return self._zero_streak >= self.limit and not missing_required_categories
