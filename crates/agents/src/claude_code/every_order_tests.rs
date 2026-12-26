//! Drives the real adapter through every order of events that `world` allows, and compares
//! the Status it shows with who is really waited on (U8030a, U8030d, A7180d, DCL3).
//! Each `Open` row is a known wrong Status with its shortest order. A fix makes its row
//! fail here: take the row out. An order that goes wrong in a new way fails too.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

mod explorer;
mod recorded;
mod world;

use std::collections::{BTreeMap, BTreeSet};

use explorer::{Class, Seen, Wrong, explore};
use world::Limits;

const NOW: Limits = Limits {
    helpers: 0,
    shell: false,
    reopens: false,
    interrupt_hook: true,
};

type Open = (Wrong, &'static str, &'static str);

const ONE_AGENT: &[Open] = &[
    (
        Wrong::HiddenQuestion,
        "Stops { asking: true, star: BeforeRead }",
        "Prompt > ShellStarts > Stops { asking: false, star: BeforeStop } > ShellEnds > Notified > Stops { asking: true, star: BeforeRead } > Settles [Idle]",
    ),
    (
        Wrong::Over,
        "Allows(Main, StarFirst)",
        "Prompt > ToolStarts(Main) > Asks(Main, StarFirst) > Allows(Main, StarFirst) > Settles [NeedsYou]",
    ),
];
const SUBAGENTS: &[Open] = &[
    (
        Wrong::HiddenDialog,
        "ApiFails",
        "Prompt > HelperStarts { hook_first: true } > ToolStarts(Helper(0)) > Asks(Helper(0), StarFirst) > ApiFails > Settles [Error]",
    ),
    (
        Wrong::HiddenDialog,
        "Notified",
        "Prompt > HelpersStart > ToolStarts(Helper(0)) > Asks(Helper(0), StarFirst) > HelperEnds { at: 1, rests: false } > Notified > Settles [Working]",
    ),
    (
        Wrong::HiddenDialog,
        "RoundupStops with a dialog open",
        "Prompt > HelperStarts { hook_first: true } > Asks(Main, Question) > ToolStarts(Helper(0)) > Asks(Helper(0), Behind) > RoundupStops > Settles [Idle]",
    ),
    (
        Wrong::HiddenDialog,
        "Stops",
        "Prompt > HelperStarts { hook_first: true } > ToolStarts(Helper(0)) > Asks(Helper(0), StarFirst) > Stops { asking: false, star: BeforeStop } > Settles [Working]",
    ),
    (
        Wrong::Over,
        "Allows(Helper, Behind)",
        "Prompt > HelperStarts { hook_first: true } > Asks(Main, Question) > ToolStarts(Helper(0)) > Asks(Helper(0), Behind) > Answers > Allows(Helper(0), Behind) > Settles [NeedsYou]",
    ),
    (
        Wrong::Over,
        "Allows(Helper, RequestFirst)",
        "Prompt > HelperStarts { hook_first: true } > ToolStarts(Helper(0)) > Asks(Helper(0), RequestFirst) > Allows(Helper(0), RequestFirst) > Settles [NeedsYou]",
    ),
    (
        Wrong::Over,
        "Allows(Helper, StarFirst)",
        "Prompt > HelperStarts { hook_first: true } > ToolStarts(Helper(0)) > Asks(Helper(0), StarFirst) > Allows(Helper(0), StarFirst) > Settles [NeedsYou]",
    ),
    (
        Wrong::Over,
        "Denies(Helper)",
        "Prompt > HelperStarts { hook_first: true } > ToolStarts(Helper(0)) > Asks(Helper(0), StarFirst) > Denies(Helper(0)) > Settles [NeedsYou]",
    ),
    (
        Wrong::Over,
        "RoundupStops",
        "Prompt > HelperStarts { hook_first: true } > ToolStarts(Helper(0)) > Asks(Helper(0), StarFirst) > RoundupStops > Settles [NeedsYou]",
    ),
];
const REOPENED: &[Open] = &[
    (
        Wrong::HiddenDialog,
        "DaemonReopens with a dialog open",
        "Prompt > HelperStarts { hook_first: true } > Asks(Main, Question) > DaemonReopens > ToolStarts(Helper(0)) > Settles [Working]",
    ),
    (
        Wrong::Over,
        "Allows(Main, RequestFirst)",
        "Prompt > ToolStarts(Main) > Asks(Main, RequestFirst) > DaemonReopens > Allows(Main, RequestFirst) > Settles [NeedsYou]",
    ),
];
const NO_INTERRUPT_HOOK: &[Open] = &[(
    Wrong::Over,
    "Denies(Main)",
    "Prompt > Asks(Main, Question) > Denies(Main) > Settles [NeedsYou]",
)];

/// Only orders longer than the quick tests go.
const LONGER: &[Open] = &[(
    Wrong::Over,
    "Allows(Main, Behind)",
    "Prompt > HelperStarts { hook_first: true } > ToolStarts(Main) > ToolStarts(Helper(0)) > Asks(Helper(0), StarFirst) > Asks(Main, Behind) > RoundupStops > Allows(Main, Behind) > Settles [NeedsYou]",
)];

/// One hook is lost, comes one act late, or comes twice. No order goes wrong when it comes
/// twice in a row.
const FAULTS: &[Open] = &[
    (
        Wrong::HiddenDialog,
        "AgainLate PostToolUse",
        "Prompt > Asks(Main, Question) > Answers (AgainLate PostToolUse) > Asks(Main, Question) > Settles [Working]",
    ),
    (
        Wrong::HiddenDialog,
        "AgainLate Stop",
        "Prompt > HelperStarts { hook_first: true } > ToolStarts(Helper(0)) > Stops { asking: false, star: BeforeStop } (AgainLate Stop) > Asks(Helper(0), StarFirst) > Settles [Working]",
    ),
    (
        Wrong::HiddenDialog,
        "AgainLate UserPromptSubmit",
        "Prompt (AgainLate UserPromptSubmit) > Asks(Main, Question) > Settles [Working]",
    ),
    (
        Wrong::HiddenDialog,
        "Late PostToolUse",
        "Prompt > Asks(Main, Question) > Answers (Late PostToolUse) > Asks(Main, Question) > Settles [Working]",
    ),
    (
        Wrong::HiddenDialog,
        "Late Stop",
        "Prompt > HelperStarts { hook_first: true } > ToolStarts(Helper(0)) > Stops { asking: false, star: BeforeStop } (Late Stop) > Asks(Helper(0), StarFirst) > Settles [Working]",
    ),
    (
        Wrong::HiddenDialog,
        "Late StopFailure",
        "Prompt > HelperStarts { hook_first: true } > ToolStarts(Helper(0)) > ApiFails (Late StopFailure) > Asks(Helper(0), StarFirst) > Settles [Error]",
    ),
    (
        Wrong::HiddenDialog,
        "Late UserPromptSubmit",
        "Prompt (Late UserPromptSubmit) > Asks(Main, Question) > Settles [Working]",
    ),
    (
        Wrong::HiddenDialog,
        "Lost PermissionRequest",
        "Prompt > Asks(Main, Question) (Lost PermissionRequest) > Settles [Idle]",
    ),
    (
        Wrong::HiddenQuestion,
        "AgainLate SubagentStart",
        "Prompt > HelperStarts { hook_first: true } (AgainLate SubagentStart) > HelperEnds { at: 0, rests: false } > Notified > Stops { asking: true, star: BeforeStop } > Settles [Working]",
    ),
    (
        Wrong::HiddenQuestion,
        "AgainLate UserPromptSubmit",
        "Prompt (AgainLate UserPromptSubmit) > Stops { asking: true, star: BeforeStop } > Settles [Working]",
    ),
    (
        Wrong::HiddenQuestion,
        "Late SubagentStart",
        "Prompt > HelperStarts { hook_first: true } (Late SubagentStart) > HelperEnds { at: 0, rests: false } > Notified > Stops { asking: true, star: BeforeStop } > Settles [Working]",
    ),
    (
        Wrong::HiddenQuestion,
        "Late UserPromptSubmit",
        "Prompt (Late UserPromptSubmit) > Stops { asking: true, star: BeforeStop } > Settles [Working]",
    ),
    (
        Wrong::HiddenQuestion,
        "Lost Stop",
        "Prompt > Stops { asking: true, star: BeforeStop } (Lost Stop) > Settles [Idle]",
    ),
    (
        Wrong::HiddenQuestion,
        "Lost SubagentStop",
        "Prompt > HelperStarts { hook_first: true } > HelperEnds { at: 0, rests: false } (Lost SubagentStop) > Notified > Stops { asking: true, star: BeforeStop } > Settles [Working]",
    ),
    (
        Wrong::Over,
        "AgainLate PermissionRequest",
        "Prompt > Asks(Main, Question) (AgainLate PermissionRequest) > Answers > Settles [NeedsYou]",
    ),
    (
        Wrong::Over,
        "AgainLate Stop",
        "Prompt > Stops { asking: true, star: BeforeStop } (AgainLate Stop) > Clears > Settles [NeedsYou]",
    ),
    (
        Wrong::Over,
        "Late PermissionRequest",
        "Prompt > Asks(Main, Question) (Late PermissionRequest) > Answers > Settles [NeedsYou]",
    ),
    (
        Wrong::Over,
        "Late Stop",
        "Prompt > Stops { asking: true, star: BeforeStop } (Late Stop) > Clears > Settles [NeedsYou]",
    ),
    (
        Wrong::Over,
        "Lost Interrupt",
        "Prompt > Asks(Main, Question) > Denies(Main) (Lost Interrupt) > Settles [NeedsYou]",
    ),
    (
        Wrong::Over,
        "Lost PostToolUse",
        "Prompt > Asks(Main, Question) > Answers (Lost PostToolUse) > Settles [NeedsYou]",
    ),
    (
        Wrong::Over,
        "Lost SubagentStart",
        "Prompt > HelperStarts { hook_first: true } (Lost SubagentStart) > Stops { asking: true, star: BeforeStop } > Settles [NeedsYou]",
    ),
    (
        Wrong::Over,
        "Lost UserPromptSubmit",
        "Prompt > Stops { asking: true, star: BeforeStop } > Prompt (Lost UserPromptSubmit) > Settles [NeedsYou]",
    ),
    (
        Wrong::Run,
        "AgainLate SubagentStart",
        "Prompt > HelperStarts { hook_first: true } (AgainLate SubagentStart) > HelperEnds { at: 0, rests: false } > Notified > Stops { asking: false, star: BeforeStop } > Settles [Working]",
    ),
    (
        Wrong::Run,
        "AgainLate UserPromptSubmit",
        "Prompt (AgainLate UserPromptSubmit) > Stops { asking: false, star: BeforeStop } > Settles [Working]",
    ),
    (
        Wrong::Run,
        "Late SubagentStart",
        "Prompt > HelperStarts { hook_first: true } (Late SubagentStart) > HelperEnds { at: 0, rests: false } > Notified > Stops { asking: false, star: BeforeStop } > Settles [Working]",
    ),
    (
        Wrong::Run,
        "Late UserPromptSubmit",
        "Prompt (Late UserPromptSubmit) > Stops { asking: false, star: BeforeStop } > Settles [Working]",
    ),
    (
        Wrong::Run,
        "Lost SubagentStop",
        "Prompt > HelperStarts { hook_first: true } > HelperEnds { at: 0, rests: false } (Lost SubagentStop) > Notified > Stops { asking: false, star: BeforeStop } > Settles [Working]",
    ),
];

fn classes(tables: &[&[Open]]) -> BTreeSet<Class> {
    let rows = tables.iter().copied().flatten();
    rows.map(|(wrong, cause, _)| (*wrong, (*cause).to_owned()))
        .collect()
}

fn holds_but_for(open: &[Open], seen: Seen) {
    println!("{} states, depth {}", seen.states, seen.depth);
    same(open, seen.wrong);
}

fn same(open: &[Open], wrong: BTreeMap<Class, String>) {
    let mut named: BTreeMap<Class, &str> = open
        .iter()
        .map(|(wrong, cause, order)| ((*wrong, (*cause).to_owned()), *order))
        .collect();
    let mut failed = Vec::new();
    for (class, order) in wrong {
        if named.remove(&class) != Some(order.as_str()) {
            failed.push(format!("now goes wrong: {class:?}\n    {order}"));
        }
    }
    failed.extend(
        named
            .into_iter()
            .map(|(class, order)| format!("no longer goes wrong so: {class:?}\n    {order}")),
    );
    assert!(failed.is_empty(), "\n{}", failed.join("\n"));
}

#[test]
fn a7180d_every_order_of_one_agent_and_its_background_command() {
    let limits = Limits { shell: true, ..NOW };
    let seen = explore(limits, usize::MAX, false, &BTreeSet::new());
    assert!(seen.closed);
    holds_but_for(ONE_AGENT, seen);
}

#[test]
fn u8030d_every_order_of_an_agent_and_two_subagents() {
    let limits = Limits { helpers: 2, ..NOW };
    holds_but_for(SUBAGENTS, explore(limits, 8, false, &classes(&[ONE_AGENT])));
}

#[test]
fn u8030a_every_order_across_a_daemon_restart() {
    let limits = Limits {
        helpers: 1,
        reopens: true,
        ..NOW
    };
    let known = classes(&[ONE_AGENT, SUBAGENTS]);
    holds_but_for(REOPENED, explore(limits, 8, false, &known));
}

#[test]
fn u8030a_every_order_of_a_program_without_the_interrupt_hook() {
    let limits = Limits {
        helpers: 1,
        interrupt_hook: false,
        ..NOW
    };
    let known = classes(&[ONE_AGENT, SUBAGENTS]);
    holds_but_for(NO_INTERRUPT_HOOK, explore(limits, 8, false, &known));
}

#[test]
fn u8030a_every_order_with_one_hook_lost_late_or_twice() {
    let limits = Limits { helpers: 1, ..NOW };
    let known = classes(&[ONE_AGENT, SUBAGENTS]);
    holds_but_for(FAULTS, explore(limits, 6, true, &known));
}

#[test]
#[ignore = "takes six minutes: run it by hand after a change to the adapter"]
fn u8030a_every_order_of_any_length() {
    let known = classes(&[ONE_AGENT, SUBAGENTS, REOPENED, NO_INTERRUPT_HOOK]);
    let mut wrong = BTreeMap::new();
    for limits in [
        Limits { helpers: 1, ..NOW },
        Limits {
            helpers: 1,
            interrupt_hook: false,
            ..NOW
        },
        Limits {
            helpers: 1,
            reopens: true,
            ..NOW
        },
        Limits {
            helpers: 1,
            shell: true,
            ..NOW
        },
    ] {
        let seen = explore(limits, usize::MAX, false, &known);
        assert!(seen.closed);
        println!("{} states, depth {}", seen.states, seen.depth);
        for (class, order) in seen.wrong {
            wrong.entry(class).or_insert(order);
        }
    }
    same(LONGER, wrong);
}
