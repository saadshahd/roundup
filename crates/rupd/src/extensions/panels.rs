use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use contracts::extension::{
    By, Capability, ChartArrow, ChartState, CurrentPanel, Element, MAX_CHART_ARROWS,
    MAX_CHART_STATES, MAX_COLUMN_CARDS, MAX_COLUMNS, MAX_EXCERPT, MAX_INPUT, MAX_LABEL,
    MAX_MENU_DEPTH, MAX_MENU_ITEMS, MAX_OUTCOMES, MAX_RECENT, MAX_SHEET_FIELDS, MAX_STEPS,
    MAX_TALLIES, MAX_TEXT_AREA, MenuItem, Panel, PanelAction, PanelClick, PathStep, Refused,
    ToExtension, Via,
};
use contracts::{Actor, EventData};
use parking_lot::Mutex;
use rpc::{RpcError, code};
use rusqlite::Connection;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::child::{Child, Shown as FromChild};
use super::{Daemon, Host, parts};

const MAX_ELEMENTS: usize = 500;

pub(super) struct Renders(Mutex<Connection>);

impl Renders {
    pub(super) fn open(path: &Path) -> rusqlite::Result<Self> {
        let db = Connection::open(path)?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        Ok(Self(Mutex::new(db)))
    }

    pub(super) fn mint(&self, dir: &str) -> rusqlite::Result<u64> {
        let db = self.0.lock();
        db.execute("INSERT INTO panel_render(dir) VALUES (?1)", [dir])?;
        let id = db.last_insert_rowid();
        db.execute("DELETE FROM panel_render WHERE id < ?1", [id])?;
        Ok(u64::try_from(id).unwrap_or_default())
    }
}

impl Host {
    pub(super) async fn answer_shows(
        daemon: Arc<Daemon>,
        dir: String,
        child: Arc<Child>,
        mut shown: mpsc::UnboundedReceiver<FromChild>,
    ) {
        while let Some(frame) = shown.recv().await {
            match frame {
                FromChild::Health { note } => {
                    daemon.extensions.health(&dir, &child, &note);
                    daemon.bus.emit(Actor::daemon(), EventData::RailChanged);
                }
                FromChild::Problem { cause } => {
                    daemon.extensions.problem_of(&daemon, &dir, cause);
                }
                FromChild::Panel { ask, panel } => {
                    let roots = todo_roots(
                        daemon
                            .rail()
                            .await
                            .unwrap_or_default()
                            .iter()
                            .filter_map(|node| node.worktree())
                            .map(|worktree| PathBuf::from(worktree.path)),
                    );
                    let outcome = daemon.extensions.show(&dir, &child, &roots, panel);
                    let (render, refused) = match outcome {
                        Ok(render) => (Some(render.to_string()), None),
                        Err(refused) => (None, Some(refused)),
                    };
                    let answer = ToExtension::Shown {
                        ask,
                        render: render.clone(),
                        refused,
                    };
                    let _ = child.send(&answer).await;
                    if let Some(render) = render {
                        daemon.bus.emit(
                            Actor::daemon(),
                            EventData::PanelChanged {
                                dir: dir.clone(),
                                render,
                            },
                        );
                    }
                }
            }
        }
    }

    fn health(&self, dir: &str, child: &Child, note: &str) {
        let mut state = self.state.lock();
        if let Some(loaded) = state.loaded.get_mut(dir)
            && loaded.live.as_ref().is_some_and(|live| live.id == child.id)
        {
            loaded.health = Some(
                note.chars()
                    .take(contracts::extension::MAX_NOTE as usize)
                    .collect(),
            );
        }
    }

    fn show(
        &self,
        dir: &str,
        child: &Child,
        roots: &[PathBuf],
        panel: Panel,
    ) -> Result<u64, Refused> {
        let refuse = |code: &str, cause: String| Refused {
            code: code.into(),
            cause,
        };
        let roots: Vec<&Path> = roots.iter().map(PathBuf::as_path).collect();
        if let Some(cause) = invalid(&panel, &roots) {
            return Err(refuse("invalid", cause));
        }
        let mut state = self.state.lock();
        let loaded = state
            .loaded
            .get_mut(dir)
            .filter(|loaded| loaded.live.as_ref().is_some_and(|live| live.id == child.id))
            .ok_or_else(|| refuse("stale", "this process is no longer the Extension's".into()))?;
        if !loaded.granted.contains(&Capability::Panel) {
            return Err(refuse(
                "forbidden",
                format!("{} is not granted the panel capability", loaded.name),
            ));
        }
        let asks_item = panel.elements.values().any(
            |element| matches!(element, Element::Button { action, .. } if action.ask.is_some()),
        );
        if asks_item && !loaded.granted.contains(&Capability::Asks) {
            return Err(refuse(
                "forbidden",
                format!("{} is not granted the asks capability", loaded.name),
            ));
        }
        let answers = panel.elements.values().any(
            |element| matches!(element, Element::Button { action, .. } if action.answer.is_some()),
        );
        if answers && !loaded.granted.contains(&Capability::TodosOwn) {
            return Err(refuse(
                "forbidden",
                format!("{} is not granted the todos.own capability", loaded.name),
            ));
        }
        let render = self
            .renders
            .lock()
            .as_ref()
            .ok_or_else(|| refuse("internal", "the render counter is not open".into()))?
            .mint(dir)
            .map_err(|err| refuse("internal", err.to_string()))?;
        loaded.shown = Some(Shown {
            render,
            panel,
            used: false,
        });
        Ok(render)
    }

    #[cfg(test)]
    pub(crate) fn show_for_test(&self, dir: &str, panel: Panel) {
        self.state.lock().loaded.insert(
            dir.into(),
            super::Loaded {
                fingerprint: String::new(),
                name: dir.into(),
                uses: Vec::new(),
                granted: vec![Capability::Panel],
                declared: Vec::new(),
                live: None,
                shown: Some(Shown {
                    render: 1,
                    panel,
                    used: false,
                }),
                health: None,
                settings: Vec::new(),
                last_answer: contracts::extension::LastAnswer::default(),
                description: None,
                off: false,
                toggles: agents::claude_code::Toggles::default(),
                bundled: false,
            },
        );
    }

    pub(crate) fn panel(&self, dir: &str) -> CurrentPanel {
        let state = self.state.lock();
        let loaded = state.loaded.get(dir);
        let shown = loaded.and_then(|loaded| loaded.shown.as_ref());
        CurrentPanel {
            dir: dir.into(),
            render: shown.map(|shown| shown.render.to_string()),
            panel: shown.map(|shown| shown.panel.clone()),
            health: loaded.and_then(|loaded| loaded.health.clone()),
        }
    }

    pub(crate) async fn click(&self, p: PanelClick) -> Result<(), RpcError> {
        let invalid = |message: String| RpcError::new(code::INVALID_PARAMS, message);
        let stale = || {
            RpcError::conflict(format!(
                "stale: render {} is not what any Extension shows now",
                p.render
            ))
        };
        let render: u64 = p.render.parse().map_err(|_| stale())?;
        let inputs = match &p.inputs {
            Value::Null => json!({}),
            inputs @ Value::Object(_) => inputs.clone(),
            _ => return Err(invalid("inputs must be an object".into())),
        };
        let (child, action, args) = {
            let mut state = self.state.lock();
            let (child, shown) = state
                .loaded
                .values_mut()
                .find_map(|loaded| {
                    let live = loaded.live.clone()?;
                    loaded
                        .shown
                        .as_mut()
                        .filter(|shown| shown.render == render)
                        .map(|shown| (live, shown))
                })
                .ok_or_else(stale)?;
            let Some(action) = pressed(&shown.panel, &p.element) else {
                return Err(invalid(format!("element `{}` is no button", p.element)));
            };
            if is_off(&shown.panel, &p.element) {
                return Err(invalid(format!("element `{}` is off", p.element)));
            }
            if action.sheet.is_some() {
                return Err(invalid(format!(
                    "element `{}` opens a sheet and is never pressed",
                    p.element
                )));
            }
            if action.ask.is_some() {
                return Err(invalid(format!(
                    "element `{}` opens the Ask bar and is never pressed",
                    p.element
                )));
            }
            if action.answer.is_some() {
                return Err(invalid(format!(
                    "element `{}` answers through the App's `todo.answer` and is never pressed",
                    p.element
                )));
            }
            if action.open.is_some() {
                return Err(invalid(format!(
                    "element `{}` opens an Agent through the App and is never pressed",
                    p.element
                )));
            }
            if shown.used {
                return Err(RpcError::conflict(format!(
                    "used: render {} was already pressed",
                    p.render
                )));
            }
            let mut args = Some(action.args.clone())
                .filter(|args| !args.is_null())
                .unwrap_or_else(|| json!({}));
            if let Some(Element::Columns { columns, .. }) = shown.panel.elements.get(&p.element) {
                let named = |key: &str| inputs.get(key).and_then(Value::as_str);
                let (Some(card), Some(column)) = (named("card"), named("column")) else {
                    return Err(invalid(format!(
                        "element `{}` takes a drop naming `card` and `column`",
                        p.element
                    )));
                };
                if !columns.iter().any(|each| each.id == column)
                    || !columns
                        .iter()
                        .any(|each| each.cards.iter().any(|id| id == card))
                {
                    return Err(invalid(format!(
                        "element `{}` holds no such card or column",
                        p.element
                    )));
                }
                if let Value::Object(map) = &mut args {
                    map.insert("card".into(), json!(card));
                    map.insert("column".into(), json!(column));
                }
            }
            if let Some(cause) = control_cause(&shown.panel, &p.element, &inputs) {
                return Err(invalid(cause));
            }
            let action = action.name.clone();
            shown.used = true;
            (child, action, args)
        };
        let id = format!(
            "c{}-{}",
            provenance::now_ms(),
            self.clicks.fetch_add(1, Ordering::Relaxed)
        );
        child
            .send(&ToExtension::Click {
                id,
                render: p.render,
                element: p.element,
                action,
                args,
                inputs,
                by: By::User,
                via: Via::App,
            })
            .await
            .map_err(|_| RpcError::conflict("stale: the Extension's process ended"))
    }
}

fn is_off(panel: &Panel, element: &str) -> bool {
    match panel.elements.get(element) {
        Some(Element::Button { off, .. }) => *off == Some(true),
        Some(_) => false,
        None => panel.elements.values().any(|each| match each {
            Element::Segments { off, segments, .. } => {
                *off == Some(true) && segments.iter().any(|segment| segment.id == element)
            }
            _ => false,
        }),
    }
}

fn pressed<'a>(panel: &'a Panel, element: &str) -> Option<&'a PanelAction> {
    fn find<'a>(items: &'a [MenuItem], element: &str) -> Option<&'a PanelAction> {
        items.iter().find_map(|item| match item {
            MenuItem::Action { id, action, .. } if id == element => Some(action.as_ref()),
            MenuItem::Submenu { items, .. } => find(items, element),
            _ => None,
        })
    }
    fn within<'a>(each: &'a Element, element: &str) -> Option<&'a PanelAction> {
        match each {
            Element::WaitRow {
                menu: Some(items), ..
            }
            | Element::Card {
                menu: Some(items), ..
            }
            | Element::ListRow {
                menu: Some(items), ..
            } => find(items, element),
            Element::Segments { segments, .. } => segments
                .iter()
                .find(|segment| segment.id == element)
                .map(|segment| &segment.action),
            _ => None,
        }
    }
    match panel.elements.get(element) {
        Some(Element::Button { action, .. }) => Some(action),
        Some(Element::Sheet { send, .. }) => Some(&send.action),
        Some(Element::Columns { drop, .. }) => drop.as_ref(),
        Some(Element::Input { action, .. }) => action.as_ref(),
        Some(Element::ListRow { tick, .. }) => tick.as_ref().map(|tick| &tick.action),
        Some(
            Element::Select { action, .. }
            | Element::Toggle { action, .. }
            | Element::TextArea { action, .. },
        ) => Some(action),
        Some(_) => None,
        None => step_action(panel, element).or_else(|| {
            panel
                .elements
                .values()
                .find_map(|each| within(each, element))
        }),
    }
}

type Fits<'a> = Box<dyn Fn(&str) -> bool + 'a>;

fn control_cause(panel: &Panel, element: &str, inputs: &Value) -> Option<String> {
    let (name, fits): (&str, Fits) = match panel.elements.get(element)? {
        Element::Select { name, options, .. } => (
            name,
            Box::new(|value| options.iter().any(|each| each.id == value)),
        ),
        Element::Toggle { name, .. } => (name, Box::new(|value| matches!(value, "true" | "false"))),
        Element::TextArea { name, .. } => (
            name,
            Box::new(|value| value.chars().count() <= MAX_TEXT_AREA as usize),
        ),
        Element::Input {
            name,
            action: Some(_),
            ..
        } => (
            name,
            Box::new(|value| value.chars().count() <= MAX_INPUT as usize),
        ),
        _ => return None,
    };
    let value = inputs.get(name).and_then(Value::as_str);
    (!value.is_some_and(fits))
        .then(|| format!("element `{element}` takes a fitting value in `inputs` under `{name}`"))
}

fn step_action<'a>(panel: &'a Panel, element: &str) -> Option<&'a PanelAction> {
    let (path, index) = element.rsplit_once('#')?;
    let Some(Element::Path { steps, .. }) = panel.elements.get(path) else {
        return None;
    };
    let step = steps.get(index.parse::<usize>().ok()?)?;
    step.action
        .as_ref()
        .or_else(|| step.button.as_ref().map(|button| &button.action))
}

pub(super) struct Shown {
    pub render: u64,
    pub panel: Panel,
    pub used: bool,
}

pub(super) fn invalid(panel: &Panel, roots: &[&Path]) -> Option<String> {
    if panel.elements.len() > MAX_ELEMENTS {
        return Some(format!("a panel holds at most {MAX_ELEMENTS} elements"));
    }
    if !panel.elements.contains_key(&panel.root) {
        return Some(format!("the root `{}` is no element", panel.root));
    }
    let cap = MAX_LABEL as usize;
    let long = |text: &str| text.chars().count() > cap;
    for (id, element) in &panel.elements {
        let cause = match element {
            Element::Heading { text, .. }
            | Element::Text { text, .. }
            | Element::Chip { text, .. }
                if long(text) =>
            {
                Some("text")
            }
            Element::Row { title, since, .. }
                if long(title) || since.as_deref().is_some_and(long) =>
            {
                Some("title")
            }
            Element::Button {
                label, action, row, ..
            } if long(label)
                || long(&action.name)
                || row.as_ref().is_some_and(|row| {
                    row.note.as_deref().is_some_and(long) || row.side.as_deref().is_some_and(long)
                }) =>
            {
                Some("label")
            }
            Element::Button { action, .. }
                if action.name.is_empty()
                    || !(action.args.is_null() || action.args.is_object())
                    || action.open.as_ref().is_some_and(|open| {
                        open.agent.is_empty()
                            || long(&open.agent)
                            || action.name != "open"
                            || action.ask.is_some()
                            || action.answer.is_some()
                    }) =>
            {
                Some("action")
            }
            Element::Sentence { parts }
                if parts
                    .iter()
                    .any(|part| long(&part.text) || part.text.is_empty()) =>
            {
                Some("text")
            }
            Element::Input { label, name, .. } if long(label) || long(name) || name.is_empty() => {
                Some("input")
            }
            Element::WaitRow { title, .. } if long(title) => Some("title"),
            Element::StepTrack {
                steps,
                at,
                passed,
                actions,
                label,
                skipped,
                ..
            } if long(label)
                || skipped.iter().enumerate().any(|(at, step)| {
                    usize::try_from(*step).map_or(true, |step| step >= steps.len())
                        || skipped.iter().take(at).any(|earlier| earlier == step)
                })
                || actions.len() > steps.len()
                || actions.iter().flatten().any(|action| {
                    action.open.is_none()
                        || action.name != "open"
                        || action.ask.is_some()
                        || action.answer.is_some()
                })
                || steps.len() > MAX_STEPS as usize
                || steps.iter().any(|step| step.is_empty() || long(step))
                || usize::try_from(*at).map_or(true, |at| at >= steps.len())
                || passed.iter().any(|step| {
                    usize::try_from(*step).map_or(true, |step| step >= steps.len())
                }) =>
            {
                Some("steps")
            }
            Element::DecisionHead { question, reason }
                if question.is_empty() || long(question) || reason.as_deref().is_some_and(long) =>
            {
                Some("question")
            }
            Element::FactRow {
                label, value, note, ..
            } if long(label) || long(value) || note.as_deref().is_some_and(long) => Some("label"),
            Element::ValueChip { text, .. } if long(text) => Some("text"),
            Element::Details { summary, .. } if long(summary) => Some("text"),
            Element::ChoiceRow {
                title,
                pick,
                run,
                beat,
            } if title.is_empty()
                || long(title)
                || pick.as_deref().is_some_and(long)
                || beat.as_deref().is_some_and(long)
                || (pick.is_some() && run.is_some()) =>
            {
                Some("choice")
            }
            Element::ErrorExcerpt { first, full, .. }
                if long(first) || full.chars().count() > MAX_EXCERPT as usize =>
            {
                Some("excerpt")
            }
            Element::HistoryFold {
                summary,
                outcomes,
                recent,
                ..
            } if long(summary)
                || outcomes.len() > MAX_OUTCOMES as usize
                || recent.len() > MAX_RECENT as usize
                || recent.iter().any(|run| long(run)) =>
            {
                Some("history")
            }
            Element::Path { steps, .. } => path_cause(steps, roots, long),
            _ => None,
        };
        if let Element::Input {
            value: Some(value), ..
        } = element
            && value.chars().count() > MAX_INPUT as usize
        {
            return Some(format!(
                "element `{id}`: its value is too long (at most {MAX_INPUT} characters)"
            ));
        }
        if let Some(what) = cause {
            return Some(format!(
                "element `{id}`: its {what} is empty, too long (at most {MAX_LABEL} characters) or not plain"
            ));
        }
        for child in children(element) {
            if !panel.elements.contains_key(child) {
                return Some(format!(
                    "element `{id}` names `{child}`, which is no element"
                ));
            }
        }
        if let Element::ActionBar { default, children } = element
            && ((!default.is_empty() && !children.contains(default))
                || children
                    .iter()
                    .any(|id| !matches!(panel.elements.get(id), Some(Element::Button { .. }))))
        {
            return Some(format!(
                "element `{id}`: its children are not all buttons, or `{default}` is not one of them"
            ));
        }
        if let Element::Sentence { parts } = element {
            for link in parts.iter().filter_map(|part| part.link.as_ref()) {
                if !matches!(panel.elements.get(link), Some(Element::WaitRow { .. })) {
                    return Some(format!("element `{id}`: its link `{link}` is no wait-row"));
                }
            }
        }
        if let Element::Statechart {
            states,
            arrows,
            current,
            ..
        } = element
            && let Some(cause) = chart_cause(states, arrows, current.as_deref())
        {
            return Some(format!("element `{id}`: {cause}"));
        }
        if let Some(cause) = columns_cause(panel, element).or_else(|| parts::cause(panel, element))
        {
            return Some(format!("element `{id}`: {cause}"));
        }
        if let Element::WaitRow {
            chip: Some(chip), ..
        } = element
            && !matches!(panel.elements.get(chip), Some(Element::Chip { .. }))
        {
            return Some(format!("element `{id}`: `{chip}` is no chip"));
        }
        if let Element::WaitRow {
            track: Some(track), ..
        } = element
            && !matches!(panel.elements.get(track), Some(Element::StepTrack { .. }))
        {
            return Some(format!("element `{id}`: `{track}` is no step-track"));
        }
        if let Element::Row {
            chip: Some(chip), ..
        } = element
            && !matches!(panel.elements.get(chip), Some(Element::Chip { .. }))
        {
            return Some(format!("element `{id}`: `{chip}` is no chip"));
        }
    }
    parts::keys_cause(panel).or_else(|| cycle(panel))
}

pub(super) fn plain(action: &PanelAction) -> bool {
    action.name.chars().count() <= MAX_LABEL as usize
        && !action.name.is_empty()
        && (action.args.is_null() || action.args.is_object())
        && action.ask.is_none()
        && action.answer.is_none()
        && action.open.is_none()
}

pub(super) fn menu_cause(
    panel: &Panel,
    items: &[MenuItem],
    depth: u32,
    seen: &mut BTreeSet<String>,
) -> Option<String> {
    let long = |text: &str| text.chars().count() > MAX_LABEL as usize;
    if depth > MAX_MENU_DEPTH {
        return Some(format!("a submenu is nested deeper than {MAX_MENU_DEPTH}"));
    }
    if items.len() > MAX_MENU_ITEMS as usize {
        return Some(format!("a menu holds more than {MAX_MENU_ITEMS} items"));
    }
    for item in items {
        match item {
            MenuItem::Action {
                id,
                label,
                action,
                note,
                key,
                ..
            } => {
                if note.as_deref().is_some_and(long)
                    || key
                        .as_deref()
                        .is_some_and(|key| key != "Enter" && !parts::letter(key))
                {
                    return Some(format!(
                        "the menu item `{id}` has a note too long or a key it may not take"
                    ));
                }
                if label.is_empty() || long(label) || id.is_empty() || long(id) {
                    return Some(
                        "a menu item has an empty label or id, or one too long".to_owned(),
                    );
                }
                if panel.elements.contains_key(id) || !seen.insert(id.clone()) {
                    return Some(format!("the menu item id `{id}` is not unique"));
                }
                if !plain(action) {
                    return Some(format!("the menu item `{id}` has no plain action"));
                }
                if let Some(sheet) = &action.sheet
                    && !matches!(panel.elements.get(sheet), Some(Element::Sheet { .. }))
                {
                    return Some(format!(
                        "the menu item `{id}` names `{sheet}`, which is no sheet"
                    ));
                }
            }
            MenuItem::Separator => {}
            MenuItem::Submenu { label, items, .. } => {
                if label.is_empty() || long(label) {
                    return Some("a submenu has an empty label, or one too long".to_owned());
                }
                if let Some(cause) = menu_cause(panel, items, depth + 1, seen) {
                    return Some(cause);
                }
            }
        }
    }
    None
}

fn columns_cause(panel: &Panel, element: &Element) -> Option<String> {
    let long = |text: &str| text.chars().count() > MAX_LABEL as usize;
    match element {
        Element::Columns {
            columns,
            drop,
            aside,
        } => {
            if aside.len() > MAX_TALLIES as usize
                || aside
                    .iter()
                    .any(|tally| tally.label.is_empty() || long(&tally.label))
            {
                return Some(format!(
                    "it counts more than {MAX_TALLIES} things beside it, or one with no plain name"
                ));
            }
            if drop.as_ref().is_some_and(|drop| !plain(drop)) {
                return Some("its drop action is empty, too long or not plain".to_owned());
            }
            if columns.len() > MAX_COLUMNS as usize {
                return Some(format!("it holds more than {MAX_COLUMNS} columns"));
            }
            let mut ids = BTreeSet::new();
            let mut placed = BTreeSet::new();
            for column in columns {
                if column.id.is_empty()
                    || column.title.is_empty()
                    || long(&column.id)
                    || long(&column.title)
                {
                    return Some("a column has no id or title, or one too long".to_owned());
                }
                if !ids.insert(column.id.as_str()) {
                    return Some(format!("the column `{}` is listed twice", column.id));
                }
                if column.cards.len() > MAX_COLUMN_CARDS as usize {
                    return Some(format!(
                        "the column `{}` holds more than {MAX_COLUMN_CARDS} cards",
                        column.id
                    ));
                }
                for card in &column.cards {
                    if !matches!(panel.elements.get(card), Some(Element::Card { .. })) {
                        return Some(format!("`{card}` is no card"));
                    }
                    if !placed.insert(card.as_str()) {
                        return Some(format!("the card `{card}` is in two columns"));
                    }
                }
            }
            None
        }
        Element::Card {
            title,
            slots,
            menu,
            peek,
        } => parts::item_cause(panel, title, slots, menu.as_deref(), peek.as_ref()),
        Element::WaitRow {
            menu: Some(items), ..
        } => menu_cause(panel, items, 1, &mut BTreeSet::new()),
        Element::Button { action, .. } => action.sheet.as_ref().and_then(|sheet| {
            (!matches!(panel.elements.get(sheet), Some(Element::Sheet { .. })))
                .then(|| format!("`{sheet}` is no sheet"))
        }),
        Element::Sheet {
            title,
            fields,
            send,
        } => {
            if title.is_empty() || long(title) || send.label.is_empty() || long(&send.label) {
                return Some("its title or send label is empty or too long".to_owned());
            }
            if fields.len() > MAX_SHEET_FIELDS as usize {
                return Some(format!("it holds more than {MAX_SHEET_FIELDS} fields"));
            }
            if !plain(&send.action) || send.action.sheet.is_some() {
                return Some("its send has no plain action".to_owned());
            }
            let mut names = BTreeSet::new();
            for field in fields {
                let Some(Element::Input { name, .. }) = panel.elements.get(field) else {
                    return Some(format!("`{field}` is no input"));
                };
                if !names.insert(name.as_str()) {
                    return Some(format!("the field name `{name}` is listed twice"));
                }
            }
            None
        }
        _ => None,
    }
}

fn chart_cause(
    states: &[ChartState],
    arrows: &[ChartArrow],
    current: Option<&str>,
) -> Option<String> {
    if states.len() > MAX_CHART_STATES as usize || arrows.len() > MAX_CHART_ARROWS as usize {
        return Some(format!(
            "it holds more than {MAX_CHART_STATES} states or {MAX_CHART_ARROWS} arrows"
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    for state in states {
        let long = |text: &str| text.chars().count() > MAX_LABEL as usize;
        if state.id.is_empty() || state.label.is_empty() || long(&state.id) || long(&state.label) {
            return Some("a state has no id or label, or one too long".to_owned());
        }
        if !seen.insert(state.id.as_str()) {
            return Some(format!("the state `{}` is listed twice", state.id));
        }
        if state
            .open
            .as_ref()
            .is_some_and(|open| open.agent.is_empty())
        {
            return Some(format!("the state `{}` opens an empty agent", state.id));
        }
    }
    if let Some(arrow) = arrows
        .iter()
        .find(|arrow| !seen.contains(arrow.from.as_str()) || !seen.contains(arrow.to.as_str()))
    {
        return Some(format!(
            "the arrow `{}` to `{}` names a state that is not listed",
            arrow.from, arrow.to
        ));
    }
    current
        .filter(|state| !seen.contains(state))
        .map(|state| format!("its current state `{state}` is not listed"))
}

fn path_cause(
    steps: &[PathStep],
    roots: &[&Path],
    long: impl Fn(&str) -> bool,
) -> Option<&'static str> {
    let mut ids = BTreeSet::new();
    steps
        .iter()
        .any(|step| {
            let bad_id = match &step.id {
                Some(id) => id.is_empty() || long(id) || !ids.insert(id.as_str()),
                None => !step.children.is_empty(),
            };
            bad_id
                || step.button.as_ref().is_some_and(|button| {
                    button.label.is_empty()
                        || long(&button.label)
                        || button.action.name.is_empty()
                        || long(&button.action.name)
                        || step.action.is_some()
                })
                || step.file.as_ref().is_some_and(|file| {
                    file.text.is_empty() || long(&file.text) || !inside(&file.path, roots)
                })
        })
        .then_some("step")
}

pub(super) fn todo_roots(tops: impl Iterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for top in tops {
        let dot = top.join(".git");
        if let Ok(text) = std::fs::read_to_string(&dot)
            && let Some(git) = text.strip_prefix("gitdir:")
        {
            roots.push(top.join(git.trim()));
        }
        roots.push(top);
    }
    roots
}

fn inside(file: &str, roots: &[&Path]) -> bool {
    let file = Path::new(file);
    file.is_absolute()
        && !file.components().any(|part| {
            matches!(
                part,
                std::path::Component::ParentDir | std::path::Component::CurDir
            )
        })
        && {
            let file = resolved(file);
            roots
                .iter()
                .any(|root| file.starts_with(root) || file.starts_with(resolved(root)))
        }
}

fn resolved(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut head = path.to_path_buf();
    let mut hops = 0;
    loop {
        if let Ok(real) = head.canonicalize() {
            return rest.iter().rev().fold(real, |real, part| real.join(part));
        }
        if hops < 40
            && let Ok(target) = std::fs::read_link(&head)
        {
            hops += 1;
            head = match head.parent() {
                Some(parent) => parent.join(target),
                None => target,
            };
            continue;
        }
        if head.components().next_back() == Some(std::path::Component::ParentDir) {
            let mut up = 0;
            let mut base = head.clone();
            while base.components().next_back() == Some(std::path::Component::ParentDir) {
                up += 1;
                base.pop();
            }
            for _ in 0..up {
                if base.file_name().is_none() {
                    return path.to_path_buf();
                }
                base.pop();
            }
            head = base;
            continue;
        }
        let parent = head.parent().map(Path::to_path_buf);
        let name = head.file_name().map(|name| name.to_owned());
        match (parent, name) {
            (Some(parent), Some(name)) => {
                rest.push(name);
                head = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

fn children(element: &Element) -> Vec<&String> {
    match element {
        Element::Split { left, right } => left.iter().chain(right).collect(),
        Element::Path { steps, .. } => steps.iter().flat_map(|step| &step.children).collect(),
        Element::Stack { children }
        | Element::Row { children, .. }
        | Element::WaitRow { children, .. }
        | Element::List { children, .. }
        | Element::Fold { children, .. }
        | Element::Details { children, .. }
        | Element::ActionBar { children, .. } => children.iter().collect(),
        Element::Header { start, end, .. } => start.iter().chain(end).collect(),
        _ => Vec::new(),
    }
}

fn cycle(panel: &Panel) -> Option<String> {
    fn walk<'a>(
        elements: &'a BTreeMap<String, Element>,
        id: &'a str,
        path: &mut Vec<&'a str>,
        done: &mut Vec<&'a str>,
    ) -> bool {
        if path.contains(&id) {
            return true;
        }
        if done.contains(&id) {
            return false;
        }
        path.push(id);
        let found = elements
            .get(id)
            .is_some_and(|el| children(el).iter().any(|c| walk(elements, c, path, done)));
        path.pop();
        done.push(id);
        found
    }
    walk(
        &panel.elements,
        &panel.root,
        &mut Vec::new(),
        &mut Vec::new(),
    )
    .then(|| "the elements contain themselves".to_owned())
}
