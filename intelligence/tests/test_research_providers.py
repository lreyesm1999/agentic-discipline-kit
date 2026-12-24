import json
import socket
import urllib.request

import pytest

from agentic_intelligence.knowledge_compiler import SemanticDeduplicator
from agentic_intelligence.provenance import LicenseAnalyzer, ProvenanceValidator
from agentic_intelligence.research_providers import (
    GitHubResearchProvider,
    PaperResearchProvider,
    RawArtifact,
    SecurityResearchProvider,
    SourceRecord,
    StandardsResearchProvider,
    VendorDocumentationProvider,
    WebResearchProvider,
    _SafeRedirectHandler,
    live_http_get,
)
from agentic_intelligence.research_service import ResearchService
from agentic_intelligence.store import KnowledgeStore


def test_github_provider_extracts_static_metadata_with_fixture():
    def fixture(url):
        if "search/repositories" in url:
            return json.dumps({"items": [{
                "html_url": "https://github.com/owner/repo", "full_name": "owner/repo",
                "owner": {"login": "owner"}, "license": {"spdx_id": "MIT"},
                "created_at": "2025-01-01T00:00:00Z",
            }]}).encode()
        assert url == "https://api.github.com/repos/owner/repo"
        return json.dumps({"full_name": "owner/repo", "description": "reservation engine",
                           "license": {"spdx_id": "MIT"}, "archived": False}).encode()

    provider = GitHubResearchProvider(fixture)
    sources = provider.search("hotel booking")
    assert len(sources) == 1
    assert sources[0].license == "MIT"
    artifact = provider.fetch(sources[0])
    assert artifact.raw_hash
    assert json.loads(provider.extract(artifact))["description"] == "reservation engine"
    assert ProvenanceValidator.errors(sources[0]) == []


def test_web_standards_papers_and_license_fixtures():
    rss = b"<rss><channel><item><title>Official guide</title><link>https://example.org/guide</link></item></channel></rss>"
    provider = WebResearchProvider(lambda _: rss)
    source = provider.search("guidance")[0]
    assert source.publisher == "example.org"
    assert "Hello World" == provider.extract(RawArtifact(source, b"<style>x</style><p>Hello <b>World</b></p>"))
    assert provider.search("https://example.org/guide")[0].uri == source.uri
    assert StandardsResearchProvider().search("authentication security")
    assert SecurityResearchProvider().search("security")[0].provider == "security"
    paper = PaperResearchProvider(lambda _: json.dumps({"message": {"items": [{
        "URL": "https://doi.org/10.1/test", "title": ["Test paper"], "publisher": "Society",
    }]}}).encode()).search("booking")
    assert paper[0].kind == "academic_paper"
    assert LicenseAnalyzer.analyze("MIT").can_reuse
    assert LicenseAnalyzer.analyze("GPL-3.0").copyleft_risk
    assert LicenseAnalyzer.analyze("unknown").unknown
    assert not LicenseAnalyzer.analyze("proprietary").can_copy


def test_source_validation_and_safe_fetch():
    source = SourceRecord.create("web", "maintained_oss", "http://invalid", "", "")
    assert len(ProvenanceValidator.errors(source)) == 3
    with pytest.raises(ValueError, match="HTTPS"):
        live_http_get("http://example.com")
    with pytest.raises(ValueError, match="Private"):
        live_http_get("https://127.0.0.1/")
    with pytest.raises(ValueError, match="Credentials"):
        live_http_get("https://user:password@example.org/")
    with pytest.raises(ValueError, match="Private"):
        _SafeRedirectHandler().redirect_request(
            urllib.request.Request("https://example.org/"), None, 302, "Found", {}, "https://127.0.0.1/")
    sanitized = SourceRecord.create("web", "unknown", "https://user:password@example.org/page?token=secret", "X", "X")
    assert sanitized.uri == "https://example.org/page"
    with pytest.raises(ValueError, match="Expected owner"):
        GitHubResearchProvider(lambda _: b"{}").fetch(SourceRecord.create(
            "github", "maintained_oss", "https://github.com/owner/repo/tree/main", "bad", "owner"))


def test_vendor_documentation_requires_explicit_trusted_host():
    provider = VendorDocumentationProvider(domains=("docs.example.org",))
    assert provider.search("https://docs.example.org/api")[0].kind == "vendor_documentation"
    assert provider.search("https://evil.example.org/api") == []
    with pytest.raises(ValueError, match="trusted vendor domains"):
        VendorDocumentationProvider().search("https://docs.example.org/api")


def test_dns_resolution_rejects_private_addresses(monkeypatch):
    monkeypatch.setattr(socket, "getaddrinfo", lambda *args, **kwargs: [
        (socket.AF_INET, socket.SOCK_STREAM, 6, "", ("10.1.2.3", 443)),
    ])
    with pytest.raises(ValueError, match="Private"):
        live_http_get("https://example.org/")


def test_research_service_reports_missing_required_category(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    provider = WebResearchProvider(lambda _: b"<p>One claim.</p>")
    run = ResearchService(store, provider).run(
        "https://example.org/guide", required_kinds=("official_standard",),
    )
    assert len(run.sources) == 1
    assert run.errors == ("Missing required source category: official_standard",)
    store.close()


def test_research_service_reports_reviewable_semantic_candidates(tmp_path):
    sources = (
        SourceRecord.create("web", "official_documentation", "https://example.org/a", "A", "Example"),
        SourceRecord.create("web", "official_documentation", "https://example.org/b", "B", "Example"),
    )

    class Provider:
        def search(self, query, limit):
            return list(sources[:limit])

        def fetch(self, source):
            return RawArtifact(source, b"content")

        def extract(self, artifact):
            return ("Callbacks must be idempotent." if artifact.source.id == sources[0].id
                    else "Repeated webhooks must be idempotent.")

    class Similar:
        def similarity(self, left, right):
            return 0.8

    store = KnowledgeStore(tmp_path / "state.db")
    run = ResearchService(store, Provider(), SemanticDeduplicator(
        Similar(), threshold=0.4, backend_id="fixture-model",
    )).run("callbacks", domain="payments", limit=2)
    assert len(run.sources) == 2
    assert len(run.semantic_candidates) == 1
    assert run.semantic_candidates[0].incoming_id != run.semantic_candidates[0].existing_id
    assert run.errors == ()
    store.close()
