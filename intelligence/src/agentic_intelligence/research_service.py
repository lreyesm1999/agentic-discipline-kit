"""Bounded research orchestration with deterministic provenance."""

from __future__ import annotations

from dataclasses import asdict, dataclass, replace
from pathlib import Path

from .knowledge_compiler import (
    ClaimExtractor,
    KnowledgeCompiler,
    SemanticCandidate,
    SemanticDeduplicator,
)
from .provenance import ProvenanceValidator
from .raw_archive import RawArtifactArchive
from .research import SaturationTracker
from .research_providers import ResearchProvider, SourceRecord
from .store import KnowledgeStore


@dataclass(frozen=True, slots=True)
class ResearchRun:
    sources: tuple[SourceRecord, ...]
    evidence_ids: tuple[str, ...]
    errors: tuple[str, ...]
    semantic_candidates: tuple[SemanticCandidate, ...] = ()


class ResearchService:
    def __init__(self, store: KnowledgeStore, provider: ResearchProvider,
                 deduplicator: SemanticDeduplicator | None = None) -> None:
        self.store = store
        self.provider = provider
        self.deduplicator = deduplicator

    def run(self, query: str, domain: str = "general", limit: int = 3,
            required_kinds: tuple[str, ...] = ()) -> ResearchRun:
        if limit < 1 or limit > 30:
            raise ValueError("Source limit must be 1..30")
        sources: list[SourceRecord] = []
        evidence_ids: list[str] = []
        semantic_candidates: list[SemanticCandidate] = []
        errors: list[str] = []
        compiler = KnowledgeCompiler(self.store, self.deduplicator)
        tracker = SaturationTracker(2)
        seen_kinds: set[str] = set()
        for source in self.provider.search(query, limit):
            if source_errors := ProvenanceValidator.errors(source):
                errors.append(f"{source.id}: {', '.join(source_errors)}")
                continue
            try:
                artifact = self.provider.fetch(source)
                text = self.provider.extract(artifact)[:4000]
                raw_hash = RawArtifactArchive(self.store.path.parent / "raw").save(artifact.content)
                complete_source = replace(source, raw_hash=raw_hash)
                claims = ClaimExtractor.extract(artifact, text, domain)[:12]
                result = compiler.compile(complete_source, claims)
                sources.append(complete_source)
                evidence_ids.extend(result.evidence_ids)
                semantic_candidates.extend(result.semantic_candidates)
                seen_kinds.add(source.kind)
                if tracker.observe(len(result.evidence_ids) - len(result.merges),
                                   missing_required_categories=bool(set(required_kinds) - seen_kinds)):
                    break
            except (OSError, ValueError, KeyError) as exc:
                errors.append(f"{source.id}: {type(exc).__name__}: {exc}")
        for kind in sorted(set(required_kinds) - seen_kinds):
            errors.append(f"Missing required source category: {kind}")
        return ResearchRun(tuple(sources), tuple(evidence_ids), tuple(errors), tuple(semantic_candidates))

    @staticmethod
    def save_report(run: ResearchRun, path: Path) -> None:
        import json

        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(asdict(run), indent=2), encoding="utf-8")
