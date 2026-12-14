use std::collections::HashMap;
use std::path::{Path, PathBuf};

use contracts::board::LibraryItem;
use rpc::RpcError;
use serde_json::{Value, json};

const BUNDLED: [(&str, &str); 7] = [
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

/// The user's Board library, saved as one `.excalidrawlib` file; until the first save it is the
/// bundled sets.
pub struct Library {
    path: PathBuf,
}

impl Library {
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn items(&self) -> Result<Vec<Value>, RpcError> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => {
                let file: Value = serde_json::from_str(&text).map_err(RpcError::internal)?;
                Ok(items_of("", &file))
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(bundled()),
            Err(err) => Err(RpcError::internal(err)),
        }
    }

    pub fn save(&self, items: Vec<Value>) -> Result<(), RpcError> {
        let file = json!({
            "type": "excalidrawlib",
            "version": 2,
            "source": "roundup",
            "libraryItems": items,
        });
        let text = serde_json::to_string(&file).map_err(RpcError::internal)?;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(RpcError::internal)?;
        }
        let staged = self.path.with_extension("excalidrawlib.saving");
        std::fs::write(&staged, text).map_err(RpcError::internal)?;
        std::fs::rename(&staged, &self.path).map_err(RpcError::internal)
    }
}

/// The library file beside the Projects in the user's data folder, or in `project_data` when it
/// sits outside that layout.
pub fn library_path(project_data: &Path) -> PathBuf {
    let user = project_data
        .parent()
        .filter(|parent| parent.file_name().is_some_and(|name| name == "projects"))
        .and_then(Path::parent)
        .unwrap_or(project_data);
    user.join("board-library.excalidrawlib")
}

fn bundled() -> Vec<Value> {
    BUNDLED
        .iter()
        .flat_map(|(set, text)| {
            serde_json::from_str::<Value>(text)
                .map_or_else(|_| Vec::new(), |file| items_of(set, &file))
        })
        .collect()
}

/// A version 2 file's items as they are; a version 1 file's element lists as items named
/// `<set>-<n>`, so their ids stay the same on every read.
fn items_of(set: &str, file: &Value) -> Vec<Value> {
    if let Some(items) = file.get("libraryItems").and_then(Value::as_array) {
        return items.clone();
    }
    file.get("library")
        .and_then(Value::as_array)
        .map(|lists| {
            lists
                .iter()
                .enumerate()
                .map(|(at, elements)| {
                    json!({
                        "id": format!("{set}-{}", at + 1),
                        "status": "unpublished",
                        "created": 0,
                        "elements": elements,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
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

fn live_elements(item: &Value) -> impl Iterator<Item = &Value> {
    item.get("elements")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|element| element.get("isDeleted") != Some(&Value::Bool(true)))
}

fn number(element: &Value, field: &str) -> f64 {
    element.get(field).and_then(Value::as_f64).unwrap_or(0.0)
}

/// An element's left, top, right and bottom; a drawn line's points are offsets from its `x`, `y`.
fn extent(element: &Value) -> [f64; 4] {
    let (x, y) = (number(element, "x"), number(element, "y"));
    let points: Vec<(f64, f64)> = element
        .get("points")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|point| Some((point.get(0)?.as_f64()?, point.get(1)?.as_f64()?)))
        .collect();
    if points.is_empty() {
        let (w, h) = (number(element, "width"), number(element, "height"));
        return [x, y, x + w, y + h];
    }
    points.iter().fold(
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        |[l, t, r, b], (px, py)| [l.min(x + px), t.min(y + py), r.max(x + px), b.max(y + py)],
    )
}

fn bounds(item: &Value) -> Option<[f64; 4]> {
    live_elements(item)
        .map(extent)
        .reduce(|[l, t, r, b], [l2, t2, r2, b2]| [l.min(l2), t.min(t2), r.max(r2), b.max(b2)])
}

pub fn summary(item: &Value) -> LibraryItem {
    let [left, top, right, bottom] = bounds(item).unwrap_or_default();
    LibraryItem {
        id: id_of(item).to_owned(),
        name: name_of(item).to_owned(),
        width: right - left,
        height: bottom - top,
    }
}

/// The one item whose id or name is `key`.
pub fn find<'a>(items: &'a [Value], key: &str) -> Result<&'a Value, RpcError> {
    let mut named = items
        .iter()
        .filter(|item| id_of(item) == key || name_of(item) == key);
    match (named.next(), named.next()) {
        (Some(item), None) => Ok(item),
        (None, _) => Err(RpcError::not_found(format!("library item {key}"))),
        (Some(_), Some(_)) => Err(RpcError::conflict(format!(
            "two library items are named {key}; place one by its id"
        ))),
    }
}

/// `item`'s elements moved so its top-left corner is at `x`, `y`, each with a fresh id and its
/// groups, container, bound elements, bindings and frame re-pointed at the fresh ids.
pub fn placed(item: &Value, x: f64, y: f64) -> Result<Vec<Value>, RpcError> {
    let [left, top, ..] = bounds(item).unwrap_or_default();
    let mut fresh: HashMap<String, String> = HashMap::new();
    let mut renamed = |old: &str| -> Result<String, RpcError> {
        if let Some(id) = fresh.get(old) {
            return Ok(id.clone());
        }
        let id = fresh_id()?;
        fresh.insert(old.to_owned(), id.clone());
        Ok(id)
    };
    live_elements(item)
        .map(|element| {
            let (at_x, at_y) = (number(element, "x"), number(element, "y"));
            let mut element = element.clone();
            let Some(fields) = element.as_object_mut() else {
                return Ok(element);
            };
            let id = renamed(fields.get("id").and_then(Value::as_str).unwrap_or_default())?;
            fields.insert("id".into(), json!(id));
            fields.insert("x".into(), json!(at_x - left + x));
            fields.insert("y".into(), json!(at_y - top + y));
            if let Some(groups) = fields.get_mut("groupIds").and_then(Value::as_array_mut) {
                for group in groups.iter_mut() {
                    if let Some(old) = group.as_str() {
                        *group = json!(renamed(&format!("group:{old}"))?);
                    }
                }
            }
            for field in ["containerId", "frameId"] {
                if let Some(old) = fields.get(field).and_then(Value::as_str).map(str::to_owned) {
                    fields.insert(field.into(), json!(renamed(&old)?));
                }
            }
            for field in ["startBinding", "endBinding"] {
                if let Some(binding) = fields.get_mut(field).and_then(Value::as_object_mut)
                    && let Some(old) = binding
                        .get("elementId")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                {
                    binding.insert("elementId".into(), json!(renamed(&old)?));
                }
            }
            if let Some(bound) = fields
                .get_mut("boundElements")
                .and_then(Value::as_array_mut)
            {
                for each in bound.iter_mut().filter_map(Value::as_object_mut) {
                    if let Some(old) = each.get("id").and_then(Value::as_str).map(str::to_owned) {
                        each.insert("id".into(), json!(renamed(&old)?));
                    }
                }
            }
            Ok(element)
        })
        .collect()
}

fn fresh_id() -> Result<String, RpcError> {
    let mut bytes = [0u8; 10];
    getrandom::fill(&mut bytes).map_err(|err| RpcError::internal(err.to_string()))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
