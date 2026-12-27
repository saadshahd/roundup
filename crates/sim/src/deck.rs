//! What a person or an agent could ask for; no two are alike.

use crate::stage::Stage;
use std::cell::RefCell;

const TASKS: [&str; 14] = [
    "Check",
    "Rewrite",
    "Translate",
    "Shorten",
    "Print",
    "Test",
    "Sort",
    "Count",
    "Compare",
    "Describe",
    "Repair",
    "Move",
    "Copy",
    "Hide",
];
const THINGS: [&str; 16] = [
    "the opening hours",
    "the price list",
    "the newsletter form",
    "the welcome mail",
    "the customer photos",
    "the login page",
    "the search box",
    "the invoice for Miller",
    "the hosting offers",
    "the map",
    "the list of helpers",
    "the shop banner",
    "the order numbers",
    "the winter sale",
    "the contact page",
    "the old backups",
];

/// Sentences in an order that the seed chooses, each drawn once, and none a part of another.
pub struct Deck(RefCell<Vec<String>>);

impl Deck {
    pub fn new(stage: &Stage) -> Self {
        let of = |task: &'static str| THINGS.map(|thing| format!("{task} {thing}."));
        let mut cards: Vec<String> = TASKS.into_iter().flat_map(of).collect();
        for at in (1..cards.len()).rev() {
            cards.swap(at, stage.between(0..at as u64 + 1) as usize);
        }
        Self(RefCell::new(cards))
    }

    pub fn draw(&self) -> String {
        self.0
            .borrow_mut()
            .pop()
            .expect("a run has fewer orders than there are sentences")
    }
}
