# Headroom integration policy

Use this reference only when configuring or reviewing a Headroom integration.

## Boundaries

- Keep Headroom outside SkillMesh's required runtime dependencies. A project opts into installation and execution separately from installing this skill.
- Default to local cache mode and the smallest payload scope. Set a bounded retention period and restrict cache permissions to the current user or service account.
- Compress tool outputs after the tool returns and before they enter the model context. Never place the compressor between the user or system instructions and the model.
- Preserve raw evidence for security, compliance, destructive operations, migrations, and financial calculations unless the workflow proves lossless reconstruction.
- Require contextual compression and retrieval as a pair: any omitted detail needs an identifier and a tested retrieval path.
- Use one response-shaping authority. When `engineering-simplicity` or another concise-output policy is active, leave Headroom's output shaper disabled to prevent competing transformations.
- Treat learned recommendations as proposals. Run learning in dry-run mode, review the diff, and place accepted project-specific guidance in a SkillMesh override or project context. Do not let an external learner edit managed skill directories.
- Fail open on optimization errors: bypass Headroom, preserve the original output, and surface a concise diagnostic.
- Bound both compressed request size and decompressed expansion before buffering. Reject oversized or suspiciously expanding bodies instead of relying on the compressed byte count; exercise a high-ratio archive case in proxy tests.
- Give request reading, decompression, upstream connection, and upstream write phases explicit limits. A stalled upstream write must time out independently and release its resources without converting a partial exchange into success.

## Verification gate

Exercise representative small, medium, large, over-limit, high-expansion, and stalled-upstream payloads. Verify critical-field retention, retrieval of omitted evidence, stable ordering when it matters, cache isolation, phase-specific timeouts, latency, cleanup, and bypass behavior. Record the compressor version and configuration with the benchmark so later changes are comparable.
