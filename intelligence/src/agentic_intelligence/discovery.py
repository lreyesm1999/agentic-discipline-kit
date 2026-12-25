from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True, slots=True)
class CandidateQuestion:
    id: str
    question: str
    uncertainty: float
    affected_domains: int
    dependency_centrality: float
    blocking: bool = False


class QuestionRanker:
    @staticmethod
    def information_gain(q: CandidateQuestion) -> float:
        if not 0 <= q.uncertainty <= 1 or not 0 <= q.dependency_centrality <= 1:
            raise ValueError("uncertainty and dependency_centrality must be 0..1")
        blast_radius = min(1.0, q.affected_domains / 6.0)
        blocking_boost = 0.20 if q.blocking else 0.0
        score = 0.45 * q.uncertainty + 0.25 * blast_radius + 0.30 * q.dependency_centrality + blocking_boost
        return round(min(score, 1.0), 4)

    @classmethod
    def rank(cls, questions: list[CandidateQuestion]) -> list[CandidateQuestion]:
        return sorted(questions, key=cls.information_gain, reverse=True)
