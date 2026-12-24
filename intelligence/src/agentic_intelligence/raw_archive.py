"""Content-addressed raw research artifacts for explicit L4 disclosure."""

from __future__ import annotations

import hashlib
import os
import tempfile
from pathlib import Path


class RawArtifactArchive:
    def __init__(self, root: Path) -> None:
        self.root = root

    def _path(self, digest: str) -> Path:
        if len(digest) != 64 or any(character not in "0123456789abcdef" for character in digest):
            raise ValueError("Invalid raw artifact hash")
        return self.root / "sha256" / digest[:2] / digest

    def save(self, content: bytes) -> str:
        digest = hashlib.sha256(content).hexdigest()
        path = self._path(digest)
        if path.exists():
            self.load(digest)
            return digest
        path.parent.mkdir(parents=True, exist_ok=True)
        handle, temporary = tempfile.mkstemp(prefix="artifact-", dir=path.parent)
        try:
            with os.fdopen(handle, "wb") as stream:
                stream.write(content)
            os.replace(temporary, path)
        finally:
            Path(temporary).unlink(missing_ok=True)
        return digest

    def load(self, digest: str) -> bytes | None:
        path = self._path(digest)
        if not path.exists():
            return None
        content = path.read_bytes()
        if hashlib.sha256(content).hexdigest() != digest:
            raise ValueError("Raw artifact hash mismatch")
        return content
