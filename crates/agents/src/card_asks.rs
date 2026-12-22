use contracts::agent::CardAsk;
use serde_json::Value;

pub(crate) fn read(text: &str) -> Option<Vec<CardAsk>> {
    let mut found = None;
    let mut open: Option<Vec<&str>> = None;
    for line in text.lines() {
        match (&mut open, line.trim()) {
            (None, "```card") => open = Some(Vec::new()),
            (Some(body), "```") => {
                let card = serde_norway::from_str::<Value>(&body.join("\n"));
                open = None;
                match card {
                    Ok(card) if card.get("asks").is_some() => found = Some(card),
                    Ok(_) => {}
                    Err(error) => log::warn!("agents: a moo card does not parse: {error}"),
                }
            }
            (Some(body), _) => body.push(line),
            (None, _) => {}
        }
    }
    let card = found?;
    let Some(list) = card.get("asks").and_then(Value::as_array) else {
        log::warn!("agents: a moo card's asks are not a list; keeping the last list");
        return None;
    };
    Some(list.iter().filter_map(ask).collect())
}

fn ask(entry: &Value) -> Option<CardAsk> {
    let text = |key: &str| entry.get(key).and_then(Value::as_str).map(str::to_owned);
    let mut ask = CardAsk {
        ask: text("ask").filter(|text| !text.is_empty())?,
        where_: text("where"),
        proof: text("proof"),
        state: contracts::agent::CardAskState::Open,
    };
    ask.state = state(&ask, &Default::default());
    Some(ask)
}

fn numbers(text: &str) -> Vec<u32> {
    let mut found = Vec::new();
    let mut before = None;
    for (at, c) in text.char_indices() {
        if c == '#' && !before.is_some_and(|b: char| b.is_alphanumeric() || b == '/' || b == '_') {
            let digits: String = text[at + 1..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            if let Ok(n) = digits.parse::<u32>() {
                found.push(n);
            }
        }
        before = Some(c);
    }
    found
}

pub(crate) fn named(ask: &CardAsk) -> Vec<u32> {
    ask.where_.as_deref().map(numbers).unwrap_or_default()
}

pub(crate) fn state(
    ask: &CardAsk,
    reads: &std::collections::BTreeMap<u32, bool>,
) -> contracts::agent::CardAskState {
    use contracts::agent::CardAskState::{Done, Open};
    if ask.proof.as_deref().is_some_and(|proof| !proof.is_empty()) {
        return Done;
    }
    let named = named(ask);
    if !named.is_empty() && named.iter().all(|n| reads.get(n) == Some(&true)) {
        Done
    } else {
        Open
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use contracts::agent::CardAskState::{Done, Open};

    fn at(place: Option<&str>, proof: Option<&str>) -> CardAsk {
        CardAsk {
            ask: "a".into(),
            where_: place.map(Into::into),
            proof: proof.map(Into::into),
            state: Open,
        }
    }

    fn reads(list: &[(u32, bool)]) -> std::collections::BTreeMap<u32, bool> {
        list.iter().copied().collect()
    }

    #[test]
    fn a8666b_proof_makes_an_ask_done() {
        assert_eq!(state(&at(Some("#1"), Some("merged")), &reads(&[])), Done);
        assert_eq!(state(&at(None, Some("")), &reads(&[])), Open);
    }

    #[test]
    fn a8666b_every_named_issue_and_pr_done_makes_it_done() {
        let place = Some("#1 and #2, org/repo#3");
        let both = reads(&[(1, true), (2, true)]);
        assert_eq!(state(&at(place, None), &both), Done);
        assert_eq!(state(&at(place, None), &reads(&[(1, true)])), Open);
    }

    #[test]
    fn a8666b_not_planned_and_unmerged_leave_it_open() {
        let mixed = reads(&[(1, true), (2, false)]);
        assert_eq!(state(&at(Some("#1 #2"), None), &mixed), Open);
    }

    #[test]
    fn a8666b_an_ask_naming_no_number_stays_open_without_proof() {
        assert_eq!(state(&at(Some("src/a.rs"), None), &reads(&[])), Open);
        assert_eq!(state(&at(None, None), &reads(&[])), Open);
    }
}
