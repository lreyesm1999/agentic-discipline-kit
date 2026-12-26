"""What 3.0 corrects on purpose: the gates that `init` writes for a Python project, and the
files that `work start` takes from the index.

The tests put this folder first in the path of v2, which loads this module when it starts. So
the two programs are still compared byte by byte, with these differences written in one place.
"""

import shutil
from collections import Counter

try:
    from agentic_discipline import profiles
except ImportError:
    profiles = None


def corrected(command, folder):
    if command == "pytest -q":
        python = "python" if shutil.which("python") or not shutil.which("python3") else "python3"
        return f"{python} -m pytest -q"
    if command == "bandit -r . -q":
        return "bandit -r . -q -ll"
    if command == "pip-audit" and (folder / "pyproject.toml").is_file():
        return "pip-audit ."
    if command == "pip-audit" and (folder / "requirements.txt").is_file():
        return "pip-audit -r requirements.txt"
    return command


if profiles is not None:
    availability = profiles.annotate_gate_availability

    def annotate_gate_availability(repository_root, config):
        config = availability(repository_root, config)
        for gate in config["gates"]:
            if gate["name"].startswith(("python/", "python@")):
                folder = repository_root.resolve() / gate.get("working_directory", ".")
                gate["command"] = corrected(gate["command"], folder)
        return config

    profiles.annotate_gate_availability = annotate_gate_availability

    # Only now: these modules take the function above by its name when they load.
    from agentic_discipline import adapters
    from agentic_discipline.control import work

    def from_knowledge(plane, request, known):
        """The files that say each word most, then by name; v2 cut them in a random order."""
        found = []
        for term in work.terms(request)[:6]:
            hits = plane.knowledge.query(text=term, graph="code", limit=500)
            paths = [entity.get("path", entity.get("source_ref")) for entity in hits]
            times = Counter(path for path in paths if path in known)
            own = [path for path in times if not adapters.is_installed(path)]
            own.sort(key=lambda path: (-times[path], path))
            found += [path for path in own[:8] if path not in found]
        return found[:12]

    work._from_knowledge = from_knowledge
