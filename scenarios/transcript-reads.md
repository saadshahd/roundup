# Transcript reads

Module: `crates/agents` (`src/events.rs`, `src/links.rs`, `src/claude_code/printed.rs`, `src/claude_code/overview_cache.rs`, `src/guard/marks.rs`) and `crates/rupd` (`src/queue.rs`). Ids: TR8929a–TR8929h. Work order: [#8929](https://github.com/saadshahd/roundup/issues/8929), blocked by [#8927](https://github.com/saadshahd/roundup/issues/8927) (`scenarios/file-event-stream.md`). Terms: Daemon, Agent, Rail, Printed command, Hook, Event (`GLOSSARY.md`). Principles: P10 (idle cost). Rule 7 holds.

Each Agent's transcript is read once, from where the last read stopped, when the file-event stream reports a change to it or a Hook signal for that Agent arrives. The stored offset replaces the 500 ms poll and the caches that re-derived what was read. What a transcript shows does not change; the one contract change is TR8929e: each overview and Printed command list carries `read_at`. The test names below are implementation acceptance, not claims that tests exist.

## Checks on main

1. `crates/agents/src/claude_code/overview_cache.rs` (`POLL`, `OverviewCache`), `crates/agents/src/claude_code/printed.rs` (`PrintedCache`), `crates/agents/src/events.rs` (the transcript scan and its watch), `crates/agents/src/links.rs`: the tailers and caches this work replaces; their existing tests keep passing on reads the signal starts.
2. `crates/rupd/src/queue.rs` (`memory.running`) and `crates/agents/src/guard/marks.rs` (`Marks.seen`): each is deleted only where a writer-updated value (the offset, a flag in the Agent's record) replaces it in the same step.
3. `scenarios/perf.md`, rule 7 and `docs/perf.md`: the Daemon budgets stay.

**TR8929a a transcript is read from its stored offset, on a signal.** Given an Agent whose transcript the Daemon has read to byte N, when the stream reports a change to that file or a Hook signal for that Agent arrives, then the Daemon reads only the bytes after N, once for the signal, and stores the new offset with the Agent. A transcript that shrank or was replaced is read whole once. Tests: `tr8929a_a_signal_reads_only_bytes_after_the_stored_offset`, `tr8929a_a_replaced_transcript_is_read_whole_once` (`crates/agents/tests`, counting bytes read through the reader's seam).

**TR8929b an idle Daemon reads no transcript and fires no transcript timer.** Given 10 idle Agents and no change to any transcript for 10 minutes (fake clock), then the Daemon reads 0 transcript bytes and fires 0 timers for transcripts: the 500 ms poll no longer exists. Tests: `tr8929b_ten_idle_agents_read_zero_bytes_in_ten_minutes`, `tr8929b_no_transcript_timer_is_armed_when_idle` (`crates/agents/tests`, fake clock).

**TR8929c a read costs what was appended, not the transcript's size.** Given a transcript of 100 MB and one of 1 MB, when one line is appended to each, then the bytes read for each are equal (the appended line's). After a Daemon restart each transcript reads only bytes after its stored offset. Tests: `tr8929c_a_line_costs_the_same_in_100_mb_and_1_mb`, `tr8929c_a_restart_reads_only_after_the_stored_offset` (`crates/agents/tests`, fixtures generated, never committed).

**TR8929d the Rail and printed commands equal a fresh full read.** Given 10 Agents and 1000 lines appended across them in any interleaving, when the reads settle, then each Agent's Rail overview, its Printed commands, its links and its guard marks equal what a fresh full read of its transcript gives, with `OverviewCache` entries, `PrintedCache` entries, `memory.running` and `Marks.seen` deleted where the offset or an Agent flag replaces them. Tests: `tr8929d_a_thousand_appended_lines_equal_a_fresh_full_read` (`crates/agents/tests`), `tr8929d_the_running_count_follows_the_agent_flag` (`crates/rupd/tests`, real Daemon, fake `claude`, reading the Rail through public RPC).

**TR8929e a transcript copy shows its age.** Given the App or the Daemon shows a copy of a transcript's content (an overview, a Printed command list), when it is shown, then it carries the time of the read it came from, so a reader can tell how old it is. Policy: the form of the age follows `docs/design-system.md`; the then-clause is proved by `tr8929e_a_copy_carries_the_time_of_its_read` (`crates/agents/tests`).

**TR8929f observer: idle CPU falls.** Policy, no test: the PR that implements TR8929a to TR8929e states idle CPU before and after, as process CPU-time deltas over 30 minutes for every roundup process and the children it starts, never `ps` %CPU or `rup busy` alone; the fall equals the share the tailers used.

**TR8929g the caches live in the Project data folder, never beside `rup`.** Given a Launcher whose `rup` sits in a read-only folder (an installed App's `Contents/MacOS`), when the Daemon reads transcripts and then restarts, then it writes no file in the folder holding `rup`, stores each Agent's read cache under the Project data folder, and the restart reads only the bytes after the stored offset; two Projects run by the same App keep separate caches for the same Agent id. The `rup` path (A43) is unchanged. Test: `tr8929g_a_restart_reads_after_the_offset_with_rup_in_a_read_only_folder` (`crates/agents/tests`, real Launcher, `rup` in a read-only temp folder).

**TR8929h a Message written to an Agent's inbox rereads only what the transcript gained.** Given an Agent whose transcript the Daemon has read to byte N, when a Message is written to its inbox and Claude Code records the entry after byte N, then the next scan reads from N, reports that Message's id once, and rereads no byte before N (the receipt of an earlier Message is not reported again). Test: `tr8929h_a_rescan_after_a_write_reads_only_what_the_transcript_gained`, in `crates/agents/src/events/watch_tests.rs`.

## Not

- Change what a transcript shows.
- Read or cache Claude Code's own files beyond the transcripts already read.
