use std::collections::BTreeSet;

use contracts::extension::{
    Element, KeyHint, MAX_CONTROLS, MAX_KEY_HINTS, MAX_LABEL, MAX_PEEK_FACTS, MAX_SEGMENTS,
    MAX_SLOTS, MenuItem, Panel, Peek, Segment, Slot,
};

use super::panels::{menu_cause, plain};

const APP_KEYS: [&str; 4] = ["J", "K", "M", "X"];

pub(super) fn letter(key: &str) -> bool {
    matches!(key.as_bytes(), [b'A'..=b'Z']) && !APP_KEYS.contains(&key)
}

fn long(text: &str) -> bool {
    text.chars().count() > MAX_LABEL as usize
}

fn unnamed(text: &str) -> bool {
    text.is_empty() || long(text)
}

pub(super) fn cause(panel: &Panel, element: &Element) -> Option<String> {
    match element {
        Element::Header {
            mark,
            title,
            note,
            start,
            end,
            ..
        } => {
            if unnamed(title)
                || note.as_deref().is_some_and(long)
                || mark
                    .as_deref()
                    .is_some_and(|mark| mark.is_empty() || mark.chars().count() > 2)
            {
                return Some("its title, note or mark is empty or too long".to_owned());
            }
            if start.len() > MAX_CONTROLS as usize || end.len() > MAX_CONTROLS as usize {
                return Some(format!("it holds more than {MAX_CONTROLS} controls a side"));
            }
            start.iter().chain(end).find_map(|id| {
                (!matches!(
                    panel.elements.get(id),
                    Some(Element::Segments { .. } | Element::Button { .. })
                ))
                .then(|| format!("`{id}` is no segments or button"))
            })
        }
        Element::Segments {
            label,
            value,
            segments,
            ..
        } => segments_cause(panel, label, value, segments),
        Element::List { label, children } => {
            if unnamed(label) {
                return Some("its label is empty or too long".to_owned());
            }
            children.iter().find_map(|id| {
                (!matches!(panel.elements.get(id), Some(Element::ListRow { .. })))
                    .then(|| format!("`{id}` is no list-row"))
            })
        }
        Element::ListRow {
            title,
            lead,
            slots,
            tick,
            menu,
            peek,
        } => {
            if lead.as_deref().is_some_and(long) {
                return Some("its lead is too long".to_owned());
            }
            if tick
                .as_ref()
                .is_some_and(|tick| !plain(&tick.action) || tick.action.sheet.is_some())
            {
                return Some("its tick has no plain action".to_owned());
            }
            item_cause(panel, title, slots, menu.as_deref(), peek.as_ref())
        }
        Element::KeyHints { hints } => hints_cause(hints),
        _ => None,
    }
}

fn segments_cause(panel: &Panel, label: &str, value: &str, segments: &[Segment]) -> Option<String> {
    if unnamed(label) || segments.len() > MAX_SEGMENTS as usize {
        return Some(format!(
            "it has no label, or more than {MAX_SEGMENTS} segments"
        ));
    }
    if !segments.iter().any(|segment| segment.id == value) {
        return Some(format!("its value `{value}` is no segment"));
    }
    segments.iter().find_map(|segment| {
        let others = panel.elements.values().any(|each| {
            matches!(each, Element::Segments { segments, .. }
                if segments.iter().any(|other| other.id == segment.id && !std::ptr::eq(other, segment)))
        });
        if unnamed(&segment.id) || unnamed(&segment.label) {
            Some("a segment has no id or label, or one too long".to_owned())
        } else if others || panel.elements.contains_key(&segment.id) {
            Some(format!("the segment id `{}` is not unique", segment.id))
        } else if !plain(&segment.action) || segment.action.sheet.is_some() {
            Some(format!("the segment `{}` has no plain action", segment.id))
        } else {
            None
        }
    })
}

fn hints_cause(hints: &[KeyHint]) -> Option<String> {
    (hints.len() > MAX_KEY_HINTS as usize
        || hints.iter().any(|hint| {
            unnamed(&hint.label)
                || hint.keys.is_empty()
                || hint.keys.len() > MAX_CONTROLS as usize
                || hint.keys.iter().any(|key| unnamed(key))
        }))
    .then(|| format!("it holds more than {MAX_KEY_HINTS} hints, or one with no key or label"))
}

pub(super) fn item_cause(
    panel: &Panel,
    title: &str,
    slots: &[Slot],
    menu: Option<&[MenuItem]>,
    peek: Option<&Peek>,
) -> Option<String> {
    if unnamed(title) {
        return Some("its title is empty or too long".to_owned());
    }
    if slots.len() > MAX_SLOTS as usize {
        return Some(format!("it holds more than {MAX_SLOTS} slots"));
    }
    for slot in slots {
        match (&slot.text, &slot.chip) {
            (Some(text), None) if !long(text) => {}
            (None, Some(chip))
                if slot.look.is_none()
                    && matches!(panel.elements.get(chip), Some(Element::Chip { .. })) => {}
            (None, Some(chip)) => return Some(format!("`{chip}` is no chip")),
            _ => return Some("a slot holds one text or one chip id".to_owned()),
        }
    }
    if let Some(peek) = peek
        && (long(&peek.lead)
            || peek.facts.len() > MAX_PEEK_FACTS as usize
            || peek
                .facts
                .iter()
                .any(|fact| unnamed(&fact.label) || long(&fact.value)))
    {
        return Some(format!(
            "its peek holds more than {MAX_PEEK_FACTS} facts, or one unnamed or too long"
        ));
    }
    menu.and_then(|items| menu_cause(panel, items, 1, &mut BTreeSet::new()))
}

pub(super) fn keys_cause(panel: &Panel) -> Option<String> {
    let mut seen = BTreeSet::new();
    panel
        .elements
        .values()
        .flat_map(|element| match element {
            Element::Button { key, .. } => key.iter().collect::<Vec<_>>(),
            Element::Segments { key, segments, .. } => key
                .iter()
                .chain(segments.iter().filter_map(|segment| segment.key.as_ref()))
                .collect(),
            _ => Vec::new(),
        })
        .find_map(|key| {
            if letter(key) {
                (!seen.insert(key.as_str())).then(|| format!("the key `{key}` is taken twice"))
            } else {
                Some(format!("`{key}` is no key a panel may take"))
            }
        })
}
