# sim

Plays one day of roundup's real Daemon in a pretend world, harms it at a chosen effect, and rules on every order.
Run: `cargo build -p sim -p sim-shim -p rupd -p rup`, then `sim run|sweep|search --help`. Needs Linux and root.

`--team codex,claude` puts the first agent of the story on Codex and all others on Claude Code; also `opencode` and `agy`.
With `--habits` and no `--team`, the seed chooses the two; without either, all run Claude Code.

- **A new story.** Write `pub async fn my_story(town: Rc<Town>)` in a file of `src/flow/`. Act through `User` (`src/user.rs`); an agent does
  the `Act`s (`src/town.rs`) listed in `then` of the order it receives. Each order needs a sentence that no other contains: `Town::deck`
  draws one. Add the story to `Scenario`, `STORIES` and `play` in `src/flow.rs`; `mixed` then plays it beside others.
- **A new fault.** Add it to `Harm` in `src/fate.rs`; the compiler asks for its name, its `plan` (an `Action` of `src/faults.rs`) and its
  plain words. If the world has to act too (reopen the App, wake the Mac), park the Daemon and act in `src/fate.rs`, as `Quit` does.
- **A new engine.** Add it to `Engine` in `src/engine.rs`; the compiler asks for its program and its `live` function. `src/model.rs` thinks and
  acts, `src/process.rs` is its process, `src/composer.rs` its prompt line. Each thing that it does gets a row in `CALIBRATION.md`.
- **A new kind of order.** Add it to `Kind` in `src/ledger.rs`, and to `Order::message` if roundup names a Message for it. The giver calls
  `Town::give`, then `Town::answer` with exactly what roundup said; the model calls `Ledger::reach` when a turn starts on it (`src/model.rs`
  does so for all text). If it may come at a wrong time, set `flaw` of its `Reach`; the clock on the wall runs on while the Mac sleeps.
  Add it to `SPOKEN` in the tests of `src/judge.rs`, or give it a rule and a test if "once" or "shown as dropped" means something else for it.
- **Long random runs.** `sim search --scenario mixed --habits --faults kill-before,quit,disk-full --count 3 --seeds 1..100 --out <folder>`.
- **Before you believe a failure**, look up in `CALIBRATION.md` what the pretend program does and whether a
  recording backs it. Text on a screen comes from `src/trace.rs`.
