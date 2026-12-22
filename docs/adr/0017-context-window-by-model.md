# The context limit comes from the model of the latest reply

Status: Accepted

## Decision

The conversation overview reads the context limit from the model name of the reply, not from a setting. Per Claude Code's model configuration (checked 2026-10-18):

- Models up to 4.5 and Sonnet 4.x have 200000 tokens.
- A 4.6 model has 200000 tokens, and 1000000 only with the `[1m]` suffix.
- Opus 4.7 and later, Sonnet 5 and later, Fable and Haiku 5.5 have a native 1000000 window.

Only exact known ids have a limit; a future model or a gateway alias has none.

## Considered

- Reading the limit from the user's Claude Code config: not adopted. A reply may come from a model the config does not name.

## Why

The reply names the model that produced it, so the limit matches what the reply used.

## Notes

Acceptance: A2681b in `scenarios/`. A new model needs a row in the test and the table in code. The code carries no pointer to this record.
