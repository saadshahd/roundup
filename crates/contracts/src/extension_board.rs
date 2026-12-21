use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::extension::{PanelAction, Shade};

pub const MAX_COLUMNS: u32 = 12;
pub const MAX_COLUMN_CARDS: u32 = 200;
pub const MAX_SLOTS: u32 = 6;
pub const MAX_MENU_ITEMS: u32 = 30;
pub const MAX_MENU_DEPTH: u32 = 3;
pub const MAX_SHEET_FIELDS: u32 = 12;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
#[schemars(
    description = "EP31: one item of a context menu: an action, a separator or a submenu of items."
)]
pub enum MenuItem {
    #[schemars(
        description = "A press of `action`; `id` is the element a click names and is unique in the panel."
    )]
    Action {
        #[schemars(length(max = 200))]
        id: String,
        #[schemars(length(max = 200))]
        label: String,
        action: PanelAction,
    },
    Separator,
    Submenu {
        #[schemars(length(max = 200))]
        label: String,
        #[schemars(length(max = 30))]
        items: Vec<MenuItem>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "EP30: one titled column of a `columns` element: an optional status glyph and the ids of its `card` elements."
)]
pub struct Column {
    #[schemars(length(max = 200))]
    pub id: String,
    #[schemars(length(max = 200))]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub glyph: Option<Shade>,
    #[schemars(length(max = 200))]
    pub cards: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "EP30: one slot of a card's fixed row: plain `text`, or the id of a `chip` element."
)]
pub struct Slot {
    #[schemars(length(max = 200))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub chip: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "EP32: what a sheet's send does: its `label` and the action a click on the sheet runs."
)]
pub struct SheetSend {
    #[schemars(length(max = 200))]
    pub label: String,
    pub action: PanelAction,
}
