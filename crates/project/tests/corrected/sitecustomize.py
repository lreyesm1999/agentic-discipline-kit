"""What 3.0 corrects on purpose in the gates that `init` writes for a Python project.

The tests put this folder first in the path of v2, which loads this module when it starts. So
the two programs are still compared byte by byte, with this difference written in one place.
"""

import shutil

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
