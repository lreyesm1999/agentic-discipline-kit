"""Read-only external research providers with attributed source records."""

from __future__ import annotations

import hashlib
import ipaddress
import json
import re
import socket
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET
from dataclasses import dataclass
from datetime import datetime, timezone
from html import unescape
from http.client import HTTPMessage
from typing import IO, Callable, Protocol

HttpGet = Callable[[str], bytes]


def _validate_research_url(url: str) -> None:
    parsed = urllib.parse.urlparse(url)
    if parsed.scheme != "https" or not parsed.netloc:
        raise ValueError("Research sources must use HTTPS")
    if parsed.username or parsed.password:
        raise ValueError("Credentials in research URL are not allowed")
    hostname = (parsed.hostname or "").lower()
    if hostname in {"localhost", "localhost.localdomain"} or hostname.endswith((".local", ".internal")):
        raise ValueError("Private research host is not allowed")
    try:
        address = ipaddress.ip_address(hostname)
    except ValueError:
        pass
    else:
        if not address.is_global:
            raise ValueError("Private research host is not allowed")
        return
    for result in socket.getaddrinfo(hostname, 443, type=socket.SOCK_STREAM):
        if not ipaddress.ip_address(result[4][0]).is_global:
            raise ValueError("Private research host is not allowed")


class _SafeRedirectHandler(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req: urllib.request.Request, fp: IO[bytes], code: int, msg: str,
                         headers: HTTPMessage, newurl: str) -> urllib.request.Request | None:
        _validate_research_url(newurl)
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def live_http_get(url: str) -> bytes:
    _validate_research_url(url)
    request = urllib.request.Request(url, headers={"User-Agent": "agentic-intelligence-kit/0.1"})
    with urllib.request.build_opener(_SafeRedirectHandler()).open(request, timeout=15) as response:
        return bytes(response.read(2_000_000))


@dataclass(frozen=True, slots=True)
class SourceRecord:
    id: str
    provider: str
    kind: str
    uri: str
    title: str
    publisher: str
    authors: tuple[str, ...] = ()
    published_at: str | None = None
    retrieved_at: str | None = None
    license: str = "unknown"
    commit_sha: str | None = None
    version: str | None = None
    authority: float = 0.5
    recency: float = 0.5
    maintenance: float = 0.5
    raw_hash: str | None = None

    @classmethod
    def create(cls, provider: str, kind: str, uri: str, title: str, publisher: str, **kwargs: object) -> SourceRecord:
        parsed = urllib.parse.urlparse(uri)
        hostname = parsed.hostname or ""
        netloc = hostname + (f":{parsed.port}" if parsed.port else "")
        clean_uri = urllib.parse.urlunparse((parsed.scheme, netloc, parsed.path, "", "", ""))
        source_id = "SOURCE-" + hashlib.sha256(clean_uri.encode()).hexdigest()[:12].upper()
        return cls(source_id, provider, kind, clean_uri, title, publisher, **kwargs)


@dataclass(frozen=True, slots=True)
class RawArtifact:
    source: SourceRecord
    content: bytes

    @property
    def raw_hash(self) -> str:
        return hashlib.sha256(self.content).hexdigest()


class ResearchProvider(Protocol):
    def search(self, query: str, limit: int = 5) -> list[SourceRecord]: ...

    def fetch(self, source: SourceRecord) -> RawArtifact: ...

    def extract(self, artifact: RawArtifact) -> str: ...


class BaseResearchProvider:
    name = "web"

    def __init__(self, http_get: HttpGet = live_http_get) -> None:
        self.http_get = http_get

    def fetch(self, source: SourceRecord) -> RawArtifact:
        return RawArtifact(source, self.http_get(source.uri))

    def extract(self, artifact: RawArtifact) -> str:
        text = artifact.content.decode("utf-8", errors="replace")
        text = re.sub(r"(?is)<(script|style)\b.*?</\1>", " ", text)
        text = re.sub(r"(?s)<[^>]+>", " ", text)
        return " ".join(unescape(text).split())


class GitHubResearchProvider(BaseResearchProvider):
    name = "github"

    def search(self, query: str, limit: int = 5) -> list[SourceRecord]:
        url = "https://api.github.com/search/repositories?" + urllib.parse.urlencode({"q": query, "per_page": min(limit, 30)})
        data = json.loads(self.http_get(url))
        records = []
        for item in data.get("items", [])[:limit]:
            license_info = item.get("license") or {}
            records.append(SourceRecord.create(
                self.name, "maintained_oss", item["html_url"], item["full_name"], item["owner"]["login"],
                license=license_info.get("spdx_id") or "unknown", published_at=item.get("created_at"),
                retrieved_at=datetime.now(timezone.utc).isoformat(), authority=0.65, maintenance=0.7,
            ))
        return records

    def fetch(self, source: SourceRecord) -> RawArtifact:
        path = urllib.parse.urlparse(source.uri).path.strip("/")
        if not re.fullmatch(r"[\w.-]+/[\w.-]+", path):
            raise ValueError("Expected owner/repository GitHub URL")
        return RawArtifact(source, self.http_get(f"https://api.github.com/repos/{path}"))

    def extract(self, artifact: RawArtifact) -> str:
        data = json.loads(artifact.content)
        return json.dumps({
            "full_name": data.get("full_name"), "description": data.get("description"),
            "default_branch": data.get("default_branch"), "pushed_at": data.get("pushed_at"),
            "open_issues_count": data.get("open_issues_count"),
            "license": (data.get("license") or {}).get("spdx_id"),
            "archived": data.get("archived"), "forks_count": data.get("forks_count"),
        }, sort_keys=True)


class WebResearchProvider(BaseResearchProvider):
    name = "web"

    def search(self, query: str, limit: int = 5) -> list[SourceRecord]:
        if query.startswith("https://"):
            parsed = urllib.parse.urlparse(query)
            return [SourceRecord.create(self.name, "unknown", query, parsed.netloc, parsed.netloc)]
        url = "https://www.bing.com/search?" + urllib.parse.urlencode({"q": query, "format": "rss"})
        root = ET.fromstring(self.http_get(url))
        records = []
        for item in root.findall(".//item")[:limit]:
            uri = item.findtext("link") or ""
            if uri.startswith("https://"):
                publisher = urllib.parse.urlparse(uri).netloc
                records.append(SourceRecord.create(self.name, "unknown", uri, item.findtext("title") or uri, publisher))
        return records


class StandardsResearchProvider(WebResearchProvider):
    name = "standards"
    OFFICIAL = {
        "security": "https://owasp.org/www-project-top-ten/",
        "authentication": "https://openid.net/developers/how-connect-works/",
        "accessibility": "https://www.w3.org/TR/WCAG22/",
        "http": "https://www.rfc-editor.org/rfc/rfc9110",
        "api": "https://spec.openapis.org/oas/latest.html",
    }

    def search(self, query: str, limit: int = 5) -> list[SourceRecord]:
        matches = [url for word, url in self.OFFICIAL.items() if word in query.lower()]
        return [SourceRecord.create(self.name, "official_standard", url, url, urllib.parse.urlparse(url).netloc,
                                    authority=0.95) for url in matches[:limit]]


class SecurityResearchProvider(StandardsResearchProvider):
    name = "security"


class PaperResearchProvider(BaseResearchProvider):
    name = "papers"

    def search(self, query: str, limit: int = 5) -> list[SourceRecord]:
        url = "https://api.crossref.org/works?" + urllib.parse.urlencode({"query": query, "rows": min(limit, 20)})
        items = json.loads(self.http_get(url)).get("message", {}).get("items", [])
        return [SourceRecord.create(self.name, "academic_paper", item["URL"],
                                    (item.get("title") or [""])[0], item.get("publisher", "unknown"),
                                    authors=tuple(a.get("family", "") for a in item.get("author", [])),
                                    authority=0.75) for item in items if item.get("URL", "").startswith("https://")]


class VendorDocumentationProvider(WebResearchProvider):
    name = "vendor_documentation"

    def __init__(self, http_get: HttpGet = live_http_get, *, domains: tuple[str, ...] = ()) -> None:
        super().__init__(http_get)
        self.domains = tuple(domain.casefold().strip(".") for domain in domains if domain.strip("."))

    def search(self, query: str, limit: int = 5) -> list[SourceRecord]:
        if not self.domains:
            raise ValueError("Vendor documentation requires trusted vendor domains")
        results = super().search(query, limit)
        accepted = []
        for source in results:
            hostname = (urllib.parse.urlparse(source.uri).hostname or "").casefold()
            if any(hostname == domain or hostname.endswith("." + domain) for domain in self.domains):
                accepted.append(SourceRecord.create(
                    self.name, "vendor_documentation", source.uri, source.title,
                    source.publisher, authority=0.8,
                ))
        return accepted
