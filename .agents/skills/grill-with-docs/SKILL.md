---
name: grill-with-docs
description: A relentless interview to sharpen a plan or design, which also creates docs (ADR's and glossary) as we go.
disable-model-invocation: true
---

Resolve open design questions before writing scenarios, and capture domain language (`GLOSSARY.md`) and non-obvious decisions (`docs/adr/`).

1. Walk each branch of the behavior (states, failure paths, edge inputs, seams) until no ambiguity remains. In an interactive session, ask the user one question at a time; in a CI loop run, resolve from `GLOSSARY.md`, `PRINCIPLES.md`, and existing scenarios (stopping only on an unresolved product decision).
2. Invoke `domain-modeling` whenever new code terms, user labels, or architectural trade-offs surface.
