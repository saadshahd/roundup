use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::agent::{Digest, NodeKind, RailNode};
use crate::deliverable::{Deliverable, Resolution};
use crate::pad::Pad;
use crate::terminal::Screen;
use crate::todo::Todo;
use crate::workstream::ClearKind;

#[must_use]
pub fn object_link(kind: &str, id: &str, key: &str) -> String {
    use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
    const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'~');
    format!(
        "roundup://{kind}/{}?project={}",
        utf8_percent_encode(id, UNRESERVED),
        utf8_percent_encode(key, UNRESERVED)
    )
}

#[must_use]
pub fn node_link(key: &str, node: &RailNode) -> Option<String> {
    let kind = match node.kind() {
        NodeKind::Agent => "agent",
        NodeKind::Workstream => "workstream",
        NodeKind::Group | NodeKind::Extension => return None,
    };
    Some(object_link(kind, &node.id, key))
}

#[derive(Clone, Debug, Serialize, Type, JsonSchema)]
#[schemars(
    description = "`roundup://<kind>/<id>?project=<key>`, `<kind>` one of `pad`, `walk` (a Pad's name, read as the Pad), `todo`, `agent`, `workstream`, `terminal`, `deliverable`, `restore` (a clear's operation key)."
)]
pub struct LinkUrl {
    pub url: String,
}

impl<'de> Deserialize<'de> for LinkUrl {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            url: Option<String>,
            link: Option<String>,
        }
        let Raw { url, link } = Raw::deserialize(deserializer)?;
        match (url, link) {
            (Some(url), None) | (None, Some(url)) => Ok(Self { url }),
            (Some(url), Some(link)) if url == link => Ok(Self { url }),
            (Some(_), Some(_)) => Err(serde::de::Error::custom(
                "`url` and `link` differ; pass only `url`",
            )),
            (None, None) => Err(serde::de::Error::missing_field("url")),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "LK4: a Pad heading as the Pad writes it and the text under it.")]
pub struct Section {
    pub heading: String,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase")]
#[schemars(
    description = "LK2: the object's content now, composed from the method that reads that kind. A Door's\n`digest` is `null` for an Agent that is no Door. DV6 publication links resolve the recorded\nrevision or explicit current external target, rather than the mutable authoring source."
)]
pub enum LinkContent {
    Deliverable {
        record: Deliverable,
        resolution: Resolution,
    },
    Pad {
        id: String,
        pad: Pad,
        #[schemars(
            description = "LK4: the section a `#<heading>` link names; absent for a link to the whole Pad."
        )]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional, type = Section)]
        section: Option<Section>,
    },
    Todo {
        id: String,
        todo: Todo,
    },
    Agent {
        id: String,
        node: RailNode,
        digest: Option<Digest>,
    },
    Workstream {
        id: String,
        node: RailNode,
        children: Vec<String>,
    },
    Terminal {
        id: String,
        screen: Screen,
    },
    #[schemars(
        description = "SCL8683: a clear's items, `id` the clear's operation key, `project` the key its removals are restored under."
    )]
    Restore {
        id: String,
        project: String,
        items: Vec<RestoreItem>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "SCL8683: one item a clear removed, `operation` the key that restores it and `restorable` false once it is restored or gone."
)]
pub struct RestoreItem {
    pub kind: ClearKind,
    pub id: String,
    pub name: String,
    pub operation: String,
    pub restorable: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "U5239e: the user's shortcut overrides, one press per action name, written to the file at an absolute `path`."
)]
pub struct ShortcutFileExport {
    pub path: String,
    pub keys: std::collections::BTreeMap<String, String>,
}
