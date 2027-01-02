use crate::ledger::{Answer, Kind, Ledger, Order, Reach, Wait};
use crate::user::node;
use serde_json::Value;
use std::collections::BTreeMap;

pub const YOU: &str = "You";
const UNCONFIRMED: &str = "typed once, never confirmed";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Ok,
    Told,
    Undecided,
    Lost,
    Repeated,
    WrongAgent,
    Unwanted,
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

fn message_of<'a>(order: &Order, messages: &'a Value) -> Option<&'a Value> {
    let id = order.message()?;
    messages
        .as_array()?
        .iter()
        .find(|message| message["id"].as_u64() == Some(id) && message["project"] == order.project)
}

fn ask_of<'a>(order: &Order, asks: &'a Value) -> Option<&'a Value> {
    let id = order.ask()?;
    let ask = asks.as_array()?.iter().find(|ask| ask["id"] == id)?;
    ask["parts"].get(0)
}

pub struct Shown {
    pub tree: Value,
    pub messages: Value,
    pub asks: Value,
    pub wall: u64,
}

pub fn judge(ledger: &Ledger, names: &BTreeMap<String, String>, shown: &Shown) -> Vec<Finding> {
    ledger
        .orders
        .iter()
        .map(|order| rule(ledger, order, names, shown))
        .collect()
}

fn shares_a_note(ledger: &Ledger, order: &Order, shown: &Shown) -> bool {
    let Some(taken) = order.taken else {
        return false;
    };
    let equal = |other: &&Order| {
        other.wait.is_some()
            && (&other.to, other.project) == (&order.to, order.project)
            && other.wait.as_ref().map(|wait| &wait.names)
                == order.wait.as_ref().map(|wait| &wait.names)
    };
    let mut others = ledger.orders.iter().filter(equal);
    let read = others.any(|other| other.reached.iter().any(|reach| reach.at > taken));
    let listed = shown.messages.as_array().into_iter().flatten();
    let repeats = listed.filter(|message| {
        let note = message["body"]
            .as_str()
            .and_then(|body| body.strip_prefix("[wake]"));
        message["reason"] == "repeat of last inbox entry"
            && message["project"] == order.project
            && note.is_some_and(|note| order.is_named_in(note))
    });
    let orders = ledger.orders.iter().filter(equal);
    let unread = orders
        .filter(|other| other.accepted() && other.taken_back.is_none() && other.reached.is_empty());
    read && unread.count() <= repeats.count()
}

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

fn stopped_unbegun(node: &Value) -> bool {
    node["status"]["label"] == "stopped" && node["has_conversation"] != true
}

fn rule(
    ledger: &Ledger,
    order: &Order,
    names: &BTreeMap<String, String>,
    shown: &Shown,
) -> Finding {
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
    if let Some(message) = message
        && message["status"] == "pending"
        && (message["waiting"] == UNCONFIRMED
            || node(&shown.tree, &order.to).is_some_and(|row| row["unreachable"] == UNCONFIRMED))
    {
        return finding(Verdict::Told, format!("roundup shows it as {UNCONFIRMED}"));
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
    if order.kind == Kind::First
        && let Some(why) =
            node(&shown.tree, &order.to).and_then(|node| node["undelivered"].as_str())
    {
        return finding(
            Verdict::Told,
            format!("roundup shows that the first order did not arrive: {why}"),
        );
    }
    if order.kind == Kind::First && node(&shown.tree, &order.to).is_some_and(stopped_unbegun) {
        let why = "its row says that it was stopped, and it had not begun";
        return finding(Verdict::Told, why);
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
    if order.kind == Kind::Wake && shares_a_note(ledger, order, shown) {
        return finding(
            Verdict::Ok,
            "an equal note, read after the request, stands for it",
        );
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

fn plain(why: &str) -> String {
    const KNOWN: [(&str, &str); 10] = [
        ("expected delivery", "it knows this work by another number"),
        ("disk is full", "the disk is full"),
        ("unable to open database", "it cannot open its files"),
        ("stale or stopped", "the agent has stopped"),
        ("is not running", "the agent is not running"),
        (
            "available Agent Rail names",
            "it knows no agent of that name",
        ),
        (
            "no instruction of this Work order",
            "it does not know that this agent has started on its work",
        ),
        ("got no answer", "it was busy for 10 seconds"),
        ("closed before the reply", "it went away before it answered"),
        ("receiver gone", "the agent it was for had stopped"),
    ];
    KNOWN
        .iter()
        .find(|(sign, _)| why.contains(sign))
        .map_or_else(|| why.to_owned(), |(_, words)| (*words).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::OrderId;
    use serde_json::json;
    use std::time::Duration;

    const WORDS: &str = "Water the plants.";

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

    fn verdict(kind: Kind, readers: &[(&str, &str)], shown: &Shown) -> Verdict {
        let mut ledger = Ledger::default();
        accepted(&mut ledger, "Ada", kind, WORDS);
        for reader in readers {
            ledger.reach(Duration::from_secs(1), *reader, "as a note", WORDS);
        }
        last_verdict(&ledger, shown)
    }

    #[test]
    fn sim16_an_accepted_order_arrives_exactly_once_or_is_shown_as_dropped() {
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
    fn sim16_a_note_roundup_calls_unconfirmed_is_told() {
        let mut note = message("pending");
        note.messages[0]["waiting"] = "the receiver is busy".into();
        assert_eq!(verdict(Kind::Note, &[], &note), Verdict::Lost);
        note.messages[0]["waiting"] = UNCONFIRMED.into();
        assert_eq!(verdict(Kind::Note, &[], &note), Verdict::Told);
        note.messages[0]["waiting"] = Value::Null;
        note.tree = json!([{"id": "2", "name": "Ada", "unreachable": UNCONFIRMED}]);
        assert_eq!(verdict(Kind::Note, &[], &note), Verdict::Told);
    }

    #[test]
    fn sim16_a_first_order_that_did_not_arrive_is_told_by_the_row_of_its_agent() {
        let mut row = shown(json!([]));
        row.tree = json!([{"id": "2", "name": "Ada", "undelivered": "it ended"}]);
        assert_eq!(verdict(Kind::First, &[], &row), Verdict::Told);
    }

    #[test]
    fn sim16_a_first_order_is_told_by_the_stop_of_an_agent_that_had_not_begun() {
        let mut row = shown(json!([]));
        let stopped = |begun: bool| json!([{"id": "2", "name": "Ada", "status": {"label": "stopped"}, "has_conversation": begun}]);
        row.tree = stopped(false);
        assert_eq!(verdict(Kind::First, &[], &row), Verdict::Told);
        row.tree = stopped(true);
        assert_eq!(verdict(Kind::First, &[], &row), Verdict::Lost);
    }

    #[test]
    fn sim17_one_text_for_two_agents_is_two_orders() {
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
    fn sim18_what_was_taken_back_must_not_come() {
        let mut ledger = Ledger::default();
        let id = accepted(&mut ledger, "Ada", Kind::Prompt, WORDS);
        ledger.orders[id].taken_back = Some(Duration::from_secs(5));
        assert_eq!(last_verdict(&ledger, &shown(json!([]))), Verdict::Told);
        ledger.reach(Duration::from_secs(9), ("2", "Ada"), "typed", WORDS);
        assert_eq!(last_verdict(&ledger, &shown(json!([]))), Verdict::Unwanted);
    }

    #[test]
    fn sim18_what_was_perhaps_taken_back_may_come_once_or_not() {
        let mut ledger = Ledger::default();
        let id = accepted(&mut ledger, "Ada", Kind::Prompt, WORDS);
        ledger.orders[id].maybe_taken_back = true;
        assert_eq!(last_verdict(&ledger, &shown(json!([]))), Verdict::Undecided);
        ledger.reach(Duration::from_secs(9), ("2", "Ada"), "typed", WORDS);
        assert_eq!(last_verdict(&ledger, &shown(json!([]))), Verdict::Ok);
    }

    #[test]
    fn sim16_what_a_dead_agent_forgot_must_come_again() {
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
    fn sim16_the_user_sees_each_order_for_them_once() {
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
    fn sim19_a_wake_comes_once_and_only_a_wait_whose_time_is_not_over_is_open() {
        let mut ledger = Ledger::default();
        wake(&mut ledger, 1);
        let mut later = shown(json!([]));
        let waits = json!([{"id": "wake:1", "kind": "wake", "name": "Ben"}]);
        later.tree = json!([
            {"id": "1", "name": "Lead", "status": {"kind": "blocked"}, "waits": waits},
            {"id": "3", "name": "Ben", "status": {"kind": "working"}},
        ]);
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
    fn sim19_a_wake_asked_for_again_is_one_wake() {
        let mut ledger = Ledger::default();
        let first = wake(&mut ledger, 1);
        let second = wake(&mut ledger, 1);
        assert!(ledger.orders[first].taken_back.is_some());
        let found = ledger.reach(Duration::ZERO, ("1", "Lead"), "as a note", WOKEN);
        assert_eq!(found, [second]);
    }

    #[test]
    fn sim19_a_wake_asked_for_after_an_equal_one_fired_is_another() {
        let mut ledger = Ledger::default();
        let orders = [wake(&mut ledger, 1), wake(&mut ledger, 2)];
        let both = format!("{WOKEN}\n{WOKEN}");
        assert_eq!(
            ledger.reach(Duration::ZERO, ("1", "Lead"), "as a note", &both),
            orders
        );
        let findings = judge(&ledger, &BTreeMap::new(), &shown(json!([])));
        assert!(findings.iter().all(|found| found.verdict == Verdict::Ok));
        ledger.reach(Duration::ZERO, ("1", "Lead"), "as a note", WOKEN);
        assert_eq!(ledger.orders[orders[0]].reached.len(), 2);
    }

    #[test]
    fn sim19_a_wake_closed_as_a_repeat_came_only_with_an_equal_note_read_after_the_request() {
        for (read, verdict) in [(1, Verdict::Lost), (3, Verdict::Ok)] {
            let mut ledger = Ledger::default();
            wake(&mut ledger, 1);
            let second = wake(&mut ledger, 2);
            ledger.orders[second].taken = Some(Duration::from_secs(2));
            let lead = ("1", "Lead");
            ledger.reach(Duration::from_secs(read), lead, "as a note", WOKEN);
            let mut later = shown(json!([{"project": 0, "to": "1", "body": WOKEN,
                "status": "delivered", "reason": "repeat of last inbox entry"}]));
            later.wall = 5 * 60_000;
            let found = judge(&ledger, &BTreeMap::new(), &later);
            assert_eq!(found[second].verdict, verdict, "read at {read} s");
        }
    }

    #[test]
    fn sim17_an_equal_order_that_no_one_knows_of_does_not_stand_for_the_one_taken() {
        let mut ledger = Ledger::default();
        let gone = Answer::Unknown("roundup went away".into());
        let refused = Answer::Refused("the agent is not running".into());
        let maybe = ledger.give("You", "Lead", Kind::Prompt, "Go on.");
        ledger.answer(maybe, gone, Duration::ZERO, 0);
        ledger.give_again(maybe);
        ledger.answer(maybe, refused, Duration::ZERO, 0);
        let taken = ledger.give("You", "Lead", Kind::Prompt, "Go on.");
        let read = ledger.reach(Duration::ZERO, ("1", "Lead"), "typed", "Go on.");
        assert_eq!(read, [taken]);
    }

    #[test]
    fn sim17_a_prompt_given_again_while_the_first_waits_is_one_order() {
        for (numbers, broken) in [([4, 4], 0), ([4, 5], 1)] {
            let mut ledger = Ledger::default();
            for number in numbers {
                let id = ledger.give("You", "Lead", Kind::Prompt, "Go on.");
                let taken = Answer::Accepted(json!({"message": number}));
                ledger.answer(id, taken, Duration::ZERO, 0);
            }
            ledger.reach(Duration::ZERO, ("1", "Lead"), "typed", "Go on.");
            let findings = judge(&ledger, &BTreeMap::new(), &message("delivered"));
            let lost = findings.iter().filter(|found| found.verdict.broken());
            assert_eq!(lost.count(), broken, "{numbers:?}");
        }
    }

    #[test]
    fn sim19_the_time_of_a_wake_counts_from_its_request() {
        let mut ledger = Ledger::default();
        let id = wake(&mut ledger, 1);
        let wait = ledger.orders[id].wait.as_mut().expect("a wait");
        wait.asked = 1000;
        let yes = Answer::Accepted(json!({"id": 1, "fired": false}));
        ledger.answer(id, yes, Duration::ZERO, 7000);
        let due = ledger.orders[id].wait.as_ref().and_then(|wait| wait.due);
        assert_eq!(due, Some(301_000));
    }

    #[test]
    fn sim19_a_wake_that_comes_at_the_wrong_time_is_broken() {
        let mut ledger = Ledger::default();
        let id = wake(&mut ledger, 1);
        ledger.reach(Duration::ZERO, ("1", "Lead"), "as a note", WOKEN);
        ledger.orders[id].reached[0].flaw = Some("it came too early".to_owned());
        assert_eq!(last_verdict(&ledger, &shown(json!([]))), Verdict::Late);
    }

    #[test]
    fn sim20_a_report_is_lost_when_no_parent_reads_it_but_may_be_read_twice() {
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
    fn sim20_a_refused_report_is_not_lost_but_its_parent_must_hear_of_it() {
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
