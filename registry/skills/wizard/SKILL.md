---
name: wizard
description: "Create a human-operated setup or cutover wizard for steps that require credentials, dashboards, approvals, migrations, or other actions the agent cannot safely perform. Use when reproducibility and guarded manual execution matter."
disable-model-invocation: true
---

# Wizard

Design the wizard around explicit phases: preflight, input collection, preview, confirmation, execution, verification, and recovery. Validate paths, identifiers, and allowed values before mutation. Mask sensitive input and never read existing secret files to discover values.

Use idempotent commands where possible, show the exact target and consequence before destructive or remote operations, and require confirmation at meaningful boundaries. Write local configuration only to an explicitly approved and ignored path. Capture non-sensitive evidence of success and provide rerun and rollback instructions.

Generate the script appropriate to the user's environment. Do not execute the wizard unless the user separately authorizes that operation.
