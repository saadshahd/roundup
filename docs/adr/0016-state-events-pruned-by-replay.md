# STATE_EVENTS drops an event only when replay proves it redundant

Status: Accepted

## Decision

A hook event may leave `STATE_EVENTS` (`crates/agents/src/claude_code/launch.rs`) only when both checks hold for every fixture:

- Removing every occurrence of its Signal from the fixture's payload stream leaves the replayed Kind sequence unchanged. This runs against every `spikes/hooks-state/log*.jsonl` fixture and the payload sequence of D2.
- For every run that also has a `screen*.jsonl` title capture (RUN1 to RUN7 in `title.rs`), removing the Signal from the interleaved Signal-and-Title timeline leaves the replayed Status sequence byte-for-byte unchanged. `log.jsonl` has no title capture and is checked by Kind alone.

The test H15 checks this rule against `STATE_EVENTS` itself, not a copy, and asserts that no event is prunable. `STATE_EVENTS` keeps `PreToolUse`.

## Considered

- Pruning by hand from reading the payloads: not adopted. A person cannot see which Signal a title-driven Status depends on.
- Replaying by Kind only: not adopted. It once called `PreToolUse` prunable, because it only repeats the Kind `UserPromptSubmit` already set. With titles, dropping it changes the star hold A2 reads.

## Why

The Status a user sees comes from Signals and titles together. Only a replay of both shows that dropping an event changes nothing.

## Notes

Acceptance: H15, A1, A2 in `scenarios/`. The code carries no pointer to this record.
