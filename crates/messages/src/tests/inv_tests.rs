use contracts::message::Delivery;

use crate::step::{Effect, Event, State, TRANSITIONS, step};

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

const MESSAGES: u64 = 3;
const EVENTS: u64 = 6;

fn schedule(rng: &mut Rng) -> Vec<Event> {
    let mut sends = 0;
    let mut events = vec![];
    for _ in 0..rng.below(EVENTS + 1) {
        let event = match rng.below(7) {
            0 if sends < MESSAGES => {
                sends += 1;
                Event::Send {
                    from_user: rng.below(2) == 0,
                    route: [Delivery::Auto, Delivery::Drop][rng.below(2) as usize],
                }
            }
            1 => Event::Idle,
            2 => Event::Busy,
            3 => Event::ReceiverExit,
            4 => Event::UserDrop(1 + rng.below(MESSAGES) as u32),
            5 => Event::Restart {
                alive: rng.below(2) == 0,
            },
            _ => Event::Idle,
        };
        events.push(event);
    }
    events
}

fn schedules() -> Vec<Vec<Event>> {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    (0..4000).map(|_| schedule(&mut rng)).collect()
}

struct Move {
    before: State,
    event: Event,
    after: State,
}

fn replay(events: &[Event]) -> Vec<Move> {
    let mut state = State::default();
    events
        .iter()
        .map(|event| {
            let (after, _) = step(&state, event.clone());
            let before = std::mem::replace(&mut state, after.clone());
            Move {
                before,
                event: event.clone(),
                after,
            }
        })
        .collect()
}

fn last(moves: &[Move]) -> State {
    moves
        .last()
        .map_or_else(State::default, |m| m.after.clone())
}

fn is_prefix(short: &[u32], long: &[u32]) -> bool {
    long.starts_with(short)
}

fn disjoint(a: &[u32], b: &[u32]) -> bool {
    a.iter().all(|x| !b.contains(x))
}

#[test]
fn inv_m1_a_message_is_typed_at_most_once() {
    for events in schedules() {
        let typed = last(&replay(&events)).typed;
        let mut unique = typed.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), typed.len(), "{events:?}");
    }
}

#[test]
fn inv_m4_the_typed_list_only_grows_at_its_end() {
    for events in schedules() {
        for m in replay(&events) {
            assert!(
                is_prefix(&m.before.typed, &m.after.typed),
                "{events:?} at {:?}",
                m.event
            );
        }
    }
}

#[test]
fn inv_m5_delivered_and_dropped_are_disjoint_and_a_typed_id_waits_nowhere() {
    for events in schedules() {
        let s = last(&replay(&events));
        assert!(disjoint(&s.typed, &s.dropped), "{events:?}");
        assert!(disjoint(&s.typed, &s.queue), "{events:?}");
    }
}

#[test]
fn inv_m6_every_id_handed_out_is_in_exactly_one_list() {
    for events in schedules() {
        let s = last(&replay(&events));
        assert_eq!(
            1 + s.queue.len() + s.typed.len() + s.dropped.len(),
            s.next as usize,
            "{events:?}"
        );
    }
}

#[test]
fn inv_m7_once_the_receiver_is_gone_nothing_waits_and_a_send_changes_nothing() {
    for events in schedules() {
        let s = last(&replay(&events));
        if s.gone {
            assert!(s.queue.is_empty(), "{events:?}");
            let (after, effects) = step(
                &s,
                Event::Send {
                    from_user: false,
                    route: Delivery::Auto,
                },
            );
            assert_eq!((after, effects), (s, vec![]), "{events:?}");
        }
    }
}

#[test]
fn inv_m10_a_live_receiver_that_turns_idle_again_types_every_pending_message() {
    for events in schedules() {
        let mut s = last(&replay(&events));
        if s.gone {
            continue;
        }
        for _ in 0..s.queue.len() {
            s = step(&s, Event::Busy).0;
            s = step(&s, Event::Idle).0;
        }
        assert!(s.queue.is_empty(), "{events:?}");
    }
}

fn replay_of(s: &State, alive: bool) -> (State, Vec<Effect>) {
    let mut r = s.clone();
    r.idle = false;
    if !alive {
        r.dropped.extend(s.queue.clone());
        r.queue = vec![];
        r.gone = true;
    }
    (r, vec![])
}

#[test]
fn inv_m9_restart_is_a_replay() {
    for events in schedules() {
        let s = last(&replay(&events));
        for alive in [true, false] {
            let (after, effects) = step(&s, Event::Restart { alive });
            assert_eq!(
                (after.clone(), effects),
                replay_of(&s, alive),
                "{events:?} restarted alive={alive}"
            );
            assert_eq!(after.typed, s.typed, "a restart types nothing: {events:?}");
            let mut unique = after.typed.clone();
            unique.sort_unstable();
            unique.dedup();
            assert_eq!(unique.len(), after.typed.len(), "{events:?}");
        }
    }
}

#[test]
fn inv_the_transition_names_in_step_and_in_model_bend_are_the_same_set() {
    let model = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../proofs/messages/model.bend"
    ))
    .unwrap();
    let ev = model
        .split("type Ev is Data:")
        .nth(1)
        .unwrap()
        .split("\n\n")
        .next()
        .unwrap();
    let mut in_model: Vec<String> = ev
        .lines()
        .filter_map(|line| line.trim().split('{').next())
        .filter(|name| !name.is_empty())
        .map(|name| {
            name.chars()
                .enumerate()
                .flat_map(|(i, c)| {
                    let lower = c.to_ascii_lowercase();
                    if i > 0 && c.is_ascii_uppercase() {
                        vec!['_', lower]
                    } else {
                        vec![lower]
                    }
                })
                .collect()
        })
        .collect();
    in_model.sort();
    let mut in_step: Vec<String> = TRANSITIONS.iter().map(|name| (*name).to_owned()).collect();
    in_step.sort();
    assert_eq!(in_step, in_model);
}

#[test]
fn inv_delivery_examples_preserve_batching_routes_and_exit() {
    let send = |from_user, route| Event::Send { from_user, route };
    let run = |events: Vec<Event>| {
        events
            .into_iter()
            .fold((State::default(), vec![]), |(s, mut typed), e| {
                let (next, effects) = step(&s, e);
                typed.extend(effects);
                (next, typed)
            })
    };

    let (s, typed) = run(vec![
        Event::Busy,
        send(false, Delivery::Auto),
        send(false, Delivery::Auto),
        Event::Idle,
    ]);
    assert_eq!(
        (s.queue, s.typed, s.idle, typed),
        (
            vec![],
            vec![1, 2],
            false,
            vec![Effect::Type(1), Effect::Type(2)]
        ),
        "B30: one idle types every pending Message, in order"
    );

    let (s, typed) = run(vec![Event::Idle, send(false, Delivery::Auto)]);
    assert_eq!(
        (s.typed, s.idle, typed),
        (vec![1], false, vec![Effect::Type(1)])
    );

    let (s, _) = run(vec![
        send(false, Delivery::Auto),
        send(false, Delivery::Drop),
        Event::UserDrop(1),
    ]);
    assert_eq!((s.queue, s.dropped), (vec![], vec![2, 1]));

    let (s, typed) = run(vec![
        send(false, Delivery::Auto),
        Event::ReceiverExit,
        Event::Idle,
    ]);
    assert_eq!((s.dropped, s.gone, typed), (vec![1], true, vec![]));
}

#[test]
fn inv_the_daemons_transitions_run_through_step() {
    let src = |file| {
        std::fs::read_to_string(format!("{}/src/{file}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    };
    let lib = src("lib.rs") + &src("receiver_view.rs") + &src("removal.rs");
    for event in [
        "Event::Send",
        "Event::Idle",
        "Event::ReceiverExit",
        "Event::UserDrop",
    ] {
        assert!(
            lib.contains(event),
            "lib.rs and removal.rs never build {event}"
        );
    }
}

#[test]
fn a35_reserved_projection_preserves_records_and_never_types() {
    for events in schedules() {
        let initial = events
            .iter()
            .fold(State::default(), |s, e| step(&s, e.clone()).0);
        for ending in [
            Event::ReceiverExit,
            Event::Idle,
            Event::Restart { alive: false },
            Event::Restart { alive: true },
        ] {
            let (after, effects) = step(&initial, crate::step::restart_event(true, ending));
            assert_eq!(after.queue, initial.queue);
            assert_eq!(after.typed, initial.typed);
            assert_eq!(after.dropped, initial.dropped);
            assert_eq!(after.next, initial.next);
            assert!(effects.is_empty());
        }
        let mut reserved = step(&initial, Event::Busy).0;
        for event in events {
            let (after, effects) = step(&reserved, crate::step::restart_event(true, event));
            assert!(effects.is_empty());
            assert_eq!(after.typed, initial.typed);
            assert_eq!(
                after.next as usize,
                1 + after.queue.len() + after.typed.len() + after.dropped.len()
            );
            reserved = after;
        }
    }
}

#[test]
fn a35_retirement_projection_preserves_records_and_never_types() {
    let send = |from_user, route| Event::Send { from_user, route };
    for events in schedules() {
        let initial = events
            .iter()
            .fold(State::default(), |s, e| step(&s, e.clone()).0);
        for event in [
            Event::ReceiverExit,
            Event::Idle,
            Event::Restart { alive: false },
            Event::Restart { alive: true },
            send(true, Delivery::Auto),
            send(false, Delivery::Drop),
        ] {
            let (after, effects) = step(&initial, crate::step::retirement_event(true, event));
            assert_eq!(after.queue, initial.queue);
            assert_eq!(after.typed, initial.typed);
            assert_eq!(after.dropped, initial.dropped);
            assert_eq!(after.next, initial.next);
            assert!(effects.is_empty());
        }
    }
}
