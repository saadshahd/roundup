use std::collections::BTreeMap;

pub enum Addressee {
    User,
    Agent(String),
}

pub struct Ask {
    pub asker: String,
    pub to: Addressee,
    pub relays: Option<String>,
}

pub enum Reach {
    Reachable,
    Stopped(String),
    Unreachable(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hold {
    NeedsYou(String),
    Blocked(String),
    Relays,
}

pub fn shown(status: &contracts::Status, hold: Option<&Hold>) -> contracts::Status {
    use contracts::{Kind, Status, Weight};
    let own_ask = status.kind == Kind::NeedsYou
        && status
            .waiting
            .as_ref()
            .is_some_and(|waiting| waiting.weight == Weight::Deep);
    let (kind, label) = match hold {
        Some(Hold::Blocked(label)) if own_ask || status.kind == Kind::Idle => {
            (Kind::Blocked, label.clone())
        }
        Some(Hold::NeedsYou(label))
            if !label.is_empty() && (own_ask || status.kind == Kind::Idle) =>
        {
            (Kind::NeedsYou, label.clone())
        }
        Some(Hold::Relays) if own_ask => (Kind::Idle, "idle".to_owned()),
        _ => return status.clone(),
    };
    Status {
        kind,
        label,
        since: status.since,
        finished: status.finished.clone(),
        waiting: None,
    }
}

pub fn holders(asks: &[Ask], reach: impl Fn(&str) -> Reach) -> BTreeMap<String, Hold> {
    let user_asks: Vec<&str> = asks
        .iter()
        .filter(|ask| matches!(ask.to, Addressee::User) && ask.relays.is_none())
        .map(|ask| ask.asker.as_str())
        .collect();
    let mut holds = BTreeMap::new();
    for ask in asks {
        match &ask.to {
            Addressee::User => {
                let relayed = ask
                    .relays
                    .as_deref()
                    .is_some_and(|c| user_asks.contains(&c));
                if !relayed {
                    holds.insert(ask.asker.clone(), Hold::NeedsYou(String::new()));
                }
            }
            Addressee::Agent(name) => {
                let hold = match reach(name) {
                    Reach::Reachable => Hold::Blocked(format!("waits on {name}")),
                    Reach::Stopped(role) => {
                        let waiting = asks
                            .iter()
                            .filter(|other| matches!(&other.to, Addressee::Agent(n) if n == name))
                            .count();
                        Hold::NeedsYou(format!("{role} stopped · {waiting} waiting"))
                    }
                    Reach::Unreachable(cause) => {
                        Hold::NeedsYou(format!("can't reach {name}: {cause}"))
                    }
                };
                match holds.get(&ask.asker) {
                    Some(Hold::NeedsYou(_)) => {}
                    _ => {
                        holds.insert(ask.asker.clone(), hold);
                    }
                }
            }
        }
    }
    holds
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug)]
    enum Event {
        ChildMessagesDoor,
        ChildTerminalAsk,
        ChildDialog,
        DoorRelaysDialog,
        DoorStops,
        DoorStarts,
        UserAnswersDoor,
    }

    #[derive(Default)]
    struct World {
        messaged: bool,
        terminal: bool,
        dialog: bool,
        relay: bool,
        door_asks: bool,
        stopped: bool,
    }

    impl World {
        fn apply(&mut self, event: Event) {
            match event {
                Event::ChildMessagesDoor => self.messaged = true,
                Event::ChildTerminalAsk => self.terminal = true,
                Event::ChildDialog => self.dialog = true,
                Event::DoorRelaysDialog => self.relay = self.dialog,
                Event::DoorStops => self.stopped = true,
                Event::DoorStarts => self.stopped = false,
                Event::UserAnswersDoor => {
                    self.door_asks = false;
                    self.relay = false;
                    self.messaged = false;
                }
            }
            if self.messaged && !self.stopped {
                self.door_asks = true;
            }
        }

        fn asks(&self) -> Vec<Ask> {
            let child = |to| Ask {
                asker: "child".into(),
                to,
                relays: None,
            };
            let mut asks = vec![];
            if self.messaged {
                asks.push(child(Addressee::Agent("Door".into())));
            }
            if self.terminal || self.dialog {
                asks.push(child(Addressee::User));
            }
            if self.relay {
                asks.push(Ask {
                    asker: "Door".into(),
                    to: Addressee::User,
                    relays: Some("child".into()),
                });
            }
            if self.door_asks && !self.stopped {
                asks.push(Ask {
                    asker: "Door".into(),
                    to: Addressee::User,
                    relays: None,
                });
            }
            asks
        }
    }

    fn permutations(items: &mut Vec<Event>, at: usize, out: &mut Vec<Vec<Event>>) {
        if at == items.len() {
            out.push(items.clone());
            return;
        }
        for i in at..items.len() {
            items.swap(at, i);
            permutations(items, at + 1, out);
            items.swap(at, i);
        }
    }

    fn reach(world: &World) -> impl Fn(&str) -> Reach + '_ {
        move |_| {
            if world.stopped {
                Reach::Stopped("Door".into())
            } else {
                Reach::Reachable
            }
        }
    }

    #[test]
    fn oap4_every_order_of_events_leaves_one_holder_per_ask() {
        use Event::*;
        let mut events = vec![
            ChildMessagesDoor,
            ChildTerminalAsk,
            ChildDialog,
            DoorRelaysDialog,
            DoorStops,
            DoorStarts,
            UserAnswersDoor,
        ];
        let mut orders = vec![];
        permutations(&mut events, 0, &mut orders);
        assert_eq!(orders.len(), 5040);
        for order in orders {
            let mut world = World::default();
            for event in order.iter().copied() {
                world.apply(event);
                let asks = world.asks();
                let holds = holders(&asks, reach(&world));
                let user_asks = asks
                    .iter()
                    .filter(|a| matches!(a.to, Addressee::User) && a.relays.is_none())
                    .count();
                let message_asks = asks
                    .iter()
                    .filter(|a| matches!(a.to, Addressee::Agent(_)))
                    .count();
                let needs_you = holds
                    .values()
                    .filter(|h| matches!(h, Hold::NeedsYou(_)))
                    .count();
                let door_holds_relay =
                    world.relay && !(world.terminal || world.dialog) && holds.contains_key("Door");
                assert!(!door_holds_relay || world.door_asks, "{order:?}");
                let child_user = (world.terminal || world.dialog) as usize;
                let door_user = (world.door_asks && !world.stopped) as usize;
                assert_eq!(user_asks, child_user + door_user, "{order:?}");
                let fallback = (message_asks > 0 && world.stopped && child_user == 0) as usize;
                assert_eq!(needs_you, child_user + door_user + fallback, "{order:?}");
                if world.relay && !world.door_asks {
                    assert!(!holds.contains_key("Door"), "{order:?}");
                }
                if world.messaged && !world.stopped && child_user == 0 {
                    assert_eq!(
                        holds.get("child"),
                        Some(&Hold::Blocked("waits on Door".into())),
                        "{order:?}"
                    );
                }
            }
        }
    }

    fn status(kind: contracts::Kind, weight: contracts::Weight) -> contracts::Status {
        contracts::Status {
            kind,
            label: "asks".into(),
            since: 5,
            finished: "0".into(),
            waiting: (kind == contracts::Kind::NeedsYou).then(|| {
                Box::new(contracts::WaitingRecord {
                    weight,
                    ask: None,
                    keys: None,
                    was_doing: None,
                })
            }),
        }
    }

    #[test]
    fn oap1_a_held_ask_changes_only_the_asks_the_holder_function_names() {
        use contracts::{Kind, Weight};
        let judged = status(Kind::NeedsYou, Weight::Deep);
        let blocked = shown(&judged, Some(&Hold::Blocked("waits on Door".into())));
        assert_eq!(
            (blocked.kind, blocked.label.as_str()),
            (Kind::Blocked, "waits on Door")
        );
        assert_eq!(blocked.since, 5);
        let relayed = shown(&judged, Some(&Hold::Relays));
        assert_eq!(relayed.kind, Kind::Idle);
        let dialog = status(Kind::NeedsYou, Weight::Quick);
        assert_eq!(shown(&dialog, Some(&Hold::Relays)), dialog);
        assert_eq!(
            shown(&dialog, Some(&Hold::Blocked("waits on Door".into()))),
            dialog
        );
        assert_eq!(shown(&judged, Some(&Hold::NeedsYou(String::new()))), judged);
        let working = status(Kind::Working, Weight::Deep);
        assert_eq!(
            shown(&working, Some(&Hold::Blocked("waits on Door".into()))),
            working
        );
        let idle = status(Kind::Idle, Weight::Deep);
        let stuck = shown(
            &idle,
            Some(&Hold::NeedsYou("Door stopped · 1 waiting".into())),
        );
        assert_eq!(
            (stuck.kind, stuck.label.as_str()),
            (Kind::NeedsYou, "Door stopped · 1 waiting")
        );
    }

    #[test]
    fn oap2_a_stopped_door_leaves_the_ask_with_the_child() {
        let asks = [Ask {
            asker: "child".into(),
            to: Addressee::Agent("Door".into()),
            relays: None,
        }];
        let holds = holders(&asks, |_| Reach::Stopped("Door".into()));
        assert_eq!(
            holds.get("child"),
            Some(&Hold::NeedsYou("Door stopped · 1 waiting".into()))
        );
        assert!(!holds.contains_key("Door"));
    }
}
