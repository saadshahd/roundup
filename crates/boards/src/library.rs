use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use contracts::board::{BoardItem, LibraryEntry};
use rpc::RpcError;
use serde_json::{Value, json};

use crate::store::Store;

const BUNDLE: [(&str, &str); 7] = [
    (
        "awesome-icons",
        include_str!("../../../apps/desktop/src/boards/library/awesome-icons.excalidrawlib"),
    ),
    (
        "decision-flow-control",
        include_str!(
            "../../../apps/desktop/src/boards/library/decision-flow-control.excalidrawlib"
        ),
    ),
    (
        "drwnio",
        include_str!("../../../apps/desktop/src/boards/library/drwnio.excalidrawlib"),
    ),
    (
        "forms",
        include_str!("../../../apps/desktop/src/boards/library/forms.excalidrawlib"),
    ),
    (
        "software-architecture",
        include_str!(
            "../../../apps/desktop/src/boards/library/software-architecture.excalidrawlib"
        ),
    ),
    (
        "stick-figures",
        include_str!("../../../apps/desktop/src/boards/library/stick-figures.excalidrawlib"),
    ),
    (
        "system-design",
        include_str!("../../../apps/desktop/src/boards/library/system-design.excalidrawlib"),
    ),
];

pub fn path(dir: &Path) -> PathBuf {
    dir.join("board-library.excalidrawlib")
}

pub fn load(dir: &Path) -> Result<Vec<Value>, RpcError> {
    match std::fs::read_to_string(path(dir)) {
        Ok(text) => items_of(&text),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(bundled()),
        Err(err) => Err(RpcError::internal(err)),
    }
}

pub fn save(dir: &Path, items: &[Value]) -> Result<(), RpcError> {
    let file = json!({
        "type": "excalidrawlib",
        "version": 2,
        "source": "roundup",
        "libraryItems": items,
    });
    let target = path(dir);
    let staged = target.with_extension("excalidrawlib.tmp");
    std::fs::write(&staged, file.to_string()).map_err(RpcError::internal)?;
    std::fs::rename(&staged, &target).map_err(RpcError::internal)
}

fn items_of(text: &str) -> Result<Vec<Value>, RpcError> {
    let file: Value = serde_json::from_str(text).map_err(RpcError::internal)?;
    Ok(file
        .get("libraryItems")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default())
}

fn set_items(set: &str, text: &str) -> Vec<Value> {
    let Ok(file) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    if let Some(items) = file.get("libraryItems").and_then(Value::as_array) {
        return items.clone();
    }
    file.get("library")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(n, elements)| json!({"id": format!("{set}-{}", n + 1), "status": "published", "created": 0, "elements": elements}))
        .collect()
}

fn bundled() -> Vec<Value> {
    BUNDLE
        .iter()
        .flat_map(|(set, text)| set_items(set, text))
        .collect()
}

fn elements(item: &Value) -> &[Value] {
    item.get("elements")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn id_of(item: &Value) -> &str {
    item.get("id").and_then(Value::as_str).unwrap_or_default()
}

fn name_of(item: &Value) -> &str {
    item.get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| id_of(item))
}

fn set(value: &mut Value, key: &str, to: Value) {
    if let Some(object) = value.as_object_mut() {
        object.insert(key.to_owned(), to);
    }
}

fn num(element: &Value, key: &str) -> f64 {
    element.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

fn bounds(item: &Value) -> (f64, f64, f64, f64) {
    let mut found = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for element in elements(item) {
        let (x, y) = (num(element, "x"), num(element, "y"));
        found.0 = found.0.min(x);
        found.1 = found.1.min(y);
        found.2 = found.2.max(x + num(element, "width"));
        found.3 = found.3.max(y + num(element, "height"));
    }
    if elements(item).is_empty() {
        return (0.0, 0.0, 0.0, 0.0);
    }
    found
}

pub fn entries(items: &[Value]) -> Vec<LibraryEntry> {
    items
        .iter()
        .map(|item| {
            let (left, top, right, bottom) = bounds(item);
            LibraryEntry {
                id: id_of(item).to_owned(),
                name: name_of(item).to_owned(),
                width: right - left,
                height: bottom - top,
            }
        })
        .collect()
}

pub fn find<'a>(items: &'a [Value], key: &str) -> Result<&'a Value, RpcError> {
    let mut by_id = items.iter().filter(|item| id_of(item) == key);
    if let Some(found) = by_id.next() {
        return match by_id.next() {
            None => Ok(found),
            Some(_) => Err(ambiguous(key)),
        };
    }
    let mut by_name = items.iter().filter(|item| name_of(item) == key);
    match (by_name.next(), by_name.next()) {
        (Some(found), None) => Ok(found),
        (Some(_), Some(_)) => Err(ambiguous(key)),
        _ => Err(RpcError::not_found(format!("Library item {key}"))),
    }
}

fn ambiguous(key: &str) -> RpcError {
    RpcError::new(
        rpc::code::INVALID_PARAMS,
        format!("{key} names more than one Library item; use its id"),
    )
}

pub fn placed(
    store: &Store,
    home: &str,
    item: &Value,
    at: (f64, f64),
    stamp: i64,
) -> Result<Vec<BoardItem>, RpcError> {
    let (left, top, _, _) = bounds(item);
    let mut taken: HashSet<String> = HashSet::new();
    let mut ids: HashMap<String, String> = HashMap::new();
    let mut serial = 0u64;
    let mut fresh = |taken: &mut HashSet<String>| -> Result<String, RpcError> {
        loop {
            let id = format!("{stamp:x}-{serial}");
            serial += 1;
            if !taken.contains(&id) && store.item(home, &id).map_err(RpcError::internal)?.is_none()
            {
                taken.insert(id.clone());
                return Ok(id);
            }
        }
    };
    for element in elements(item) {
        if let Some(old) = element.get("id").and_then(Value::as_str) {
            let id = fresh(&mut taken)?;
            ids.insert(old.to_owned(), id);
        }
    }
    let mut groups: HashMap<String, String> = HashMap::new();
    for element in elements(item) {
        for group in element
            .get("groupIds")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if !groups.contains_key(group) {
                let id = fresh(&mut taken)?;
                groups.insert(group.to_owned(), id);
            }
        }
    }
    let swap = |value: &mut Value, key: &str| {
        if let Some(new) = value
            .get(key)
            .and_then(Value::as_str)
            .and_then(|old| ids.get(old))
        {
            set(value, key, json!(new));
        }
    };
    let mut out = Vec::new();
    for element in elements(item) {
        let mut element = element.clone();
        let Some(id) = element
            .get("id")
            .and_then(Value::as_str)
            .and_then(|old| ids.get(old))
            .cloned()
        else {
            continue;
        };
        let (x, y) = (
            num(&element, "x") - left + at.0,
            num(&element, "y") - top + at.1,
        );
        set(&mut element, "id", json!(id));
        set(&mut element, "x", json!(x));
        set(&mut element, "y", json!(y));
        swap(&mut element, "containerId");
        swap(&mut element, "frameId");
        if let Some(list) = element.get_mut("groupIds").and_then(Value::as_array_mut) {
            for group in list {
                if let Some(new) = group.as_str().and_then(|old| groups.get(old)) {
                    *group = json!(new);
                }
            }
        }
        if let Some(list) = element
            .get_mut("boundElements")
            .and_then(Value::as_array_mut)
        {
            for bound in list {
                swap(bound, "id");
            }
        }
        for end in ["startBinding", "endBinding"] {
            if let Some(binding) = element.get_mut(end).filter(|b| b.is_object()) {
                swap(binding, "elementId");
            }
        }
        out.push(BoardItem {
            id: id.try_into().map_err(RpcError::internal)?,
            owner: contracts::Actor::user(),
            element,
            created_at: stamp,
            locked_by: None,
            locked_at: None,
        });
    }
    Ok(out)
}
