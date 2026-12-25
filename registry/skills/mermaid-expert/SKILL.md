---
name: mermaid-expert
description: "Create or repair Mermaid diagrams with valid syntax, stable IDs, safe labels, and an appropriate diagram type. Use when a Markdown diagram must explain relationships, ownership, branching, or sequence."
disable-model-invocation: true
---

# Mermaid Diagrams

Use the smallest diagram that makes a material relationship easier to understand.

## Workflow

1. State the question the diagram answers and choose the matching form: flowchart for structure or flow, sequence for interactions, state for lifecycle, class or entity relationship only when those semantics matter.
2. Separate stable machine IDs from quoted human labels. Keep identifiers simple and escape labels containing punctuation or syntax characters.
3. Limit each diagram to one concern and one readable direction. Split dense graphs instead of shrinking text or crossing many edges.
4. Preserve terminology and boundaries from the source material; do not invent components merely to make a diagram symmetrical.
5. Render in the target viewer and repair syntax, unsupported features, contrast, and layout. A syntactically valid diagram is not complete if it is unreadable or misleading.

Use `documentation` for the surrounding narrative and document hierarchy. Prefer prose or a table when the relationship is simpler there.
