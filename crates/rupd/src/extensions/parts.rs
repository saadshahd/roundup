use std::collections::BTreeSet;

use contracts::extension::{
    Element, FactLine, KeyHint, MAX_CONTROLS, MAX_FACTS, MAX_KEY_HINTS, MAX_LABEL, MAX_PATH_NOTE,
    MAX_PATH_STEPS, MAX_PEEK_FACTS, MAX_SEGMENTS, MAX_SLOTS, MAX_TEXT_AREA, MAX_URL, MenuItem,
    Panel, PathAt, PathLink, PathStep, Peek, Segment, Slot,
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
            id,
            slots,
            tick,
            menu,
            peek,
        } => {
            if id.as_deref().is_some_and(long) {
                return Some("its id is too long".to_owned());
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
        Element::Text {
            link: Some(link), ..
        } if !linked(link) => Some("its link has no text or no http(s) address".to_owned()),
        Element::Select {
            label,
            name,
            options,
            value,
            action,
        } => {
            if unnamed(label) || unnamed(name) || options.is_empty() || options.len() > 100 {
                return Some("it has no label or name, or no options, or more than 100".to_owned());
            }
            if options.iter().enumerate().any(|(at, each)| {
                unnamed(&each.id)
                    || unnamed(&each.label)
                    || options.iter().take(at).any(|earlier| earlier.id == each.id)
            }) {
                return Some("an option has no id or label, or its id is not unique".to_owned());
            }
            if value
                .as_deref()
                .is_some_and(|value| !options.iter().any(|each| each.id == value))
            {
                return Some("its value is no option".to_owned());
            }
            control_action(action)
        }
        Element::Toggle {
            label,
            name,
            action,
            ..
        } => {
            if unnamed(label) || unnamed(name) {
                return Some("it has no label or name".to_owned());
            }
            control_action(action)
        }
        Element::TextArea {
            label,
            name,
            value,
            action,
        } => {
            if unnamed(label) || unnamed(name) {
                return Some("it has no label or name".to_owned());
            }
            if value
                .as_deref()
                .is_some_and(|value| value.chars().count() > MAX_TEXT_AREA as usize)
            {
                return Some(format!(
                    "its value is too long (at most {MAX_TEXT_AREA} characters)"
                ));
            }
            control_action(action)
        }
        Element::Progress { done, total, label } => (unnamed(label) || done > total)
            .then(|| "it has no label, or is done past its total".to_owned()),
        Element::Path { steps, .. } => path_cause(steps),
        Element::Facts { rows } => facts_cause(rows),
        Element::Fold {
            heading, children, ..
        } => {
            if unnamed(heading) {
                return Some("its heading is empty or too long".to_owned());
            }
            children.iter().find_map(|id| {
                (!matches!(panel.elements.get(id), Some(Element::WaitRow { .. })))
                    .then(|| format!("`{id}` is no wait-row"))
            })
        }
        Element::WaitRow {
            sentence,
            holder,
            second,
            ..
        } if sentence.as_deref().is_some_and(long)
            || holder.as_deref().is_some_and(long)
            || second.as_deref().is_some_and(long) =>
        {
            Some("its sentence, holder or second line is too long".to_owned())
        }
        _ => None,
    }
}

fn segments_cause(panel: &Panel, label: &str, value: &str, segments: &[Segment]) -> Option<String> {
    if unnamed(label) || segments.len() > MAX_SEGMENTS as usize {
        return Some(format!(
            "it has no label, or more than {MAX_SEGMENTS} segments"
        ));
    }
    if !value.is_empty() && !segments.iter().any(|segment| segment.id == value) {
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

fn path_cause(steps: &[PathStep]) -> Option<String> {
    if steps.len() > MAX_PATH_STEPS as usize {
        return Some(format!("it holds more than {MAX_PATH_STEPS} steps"));
    }
    steps.iter().find_map(|step| {
        if unnamed(&step.name)
            || step
                .note
                .as_deref()
                .is_some_and(|note| note.chars().count() > MAX_PATH_NOTE as usize)
        {
            Some(format!(
                "the step `{}` has no name, or a name or note too long",
                step.name
            ))
        } else if step.link.as_ref().is_some_and(|link| !linked(link))
            || step.note_link.as_ref().is_some_and(|link| !linked(link))
        {
            Some(format!(
                "the link of `{}` has no text or no http(s) address",
                step.name
            ))
        } else if matches!(&step.at, Some(PathAt::Agent { name }) if unnamed(name))
            || matches!(&step.at, Some(PathAt::Label { text }) if unnamed(text))
        {
            Some(format!("the Agent or word at `{}` has no name", step.name))
        } else if step.action.as_ref().is_some_and(|action| {
            action.name.is_empty()
                || long(&action.name)
                || !(action.args.is_null() || action.args.is_object())
                || action.ask.is_some()
                || action.answer.is_some()
                || action.sheet.is_some()
        }) {
            Some(format!(
                "the action of `{}` is not a plain action or an open",
                step.name
            ))
        } else {
            None
        }
    })
}

fn linked(link: &PathLink) -> bool {
    !unnamed(&link.text) && web(&link.url)
}

fn control_action(action: &contracts::extension::PanelAction) -> Option<String> {
    (!plain(action) || action.sheet.is_some())
        .then(|| "its action is not a plain action".to_owned())
}

fn web(url: &str) -> bool {
    url.chars().count() <= MAX_URL as usize
        && (url.starts_with("https://") || url.starts_with("http://"))
        && !url.chars().any(char::is_whitespace)
}

fn facts_cause(rows: &[FactLine]) -> Option<String> {
    (rows.len() > MAX_FACTS as usize
        || rows.iter().any(|row| {
            unnamed(&row.label)
                || long(&row.value)
                || row.link.as_ref().is_some_and(|link| !linked(link))
        }))
    .then(|| {
        format!("it holds more than {MAX_FACTS} rows, or one unnamed, too long or badly linked")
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
        && (long(&peek.id)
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
