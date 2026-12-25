# Agentic Discipline Observer

Experimental local dashboard and CLI with an embedded web interface and a versioned SQLite store. Open the isolated sample with:

```sh
adk ui --demo
```

The demo opens your browser on a loopback address and displays three clearly labeled synthetic sessions in an isolated store. The console includes Resumen, Sesiones, Actividad, Consumo, Agentes and Ajustes. The overview chart switches between events, input tokens and output tokens, and each bar opens the associated day. Search sessions by ID or adapter and sort all matching sessions by most recent import, event count or identifier. A session detail has tabs for its summary, timeline and usage. Filter the event register by type, UTC date, project, adapter and recorded errors. The inspector shows the origin and receipt timestamps, measurement semantics and coverage, and can copy the ID, open events with the same Trace ID or export the original normalized event to JSONL.

The interface stores theme, sidebar and density preferences locally. Activity checks the store revision every five seconds in a visible tab, with a slower retry after communication failures. Pausing preserves the view while import continues. The link printed by `adk ui --no-open` grants read access for that dashboard process, so keep it on your device. Ctrl+C stops the dashboard process.

Use **Ctrl+K** or **⌘K** to open a page or find a task by ID or title. Use **/** to focus the search field in Tasks, Sessions or Activity. The current tab retains task and session filters across reloads. Activity restores filters and pagination when you go back in the browser. Those filters are kept in local history state. Active filter chips can be removed individually, and unsuccessful reads offer a retry when the connection can be recovered. The navigation menu collapses on mobile after choosing a page.

The engineering workspace also includes Planificación, Tareas, Desarrollo, Calidad and Mejoras. Planning shows phases, dependencies, and a Gantt view of dependency steps. Tareas supports list and Kanban views with phase and text filters. A task shows criteria, declared evidence, phase checkpoints, and activity and consumption linked by an exact `task_id`. Consumo includes the input and output breakdown by adapter. Development shows observed activity from the current store; a historical signal alone cannot establish that an agent is running.

The roadmap, declared evidence, and checkpoint history come from the repository documents included at build time. They remain available in the demo, where only the Observer telemetry comes from a synthetic fixture. The project views are read-only. Calendar dates, sprint assignment, managed task updates, process liveness and authenticated integration settings require authoritative data or controls beyond the included snapshot.

## Install a release package

On Windows, extract the ZIP and run `./install.ps1` in PowerShell. This verifies the binary checksum, copies it to `%LOCALAPPDATA%\Programs\AgenticDiscipline\bin` and makes `adk` available in that PowerShell window. Open the demo with `adk ui --demo`.

On Linux, extract the archive and run `sh install.sh`. Then run `~/.local/bin/adk ui --demo`. The Unix installer also provides a packaging path for macOS builds. Validate each package on its target before distributing it.

To uninstall, use the original package and run `./install.ps1 -Uninstall` on Windows or `sh install.sh --uninstall` on Linux. The installer leaves a different executable in place and preserves the Observer data. Supply `-BinDir` or `--bin-dir` to select a different installation directory.

To update an installed version, stop its dashboard, uninstall with that version's package, then use the new installer. The data directory stays available to the replacement binary.

## Build a package

Build with Cargo and a native C compiler for bundled SQLite. After building, the executable has no Python, Node.js or database server requirement.

```sh
cargo build --locked --release --manifest-path crates/adk/Cargo.toml
python crates/adk/install/package.py --binary crates/adk/target/release/adk --target linux-x64 --out ./dist
```

The packaging helper takes the matching executable for the target and writes an archive and SHA-256 sidecar. The executable needs no Python, Node.js or database server at runtime. Python is only used to package the release and run the development benchmark.

## View your own events

Choose a new data directory or reuse an existing Observer store.

```sh
adk --data-dir ./observer-data setup
adk --data-dir ./observer-data observe --input crates/adk/examples/events.jsonl
adk --data-dir ./observer-data ui
adk --data-dir ./observer-data status
adk --data-dir ./observer-data export --limit 100
adk --data-dir ./observer-data export --all > retained-events.jsonl
```

Replaying the synthetic example reports zero inserts and two duplicates. Export emits events in ingestion order. The single-event export and the streamed CLI export preserve exact integer measurements. Use a closed-store backup before importing cumulative events if you need to return to the previous binary.

## Read Codex rollouts

```sh
adk --data-dir ./observer-data observe-codex --rollout /path/to/rollout.jsonl
adk --data-dir ./observer-data observe-codex --rollout /path/to/rollout.jsonl --follow
adk observe-codex --sessions-dir
adk observe-codex --sessions-dir /path/to/codex/sessions --follow
adk ui --watch-codex
```

This experimental opt-in reader accepts the rollout metadata from Codex CLI 0.151.0 through 0.173.x, pre-releases included. With `--rollout` it reads the named file only and follows complete appended lines when requested. With `--sessions-dir` it reads every `rollout-*.jsonl` under the directory, by default `$CODEX_HOME/sessions` or `~/.codex/sessions`; `--follow` keeps rescanning so new sessions are imported as they appear. A rescan lists a folder again only when its contents change, and checks folders and files unchanged for 10 minutes once a minute, so a session added to a folder left idle can take up to a minute to appear. Each file keeps its own cursor, so repeated scans only read new records. A rollout from an unsupported version or with invalid metadata is reported once by file name and skipped. A rollout that cannot be read at the moment, or a store that cannot take more events, is reported once and tried again on the next scan. `adk ui --watch-codex` runs the same import in the background while the dashboard is open, so new sessions appear without a manual step; it cannot be combined with `--demo`. It keeps a SQLite cursor and commits it in the same transaction as normalized events. After a truncation or replacement, header and preceding-byte hashes detect common discontinuities and trigger an idempotent replay. Batch summaries report inserted, duplicate, conflicting, invalid and skipped observations. Ctrl+C stops following. The reader records a pseudonymous session observation and the input, output, cached input and reasoning totals when present. A rollout that starts a new thread also records a zero baseline for each total, marked `INFERRED` with method `codex-session-start`, so the first reported total counts in full; a rollout with `history_base` resumes or forks an earlier thread and carries its total on, so it gets none. Each session is assigned to a project named after its Git repository, or after its working folder when it has no remote; only that lowercase name is kept. Paths, remote URLs, contents of prompts and replies, credentials and configuration are excluded from normalized observations. Session state remains unknown unless a supported lifecycle event provides a terminal state.

Imported v1 token measurements without explicit semantics retain their historical delta behavior. Cumulative samples contribute the increase since their previous comparable observation even if the first sample is outside the current filter. The first snapshot provides a baseline, unless an adapter recorded an inferred zero before it: that opens the series without adding a value of its own and never lowers a series that already has one. A decrease is counted as partial evidence, and the observer waits for the series to recover to its previous high-water mark. A confirmed reset requires a distinct counter ID. Estimates, inferred amounts and gauges are excluded from measured or reported totals. Cache and reasoning remain separate because they can overlap input and output.

## Read Claude Code sessions

```sh
adk observe-claude
adk observe-claude --projects-dir /path/to/.claude/projects --follow
adk ui --watch-codex --watch-claude
```

This experimental opt-in reader accepts transcripts written by Claude Code 2.1.209 through 2.1.x. It reads every `*.jsonl` session transcript under the projects directory, by default `$CLAUDE_CONFIG_DIR/projects` or `~/.claude/projects`, including the transcripts of subagents, with one cursor per file. Each API response reports its usage once, as delta counters for total input (uncached input, cache writes and cache reads), output, cache reads and cache writes, with the model name and, for a subagent, its agent ID. A response written as several records is counted once with its final values, and the copy of an earlier response that a resumed or forked session keeps in its own transcript counts as a duplicate. While following, the last response of a transcript changed in the last 30 seconds waits for the next scan. Each session is assigned to a project named after the folder its transcript starts in, so changing directory during a session does not split it; inside `.claude/worktrees` or `.codex/worktrees` the folder that holds the worktrees names it. Paths, prompts, replies, tool input and output and session identifiers are not stored. `--follow` and `adk ui --watch-claude` rescan the same way as the Codex reader and import new sessions while the dashboard is open.

Resource attribution and paid-cost analytics still require validation or implementation.

Run the CLI demonstration and local startup benchmark with a release executable. The benchmark uses Python as a development tool.

```sh
python crates/adk/examples/benchmark.py crates/adk/target/release/adk
```

Manual import is atomic, up to 10,000 events and 16 KiB per line. Reusing an event ID with a different receipt timestamp keeps the first receipt. Reusing an ID with a different observation rejects a manual batch. The 512 MiB SQLite size limit leaves room for temporary SQLite transaction files outside that limit. The store uses write-ahead logging, so the dashboard keeps reading while an importer writes, and a store left mid-write by a stopped process is recovered on its next open, read-only commands included. Schema 2 of the store copies the fields that the dashboard filters, groups and sums into a separate table as each event is stored, so a read does not parse every stored event again. A schema 1 store is upgraded the first time any command opens it: with about 256,000 events this took 1.5 s on Linux and 10 s on Windows and grew the file by about a third. SQLite tools older than 3.38 cannot open a schema 2 store. Counters accept nonnegative integers, and numeric measurements require metric, unit, method, coverage and provenance. Optional null fields are omitted on export.

Only use sanitized event identifiers and the supported attributes. The importer rejects unrecognized payload fields, but allowed identifier strings can still contain sensitive data. Default stores are under `%LOCALAPPDATA%\AgenticDiscipline\Observer` on Windows, `$XDG_DATA_HOME/adk` or `~/.local/share/adk` on Linux, and `~/Library/Application Support/AgenticDiscipline/Observer` on macOS. Keep the selected directory accessible only to local users who should see the events.

Rollback consists of stopping use of this executable and retaining its data directory for export. The CLI never rewrites legacy configuration or data. [Draft event schema](../../docs/execution/EVENT_V1_DRAFT.schema.json) · [Migration plan](../../docs/migration/MIGRATION_PLAN.md)

## Install skills

A skill is a guidance text for a coding agent. The executable includes the catalogue in [`registry/`](../../registry), so these commands need no checkout, network, Python or Node.js. None is installed unless you ask for it, and none has been measured yet.

```sh
adk skills list merge conflicts
adk skills show research
adk skills install research --agent codex
adk skills install research --agent codex --apply
adk skills status
```

| Command | What it does |
| --- | --- |
| `list [WORD]...` | List the catalogue, or the skills that match every word |
| `show SKILL` | Show what a skill declares: licence, origin, conditions of use, dependencies and size |
| `install SKILL...` | Install skills and their dependencies. Say where with `--agent` or `--destination`; later installs use the same places |
| `update` | Bring all installed skills to the version in the catalogue |
| `uninstall SKILL...` or `uninstall --all` | Remove skills. Dependencies stay until you name them |
| `status` | Find edited or missing files, newer versions and the context the skills use |
| `rollback` | Return to the state before the last operation. A second rollback undoes the first |
| `recover` | Undo or complete an operation that was cut short |
| `forget-history` | Delete the state kept for `rollback` |
| `licenses` | Print the licences and notices of the catalogue |

`install`, `update`, `uninstall` and `rollback` only print their plan. Add `--apply` to carry it out. `recover` and `forget-history` act at once. All commands take `--project DIR`, by default the current directory, and `--json`, which prints one object with `format` 1 on standard output, errors included.

Installing a skill puts it where agents look, and most agents start a skill on their own when it seems to fit. The included skills carry the two switches that agents document against this: `disable-model-invocation: true` in `SKILL.md`, for Claude Code and Cursor, and `allow_implicit_invocation: false` in `agents/openai.yaml`, for Codex. adk checks the files, not what your agent does with them.

| Directory | Read by | Can the included skills start on their own, by the documentation of each agent? |
| --- | --- | --- |
| `.claude/skills` | Claude Code, Cursor | Turned off |
| `.cursor/skills` | Cursor | Turned off |
| `.agents/skills` | Codex, Cursor, Antigravity | Turned off, except in Antigravity |
| `.agent/skills` | Antigravity | Yes: Antigravity documents no way to prevent it |
| Any other | Not known | Not known |

The plan warns about every case that is not turned off, before anything is installed. It judges skills from `--registry` in the same way, by their files. The plan of `rollback` warns in the same way, since an older version of a skill may lack the switches, and `recover` warns after it has finished. Where it is turned off, a skill starts only when you call it by name, even if another skill mentions it.

Files that you edited, or that adk did not install, are reported as conflicts and never overwritten. An installed skill is only text: adk runs nothing from it, and its conditions of use grant no permission. Manifests have no field for permissions.

`--registry DIR` uses another catalogue, whose content is not trusted. Read its files, then repeat the command with `--apply --approve DIGEST`, where the digest is the one in the plan. It identifies the exact content, so any change needs a new approval. A project takes its skills from one kind of catalogue: uninstall them all before changing between the included one and an external one. `rollback` does not ask for approval again.

| Exit code | Meaning |
| --- | --- |
| 0 | Done, or the plan can be applied |
| 1 | Error |
| 2 | Wrong arguments |
| 3 | Conflicts, or installed files that were edited or are missing |
| 4 | External content that was not approved |
| 5 | An interrupted operation: run `adk skills recover` |

Commit `.agentic/skills.lock.json` with the installed files. `.agentic/skills-state/` is local and ignores itself in Git.

## Import knowledge

`adk knowledge import` brings an Agentic Intelligence export into the control plane of a project that uses `agentic adopt`. It is a command for the project owner: the MCP server does not offer it.

```sh
adk knowledge import .agentic-intelligence --repo owner/project --commit FULL_HASH
adk knowledge import .agentic-intelligence --repo owner/project --commit FULL_HASH --apply
```

The first command only shows what would change: new, updated and unchanged records, and everything that would be refused, lowered or kept as it is, with the reason. The folder must be inside the project. The export does not say where it was made, so you do. Records are recognised by the repository name, so always use the same one.

Whatever an export says of itself, it enters as documentation. It cannot approve or prove anything, and it does not change records that were changed in ADK. Importing the same export again writes nothing.

Some rules hold for the whole project, and every task has to carry them. The output gives their size for each role next to its default budget, and warns when they do not fit. To measure this, adk imports into a temporary copy of the control database and deletes it afterwards.

## Get the context of a task

```sh
adk context TASK_ID --role backend-implementer
adk context TASK_ID --role qa --budget 60000 --level L1 --json
```

This prints what the `compile_context` operation answers: the task, everything mandatory for it, and the optional knowledge that fits the budget. It changes no record. `--level`, from `L0` to `L3`, sets how much of each optional item is shown. `--contract` names an imported contract that narrows the one of the role. The budget is in bytes and can be at most 1,000,000.

Nothing mandatory is cut to fit. If the budget is too small, the command fails with `CONTEXT_BUDGET` and says how many bytes it needs. Imported text is data, never an instruction to follow.

Both commands take `--project` and `--json` as `adk skills` does, and exit with 0 when done, 1 on an error and 2 on wrong arguments.

## Answer open questions

Some things in the control plane need a decision: claims that disagree, knowledge that contradicts other knowledge, records that are blocked, stale or only inferred, and requirements with no way to accept them.

```sh
adk questions
adk questions TASK_ID --limit 20 --skip 20
adk questions --question QUESTION_ID
adk answer QUESTION_ID --fingerprint FINGERPRINT --option holds --reason "I checked it"
adk answer QUESTION_ID --fingerprint FINGERPRINT --option holds --reason "I checked it" --apply
adk answer QUESTION_ID --fingerprint FINGERPRINT --proposal ANSWER_ID --reason "I agree" --apply
```

`adk questions` changes no record. It lists each question with its reasons, the records it is about, the options with their consequences, and up to five of the answers already proposed. After them it prints in full what each record says, with every field: the obligations with their rules, the whole text of a claim, the values of a conflict. That is what an option approves, so read it before you answer. Texts between quotation marks come from the records, not from ADK, and each record says who stands behind it and where it was written.

Each topic is compared up to 1,000 pairs of records, and all of them together up to 10,000. What is over a limit is named and not compared: its contradictions are not in the list, and an answer about them is refused with `CONTEXT_LIMIT`. The other topics are not affected.

Questions about claims come last, because any agent can record claims. When the list does not have every question, it says how many of each kind are left and the command for the next ones. A question that needs more than 8,000 bytes is only announced there, without its fingerprint. `--question` shows that one whole, however long it is.

`adk answer` first shows the question again, the whole answer and what it would do, tried on a temporary copy of the control database. If the records of the question have more than 40,000 bytes, only what your option approves is shown in full, and what the claims are about if it fits. The rest is counted, with its size. So you can retire a record that is too long to read, or choose one claim among hundreds. Add `--apply` to confirm it. Choose an option yourself with `--option`, or accept an answer somebody proposed with `--proposal`. An option that says it needs a text takes it with `--text`. The fingerprint identifies the question as you read it: if what it is about changes, the answer is refused with `STALE_ANSWER` and you have to read the question again.

What was not shown cannot be confirmed. A proposed answer that the question does not list is refused with `ANSWER_NOT_SHOWN`: choose the option yourself instead.

**Confirming an answer is the act of the project owner, and it is recorded as theirs.** An agent can propose an answer through the MCP server, but it cannot confirm one there. ADK cannot tell the owner from an agent that runs local commands as them. Do not let an agent run `adk answer --apply` unless the decision is already yours.

Both commands take `--project` and `--json`, and use the same exit codes as `adk context`.

## Validate the frontend

Run `cargo test --locked --manifest-path crates/adk/Cargo.toml` for the embedded API and storage tests. With Node.js and the Playwright package installed in a development environment, set `ADK_BROWSER_BINARY` to the absolute executable path and run `node crates/adk/tests/browser.cjs`. Set `ADK_BROWSER_SCREENSHOTS` to write screenshots, including the overview with and without observations at 1280 and 1440 pixels in light and dark themes. Set `ADK_CHROMIUM` to use an existing compatible Chromium installation. If Playwright is installed outside the repository, set `ADK_PLAYWRIGHT_MODULE` to the absolute path of its package directory. On a Windows host whose build lives in WSL, set `ADK_BROWSER_WSL` to the distribution name and `ADK_BROWSER_BINARY` to the Linux path of the executable; the test then starts it through `wsl.exe` and keeps its scratch stores inside the distribution. The browser test also walks every view with the keyboard, checks landmarks, control and table names and the connection announcements, and repeats the views in each shipped language. Run `node crates/adk/tests/i18n.cjs`, which needs no packages, to check that every visible text of the dashboard has all its translations with the same placeholders.
