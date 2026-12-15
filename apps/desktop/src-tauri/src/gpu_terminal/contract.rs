//! Frozen `gpu-terminal` IPC wire types: command arguments and return values shared with
//! `apps/desktop/src/terminal/nativeEmulator.ts`.

use serde::{Deserialize, Serialize};

/// Font configuration forwarded to the native glyph rasterizer (P3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FontSpec {
    pub family: String,
    pub size: f32,
    pub line_height: f32,
}

/// Serialized terminal screen snapshot matching `Emulator.serialize()` (`cols`, `rows`, `data`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SerializedScreen {
    pub cols: u16,
    pub rows: u16,
    pub data: String,
}

/// Shell command turn row range matching `TurnRows` (`U514`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnRow {
    pub first: u32,
    pub last: u32,
    pub exit: Option<i32>,
    pub cwd: Option<String>,
    pub command: Option<String>,
}

/// Printed command match on the active viewport matching `PlayLine` (`U7889a`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayLineMatch {
    pub row: u32,
    pub span: u32,
    pub command: String,
}
