//! Compares what was ordered with what reached a model, once the world has come to rest.

use crate::ledger::{Answer, Kind, Ledger, Order, Reach, Wait};
use crate::trace::plain;
use crate::user::{YOU, node};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Ok,
    /// It did not arrive, and roundup shows the giver that it did not.
    Told,
    /// No answer came, and it did not arrive: the giver knows that it cannot know.
    Undecided,
    Lost,
    Repeated,
    WrongAgent,
    /// It came although roundup had confirmed that it is taken back.
    Unwanted,
    /// It came, but not when it should have.
    Late,
}

impl Verdict {
    pub const fn word(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Told => "told",
            Self::Undecided => "undecided",
            Self::Lost => "lost",
            Self::Repeated => "repeated",
            Self::WrongAgent => "wrong agent",
            Self::Unwanted => "unwanted",
            Self::Late => "at the wrong time",
        }
    }

    pub const fn broken(self) -> bool {
        !matches!(self, Self::Ok | Self::Told | Self::Undecided)
    }
}

pub struct Finding {
    pub verdict: Verdict,
    pub note: String,
}

fn finding(verdict: Verdict, note: impl Into<String>) -> Finding {
    Finding {
        verdict,
        note: note.into(),
    }
}

/// What roundup shows about the order's Message: its status, with the reason when it is dropped.
fn message_of<'a>(order: &Order, messages: &'a Value) -> Option<&'a Value> {
    let id = order.message()?;
    messages
        .as_array()?
        .iter()
        .find(|message| message["id"].as_u64() == Some(id) && message["project"] == order.project)
}

/// What roundup shows about text from the App's bar.
fn ask_of<'a>(order: &Order, asks: &'a Value) -> Option<&'a Value> {
    let id = order.ask()?;
    let ask = asks.as_array()?.iter().find(|ask| ask["id"] == id)?;
    ask["parts"].get(0)
}

/// What roundup shows at the end: its trees of agents, and its Messages, each with the `project` that lists it.
pub struct Shown {
    pub tree: Value,
    pub messages: Value,
    /// What the user wrote in the App's bar, in every Project; their ids are unique.
    pub asks: Value,
    /// The clock on the wall, in milliseconds.
    pub wall: u64,
}

pub fn judge(ledger: &Ledger, names: &BTreeMap<String, String>, shown: &Shown) -> Vec<Finding> {
    ledger
        .orders
        .iter()
        .map(|order| rule(order, names, shown))
        .collect()
}

/// Who waits for ever: an agent ended its turn and its report was not taken, and nothing tells its parent so.
pub fn stuck(ledger: &Ledger, shown: &Shown) -> Vec<String> {
    let waits = |order: &&Order| {
        order.kind == Kind::Report
            && order.ended
            && !order.accepted()
            && order.reached.is_empty()
            && !is_named_as_stopped(&order.from, shown)
    };
    let orders = ledger.orders.iter().filter(waits);
    let tell = |order: &Order| {
        format!(
            "{} waits for ever: nothing tells it that {} has stopped without a report",
            order.to, order.from
        )
    };
    orders.map(tell).collect()
}

/// `[stopped] … but Ada, Ben has no report …` tells the parent whose report did not come.
fn is_named_as_stopped(name: &str, shown: &Shown) -> bool {
    let mut messages = shown.messages.as_array().into_iter().flatten();
    messages.any(|message| {
        let note = message["body"]
            .as_str()
            .and_then(|body| body.strip_prefix("[stopped]"));
        let first = note.and_then(|note| note.lines().next());
        message["status"] == "delivered" && first.is_some_and(|line| line.contains(name))
    })
}

fn way(reach: &Reach) -> String {
    format!("{} at {:.1} s", reach.via, reach.at.as_secs_f64())
}

fn ways(order: &Order) -> String {
    let ways: Vec<_> = order.reached.iter().map(way).collect();
    ways.join(", ")
}

/// The user reads what roundup lists for them; no model takes a turn on it.
fn shown_to_user(order: &Order, shown: &Shown) -> Finding {
    let listed = shown.messages.as_array().into_iter().flatten();
    let here = listed.filter(|message| {
        message["body"] == order.text.as_str() && message["project"] == order.project
    });
    match (here.count(), order.accepted()) {
        (1, _) => finding(Verdict::Ok, ""),
        (0, true) => finding(Verdict::Lost, "roundup does not show it to you"),
        (0, false) => finding(
            Verdict::Undecided,
            "roundup did not say yes, and does not show it",
        ),
        (times, _) => finding(
            Verdict::Repeated,
            format!("roundup shows it to you {times} times"),
        ),
    }
}

/// Why nothing is owed for a wake that has not come.
fn still_open(wait: &Wait, shown: &Shown) -> Option<&'static str> {
    let due = wait.due?;
    let rests = |name: &String| {
        let node = node(&shown.tree, name);
        node.is_none_or(|node| node["status"]["kind"] != "working")
    };
    let over = if wait.any {
        wait.names.iter().any(rests)
    } else {
        wait.names.iter().all(rests)
    };
    (due > shown.wall && !over).then_some("its time has not come yet")
}

fn rule(order: &Order, names: &BTreeMap<String, String>, shown: &Shown) -> Finding {
    // A first order makes its agent, so it cannot go to another one: a second agent for it is a repeat.
    let stray = order.reached.iter().find(|reach| {
        order.kind != Kind::First
            && names
                .get(&reach.agent)
                .is_some_and(|name| *name != order.to)
    });
    if let Some(reach) = stray {
        return finding(
            Verdict::WrongAgent,
            format!("it reached {}", names[&reach.agent]),
        );
    }
    if order.to == YOU {
        return shown_to_user(order, shown);
    }
    if let Some(back) = order.taken_back
        && let Some(reach) = order.reached.iter().find(|reach| reach.at > back)
    {
        return finding(
            Verdict::Unwanted,
            format!("it came {} after it was taken back", way(reach)),
        );
    }
    match order.reached.len() {
        1 => {
            return match &order.reached[0].flaw {
                Some(flaw) => finding(Verdict::Late, flaw.clone()),
                None => finding(Verdict::Ok, ""),
            };
        }
        0 => {}
        // The parent may read the last words both in a digest and as a report: reading a result twice is not work twice.
        _ if order.kind == Kind::Report => {
            return finding(Verdict::Ok, "the parent read it more than once");
        }
        times => {
            return finding(
                Verdict::Repeated,
                format!("it arrived {times} times: {}", ways(order)),
            );
        }
    }
    let message = message_of(order, &shown.messages);
    if let Some(message) = message
        && message["status"] == "dropped"
    {
        let reason = message["reason"].as_str().unwrap_or("without a reason");
        return finding(
            Verdict::Told,
            format!("roundup shows it as dropped: {}", plain(reason)),
        );
    }
    if let Some(part) = ask_of(order, &shown.asks)
        && ["failed", "dropped", "waiting"].contains(&part["state"].as_str().unwrap_or_default())
    {
        let reason = part["reason"].as_str().unwrap_or("without a reason");
        return finding(
            Verdict::Told,
            format!("roundup shows it as {}: {reason}", part["state"]),
        );
    }
    // The row of the agent says so, and its parent gets a note that begins with `[undelivered]`.
    if order.kind == Kind::First
        && let Some(why) =
            node(&shown.tree, &order.to).and_then(|node| node["undelivered"].as_str())
    {
        return finding(
            Verdict::Told,
            format!("roundup shows that the first order did not arrive: {why}"),
        );
    }
    if order.taken_back.is_some() {
        return finding(Verdict::Told, "roundup confirmed that it is taken back");
    }
    if order.maybe_taken_back {
        let why = "it did not arrive, and no answer came to the wish to take it back";
        return finding(Verdict::Undecided, why);
    }
    if let Some(open) = order.wait.as_ref().and_then(|wait| still_open(wait, shown)) {
        return finding(Verdict::Ok, open);
    }
    if order.accepted() {
        let ask = ask_of(order, &shown.asks).map(|part| {
            let state = part["state"].as_str().unwrap_or("?");
            format!("roundup still shows it as {state}")
        });
        let nothing = || ask.unwrap_or("roundup shows nothing about it".to_owned());
        let shown = message.map_or_else(nothing, |message| {
            let status = message["status"].as_str().unwrap_or("?");
            match message["waiting"].as_str() {
                Some(why) => format!("roundup still shows it as {status} ({why})"),
                None => format!("roundup shows it as {status}"),
            }
        });
        return finding(Verdict::Lost, format!("it never arrived; {shown}"));
    }
    match order.answers.last() {
        Some(Answer::Refused(why)) => {
            finding(Verdict::Told, format!("roundup said no: {}", plain(why)))
        }
        _ => finding(Verdict::Undecided, "no answer came, and it did not arrive"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::OrderId;
    use serde_json::json;
    use std::time::Duration;

    const WORDS: &str = "Water the plants.";

    /// Everything that is ordered with one sentence. Reports, wakes and orders to the user have rules of their own.
    const SPOKEN: [Kind; 7] = [
        Kind::First,
        Kind::Prompt,
        Kind::Ask,
        Kind::Note,
        Kind::Urgent,
        Kind::Question,
        Kind::Answer,
    ];

    fn shown(messages: Value) -> Shown {
        Shown {
            tree: json!([]),
            messages,
            asks: json!([]),
            wall: 0,
        }
    }

    fn message(status: &str) -> Shown {
        shown(json!([{"id": 7, "project": 0, "status": status, "body": WORDS}]))
    }

    /// roundup shows both a Message and an Ask as not delivered.
    fn gone() -> Shown {
        Shown {
            asks: json!([{"id": "7", "parts": [{"state": "failed", "reason": "it was removed"}]}]),
            ..message("dropped")
        }
    }

    fn accepted(ledger: &mut Ledger, to: &str, kind: Kind, text: &str) -> OrderId {
        let id = ledger.give("Lead", to, kind, text);
        let number = if kind == Kind::Ask {
            json!("7")
        } else {
            json!(7)
        };
        let yes = Answer::Accepted(json!({"id": number, "message": 7}));
        ledger.answer(id, yes, Duration::ZERO, 0);
        id
    }

    fn last_verdict(ledger: &Ledger, shown: &Shown) -> Verdict {
        let names = [("1", "Lead"), ("2", "Ada"), ("3", "Ben")];
        let names = names.map(|(id, name)| (id.to_owned(), name.to_owned()));
        let findings = judge(ledger, &names.into(), shown);
        findings.last().expect("a finding").verdict
    }

    /// The verdict on one accepted order for Ada that these agents read.
    fn verdict(kind: Kind, readers: &[(&str, &str)], shown: &Shown) -> Verdict {
        let mut ledger = Ledger::default();
        accepted(&mut ledger, "Ada", kind, WORDS);
        for reader in readers {
            ledger.reach(Duration::from_secs(1), *reader, "as a note", WORDS);
        }
        last_verdict(&ledger, shown)
    }

    #[test]
    fn an_accepted_order_arrives_exactly_once_or_is_shown_as_dropped() {
        let (lead, ada) = (("1", "Lead"), ("2", "Ada"));
        for kind in SPOKEN {
            let delivered = message("delivered");
            assert_eq!(verdict(kind, &[ada], &delivered), Verdict::Ok);
            assert_eq!(verdict(kind, &[ada, ada], &delivered), Verdict::Repeated);
            for unseen in [message("pending"), delivered, shown(json!([]))] {
                assert_eq!(verdict(kind, &[], &unseen), Verdict::Lost, "{kind:?}");
            }
            if kind != Kind::First {
                assert_eq!(verdict(kind, &[], &gone()), Verdict::Told);
                assert_eq!(
                    verdict(kind, &[lead], &message("pending")),
                    Verdict::WrongAgent
                );
            }
        }
    }

    #[test]
    fn a_first_order_that_did_not_arrive_is_told_by_the_row_of_its_agent() {
        let mut row = shown(json!([]));
        row.tree = json!([{"id": "2", "name": "Ada", "undelivered": "it ended"}]);
        assert_eq!(verdict(Kind::First, &[], &row), Verdict::Told);
    }

    #[test]
    fn one_text_for_two_agents_is_two_orders() {
        let mut ledger = Ledger::default();
        accepted(&mut ledger, "Ada", Kind::Prompt, WORDS);
        accepted(&mut ledger, "Ben", Kind::Prompt, WORDS);
        ledger.reach(Duration::ZERO, ("3", "Ben"), "typed", WORDS);
        assert_eq!(ledger.orders[0].reached.len(), 0);
        assert_eq!(last_verdict(&ledger, &shown(json!([]))), Verdict::Ok);
        ledger.reach(Duration::ZERO, ("3", "Ben"), "typed", WORDS);
        assert_eq!(last_verdict(&ledger, &shown(json!([]))), Verdict::Repeated);
    }

    #[test]
    fn what_was_taken_back_must_not_come() {
        let mut ledger = Ledger::default();
        let id = accepted(&mut ledger, "Ada", Kind::Prompt, WORDS);
        ledger.orders[id].taken_back = Some(Duration::from_secs(5));
        assert_eq!(last_verdict(&ledger, &shown(json!([]))), Verdict::Told);
        ledger.reach(Duration::from_secs(9), ("2", "Ada"), "typed", WORDS);
        assert_eq!(last_verdict(&ledger, &shown(json!([]))), Verdict::Unwanted);
    }

    #[test]
    fn what_was_perhaps_taken_back_may_come_once_or_not() {
        let mut ledger = Ledger::default();
        let id = accepted(&mut ledger, "Ada", Kind::Prompt, WORDS);
        ledger.orders[id].maybe_taken_back = true;
        assert_eq!(last_verdict(&ledger, &shown(json!([]))), Verdict::Undecided);
        ledger.reach(Duration::from_secs(9), ("2", "Ada"), "typed", WORDS);
        assert_eq!(last_verdict(&ledger, &shown(json!([]))), Verdict::Ok);
    }

    #[test]
    fn what_a_dead_agent_forgot_must_come_again() {
        let mut ledger = Ledger::default();
        accepted(&mut ledger, "Ada", Kind::Note, WORDS);
        let ada = ("2", "Ada");
        ledger.reach(Duration::from_secs(9), ada, "as a note", WORDS);
        assert_eq!(ledger.forget("2", Duration::from_secs(8)), [0]);
        assert_eq!(last_verdict(&ledger, &message("delivered")), Verdict::Lost);
        ledger.reach(Duration::from_secs(20), ada, "as a note", WORDS);
        assert_eq!(last_verdict(&ledger, &message("delivered")), Verdict::Ok);
    }

    #[test]
    fn the_user_sees_each_order_for_them_once() {
        let mut ledger = Ledger::default();
        accepted(&mut ledger, YOU, Kind::Question, WORDS);
        assert_eq!(last_verdict(&ledger, &message("pending")), Verdict::Ok);
        assert_eq!(last_verdict(&ledger, &shown(json!([]))), Verdict::Lost);
        let mut twice = message("pending");
        let first = twice.messages[0].clone();
        twice.messages.as_array_mut().expect("a list").push(first);
        assert_eq!(last_verdict(&ledger, &twice), Verdict::Repeated);
    }

    const WOKEN: &str =
        "[wake]\nAda is idle\n  last: It is done.\nBen is idle\n  last: Ada is idle";

    fn wake(ledger: &mut Ledger, id: u64) -> OrderId {
        let order = ledger.give("Lead", "Lead", Kind::Wake, "wake me");
        ledger.orders[order].wait = Some(Wait {
            names: vec!["Ben".to_owned(), "Ada".to_owned()],
            minutes: 5,
            ..Wait::default()
        });
        let yes = Answer::Accepted(json!({"id": id, "fired": false}));
        ledger.answer(order, yes, Duration::ZERO, 0);
        order
    }

    #[test]
    fn a_wake_comes_once_and_only_a_wait_whose_time_is_not_over_is_open() {
        let mut ledger = Ledger::default();
        wake(&mut ledger, 1);
        let mut later = shown(json!([]));
        later.tree = json!([{"id": "3", "name": "Ben", "status": {"kind": "working"}}]);
        assert_eq!(last_verdict(&ledger, &later), Verdict::Ok);
        later.wall = 5 * 60_000;
        assert_eq!(last_verdict(&ledger, &later), Verdict::Lost);
        let lead = ("1", "Lead");
        let other = "[wake]\nAda is idle\n  last: It is done.";
        assert!(
            ledger
                .reach(Duration::ZERO, lead, "as a note", other)
                .is_empty()
        );
        ledger.reach(Duration::ZERO, lead, "as a note", WOKEN);
        assert_eq!(last_verdict(&ledger, &later), Verdict::Ok);
        ledger.reach(Duration::ZERO, lead, "as a note", WOKEN);
        assert_eq!(last_verdict(&ledger, &later), Verdict::Repeated);
    }

    #[test]
    fn a_wake_asked_for_again_is_one_wake() {
        let mut ledger = Ledger::default();
        let first = wake(&mut ledger, 1);
        let second = wake(&mut ledger, 1);
        assert!(ledger.orders[first].taken_back.is_some());
        let found = ledger.reach(Duration::ZERO, ("1", "Lead"), "as a note", WOKEN);
        assert_eq!(found, [second]);
    }

    #[test]
    fn a_wake_that_comes_at_the_wrong_time_is_broken() {
        let mut ledger = Ledger::default();
        let id = wake(&mut ledger, 1);
        ledger.reach(Duration::ZERO, ("1", "Lead"), "as a note", WOKEN);
        ledger.orders[id].reached[0].flaw = Some("it came too early".to_owned());
        assert_eq!(last_verdict(&ledger, &shown(json!([]))), Verdict::Late);
    }

    #[test]
    fn a_report_is_lost_when_no_parent_reads_it_but_may_be_read_twice() {
        let mut ledger = Ledger::default();
        let id = ledger.give("Ada", "Lead", Kind::Report, WORDS);
        ledger.end_turn_on(id);
        assert_eq!(last_verdict(&ledger, &shown(json!([]))), Verdict::Lost);
        for _ in 0..2 {
            ledger.reach(Duration::ZERO, ("1", "Lead"), "as a note", WORDS);
            assert_eq!(last_verdict(&ledger, &shown(json!([]))), Verdict::Ok);
        }
    }

    #[test]
    fn a_refused_report_is_not_lost_but_its_parent_must_hear_of_it() {
        let mut ledger = Ledger::default();
        let id = ledger.give("Ada", "Lead", Kind::Report, "The plants have water.");
        let no = Answer::Refused("the disk is full".to_owned());
        ledger.answer(id, no, Duration::ZERO, 0);
        ledger.end_turn_on(id);
        let mut shown = shown(json!([]));
        let findings = judge(&ledger, &BTreeMap::new(), &shown);
        assert_eq!(findings[0].verdict, Verdict::Told);
        assert_eq!(stuck(&ledger, &shown).len(), 1);
        shown.messages =
            json!([{"status": "delivered", "body": "[stopped] All rest, but Ada has no report."}]);
        assert!(stuck(&ledger, &shown).is_empty());
    }
}
