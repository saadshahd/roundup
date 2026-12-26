//! Drives the real adapter through every order of events that `world` allows, and compares
//! the Status it shows with who is really waited on (U8030a, U8030d, U8030h, U8030i, A7180d, DCL3).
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
    reports: false,
};

type Open = (Wrong, &'static str, &'static str);

/// A Claude Code with neither the `Interrupt` hook nor the report gives no sign of these.
const NO_INTERRUPT_HOOK: &[Open] = &[
    (
        Wrong::Over,
        "Denies(Main)",
        "Prompt > Asks(Main, Question) > Denies(Main) > Settles [NeedsYou]",
    ),
    (
        Wrong::Over,
        "RoundupStops",
        "Prompt > Asks(Main, Question) > RoundupStops > Settles [NeedsYou]",
    ),
];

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
        "AgainLate PreToolUse",
        "Prompt > HelperStarts { hook_first: true } (AgainLate PreToolUse) > Stops { asking: true, star: BeforeStop } > Settles [Working]",
    ),
    (
        Wrong::HiddenQuestion,
        "Late PreToolUse",
        "Prompt > HelperStarts { hook_first: true } (Late PreToolUse) > Stops { asking: true, star: BeforeStop } > Settles [Working]",
    ),
    (
        Wrong::HiddenQuestion,
        "Lost UserPromptSubmit",
        "Prompt > Stops { asking: true, star: BeforeStop } > Prompt (Lost UserPromptSubmit) > HelperStarts { hook_first: true } > Stops { asking: true, star: BeforeStop } > Settles [Working]",
    ),
    (
        Wrong::HiddenQuestion,
        "AgainLate UserPromptSubmit",
        "Prompt (AgainLate UserPromptSubmit) > Stops { asking: true, star: BeforeStop } > Settles [Working]",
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
        Wrong::Over,
        "AgainLate PermissionRequest",
        "Prompt > Asks(Main, Question) (AgainLate PermissionRequest) > RoundupStops > Settles [NeedsYou]",
    ),
    (
        Wrong::Over,
        "AgainLate Stop",
        "Prompt > Stops { asking: true, star: BeforeStop } (AgainLate Stop) > Clears > Settles [NeedsYou]",
    ),
    (
        Wrong::Over,
        "Late PermissionRequest",
        "Prompt > Asks(Main, Question) (Late PermissionRequest) > RoundupStops > Settles [NeedsYou]",
    ),
    (
        Wrong::Over,
        "Late Stop",
        "Prompt > Stops { asking: true, star: BeforeStop } (Late Stop) > Clears > Settles [NeedsYou]",
    ),
    (
        Wrong::Over,
        "Lost Interrupt",
        "Prompt > Asks(Main, Question) > RoundupStops (Lost Interrupt) > Settles [NeedsYou]",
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
    holds_but_for(&[], seen);
}

#[test]
fn u8030d_every_order_of_an_agent_and_two_subagents() {
    let limits = Limits { helpers: 2, ..NOW };
    holds_but_for(&[], explore(limits, 8, false, &BTreeSet::new()));
}

#[test]
fn u8030a_every_order_across_a_daemon_restart() {
    let limits = Limits {
        helpers: 1,
        reopens: true,
        ..NOW
    };
    holds_but_for(&[], explore(limits, 8, false, &BTreeSet::new()));
}

#[test]
fn u8030a_every_order_of_a_program_without_the_interrupt_hook() {
    let limits = Limits {
        helpers: 1,
        interrupt_hook: false,
        ..NOW
    };
    holds_but_for(
        NO_INTERRUPT_HOOK,
        explore(limits, 8, false, &BTreeSet::new()),
    );
}

#[test]
fn u8030e_every_order_in_a_terminal_that_takes_reports() {
    for limits in [
        Limits { helpers: 2, ..NOW },
        Limits {
            helpers: 1,
            reopens: true,
            ..NOW
        },
        Limits {
            helpers: 1,
            interrupt_hook: false,
            ..NOW
        },
    ] {
        let limits = Limits {
            reports: true,
            ..limits
        };
        holds_but_for(&[], explore(limits, 8, false, &BTreeSet::new()));
    }
}

#[test]
fn u8030a_every_order_with_one_hook_lost_late_or_twice() {
    let limits = Limits { helpers: 1, ..NOW };
    holds_but_for(FAULTS, explore(limits, 6, true, &BTreeSet::new()));
}

#[test]
#[ignore = "takes six minutes: run it by hand after a change to the adapter"]
fn u8030a_every_order_of_any_length() {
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
        Limits {
            helpers: 1,
            reports: true,
            ..NOW
        },
    ] {
        let known: &[&[Open]] = match limits.interrupt_hook {
            true => &[],
            false => &[NO_INTERRUPT_HOOK],
        };
        let seen = explore(limits, usize::MAX, false, &classes(known));
        assert!(seen.closed);
        println!("{} states, depth {}", seen.states, seen.depth);
        for (class, order) in seen.wrong {
            wrong.entry(class).or_insert(order);
        }
    }
    same(&[], wrong);
}
