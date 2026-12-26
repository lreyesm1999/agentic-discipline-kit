# Install

One command installs the disciplines into whichever agent tools your repository
already uses. Nothing else is required to start, and no language runtime: both commands
are single executables.

## The one command

```bash
npx agentic-discipline init
```

It detects the tools present in the repository and writes each one's native
format. Run it from the repository root. Node 18+ is the only requirement; the
launcher reuses an `agentic-discipline` already on your `PATH` and otherwise
downloads the build for your platform once and caches it. Builds exist for Linux x64 and
ARM64 (any distribution) and Windows x64; on macOS, [build it](#build-from-source) for now.

That one command is all a normal user runs. It installs the disciplines **and** makes the
control plane operational: the project is adopted, indexed and checked, and the report ends
with `Status: READY FOR AGENTIC EXECUTION`. After that, ask for the work you want done -
there is no second administrative step.

For the rules alone, ask for them: `npx agentic-discipline init --rules-only` records that
choice, and readiness then reads `DEGRADED` rather than pretending orchestration is
available. `--adopt` turns it on later.

The same package also provides `agentic`, the project control plane described in
[docs/v2](v2/README.md). Its commands are for inspecting and steering what the workflow does
on your behalf; they are not steps you have to run to get the guarantees.

Preview it first if you prefer:

```bash
npx agentic-discipline init --dry-run
```

## What lands in your repository

```text
AGENTS.md              read by Codex, Zed, Cline, Aider, Jules and others
agentic.config.json    quality gates, generated for your stack
.agentic/              everything else: disciplines, playbooks, policies, schemas
.agentic/control/      the project's own state: tasks, evidence, checkpoints (gitignored)
```

Two visible files. Everything else lives in `.agentic/`, the way tooling
belongs in `.github/`. Directories for specs, acceptance and artifacts are
created by the phase that needs them, not up front.

## Per-tool install

| Tool | Install | What it receives |
|---|---|---|
| Claude Code | `/plugin marketplace add lreyesm1999/agentic-discipline-kit` then `/plugin install agentic-discipline@agentic-discipline-kit` | 11 skills plus `/spec` through `/retro` slash commands |
| Claude Code (in-repo) | `npx agentic-discipline init` | `.claude/skills/agentic-*/SKILL.md` |
| Cursor | `npx agentic-discipline init` | `.cursor/rules/agentic-*.mdc`, scoped by `globs` |
| GitHub Copilot | `npx agentic-discipline init` | `.github/instructions/agentic-*.instructions.md`, scoped by `applyTo` |
| Windsurf | `npx agentic-discipline init` | `.windsurf/rules/agentic-*.md`, with trigger modes |
| Antigravity | `npx agentic-discipline init` | `.agents/skills/agentic-*/SKILL.md` |
| Gemini CLI | `npx agentic-discipline init` | `GEMINI.md` |
| Codex, Zed, Cline, Aider, Jules | `npx agentic-discipline init` | `AGENTS.md` |
| ChatGPT (web) | `npx agentic-discipline init --adapter chatgpt` | a paste-ready bundle, see below |

Emit a specific set instead of auto-detection:

```bash
npx agentic-discipline init --adapter claude --adapter cursor
```

List everything the compiler supports:

```bash
npx agentic-discipline adapters list
```

## ChatGPT

ChatGPT has no project filesystem, so it is the one tool where you paste rather
than run a command. `--adapter chatgpt` writes a single bundle to
`.agentic/export/chatgpt/agentic-discipline.md`; paste it into a Project's
instructions or a Custom GPT.

Codex is different: its CLI and cloud agents read `AGENTS.md`, which `init`
already writes, so Codex needs no bundle.

## Keeping the surfaces current

Every surface is compiled from `disciplines/` in this repository. After the kit
updates, or after you edit a discipline, recompile:

```bash
npx agentic-discipline adapters sync
```

The command is idempotent, replaces only the region between its managed
markers in shared files such as `AGENTS.md`, and removes generated files for
disciplines that no longer exist.

Each discipline declares two things: what it does (`description`) and when it
applies (`when_to_use`). Tools that support both fields receive them separately;
tools with a single description field receive them combined, so a rule scoped by
`globs` still tells the model when it is relevant.

## The CLI, for gates and CI

The disciplines above are markdown; the deterministic checks are a program.
Install it when you want `quality`, `verify`, `risk` or `evidence`, or to run
`agentic-discipline init` without Node. One line installs both commands,
`agentic-discipline` and `agentic`, for your user:

```bash
# Linux and macOS
curl -fsSL https://raw.githubusercontent.com/lreyesm1999/agentic-discipline-kit/main/scripts/install.sh | sh
```

```powershell
# Windows (PowerShell)
irm https://raw.githubusercontent.com/lreyesm1999/agentic-discipline-kit/main/scripts/install.ps1 | iex
```

It downloads the executables for your platform from the latest release, checks them against the release's `SHA256SUMS` and installs
nothing if the checksum is missing or does not match. No sudo or administrator rights:

| Platform | Installs to | PATH |
|---|---|---|
| Linux x64 and ARM64, any distribution | `~/.local/bin` | prints the line to add when it is missing |
| Windows x64 (and ARM64, under emulation) | `%LOCALAPPDATA%\Programs\agentic-discipline\bin` | added to your user PATH |
| macOS | [build it from source](#build-from-source) | |

The Linux executables are linked statically, so they need no C library; they run on
AlmaLinux 8, Debian 12, Ubuntu 22.04 and Alpine before they are released. Releases up to and
including 2.1.0 need glibc 2.38. The script runs the downloaded executables before it
installs them; when they do not start, it says why and changes nothing.

Options are environment variables, because a piped script takes no arguments:

| Variable | Effect |
|---|---|
| `AGENTIC_DISCIPLINE_VERSION=2.1.0` | install that release instead of the latest |
| `AGENTIC_DISCIPLINE_INSTALL_DIR=<dir>` | put the executables somewhere else |
| `AGENTIC_DISCIPLINE_NO_MODIFY_PATH=1` | Windows only: leave the user PATH alone |
| `AGENTIC_DISCIPLINE_RELEASES_URL=<url>` | a mirror laid out like `.../releases` |

```bash
curl -fsSL https://raw.githubusercontent.com/lreyesm1999/agentic-discipline-kit/main/scripts/install.sh | AGENTIC_DISCIPLINE_VERSION=2.1.0 sh
```

To uninstall what the script installed:

```bash
curl -fsSL https://raw.githubusercontent.com/lreyesm1999/agentic-discipline-kit/main/scripts/install.sh | sh -s -- --uninstall
```

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/lreyesm1999/agentic-discipline-kit/main/scripts/install.ps1))) -Uninstall
```

Prefer to read a script before running it? Download it first, then run the file:
`sh install.sh` or `.\install.ps1`.

Other options: the standalone archives from
[Releases](https://github.com/lreyesm1999/agentic-discipline-kit/releases), a
container built from the repository's `Dockerfile`, or the composite action,
which installs the release it is pinned to on the runner:

```yaml
- uses: lreyesm1999/agentic-discipline-kit@v2.0.0
  with:
    config: agentic.config.json
```

Pin the action to a published release tag; there is no moving major-version tag.

### Build from source

With [Rust](https://rustup.rs) and a C compiler (for the SQLite inside), on any platform:

```bash
cargo install --locked --git https://github.com/lreyesm1999/agentic-discipline-kit adk-cli
```

The Python package `agentic-discipline-kit` ends with 2.1.0. To move from it, uninstall it
with the tool that installed it (`pipx uninstall agentic-discipline-kit`) and install as
above. Projects need no change.

## Generated quality gates

`init` reads your project manifests and generates gates for the detected
stacks. A gate whose command cannot run here - a missing executable, or an npm
script your `package.json` does not define - is written with `required: false`
and a `note` explaining why:

```json
{
  "name": "typescript/lint",
  "command": "npm run lint",
  "required": false,
  "note": "disabled by init: package.json defines no 'lint' script"
}
```

Nothing is ever silently enabled. Review the relaxed gates, wire up the missing
scripts, and promote them to `required` deliberately.

```bash
agentic-discipline doctor --check-tools
```

## Upgrading from an earlier layout

Installations before this release copied `skills/`, `policies/`, `schemas/`,
`templates/`, `config/` and `MASTER_PROMPT.md` into the repository root. To move
them under `.agentic/`:

```bash
agentic-discipline migrate --to 3.0
```

Review the report at `artifacts/payload-migration-report.json`, then delete the
legacy copies:

```bash
agentic-discipline migrate --to 3.0 --prune
```
