use std::path::{Path, PathBuf};

use contracts::agent::{Spot, SpotInput, SpotSource};
use rpc::RpcError;

use super::{Git, invalid};

pub const MAX_SPOTS: usize = 200;
const MAX_MESSAGE: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PlacedSpot {
    pub path: PathBuf,
    pub start: u32,
    pub end: u32,
    pub message: String,
    pub blob: String,
}

impl Git {
    pub fn place_spots(
        &self,
        roots: &[PathBuf],
        base: &Path,
        spots: &[SpotInput],
    ) -> Result<Vec<PlacedSpot>, RpcError> {
        if spots.len() > MAX_SPOTS {
            return Err(invalid(
                "too_many",
                format!(
                    "a post holds at most {MAX_SPOTS} spots, not {}",
                    spots.len()
                ),
            ));
        }
        spots
            .iter()
            .map(|spot| {
                if spot.start == 0 || spot.end < spot.start {
                    return Err(invalid(
                        "bad_range",
                        format!("lines {}-{} of {}", spot.start, spot.end, spot.path),
                    ));
                }
                let message = spot.message.trim();
                if message.is_empty() || message.chars().count() > MAX_MESSAGE {
                    return Err(invalid(
                        "bad_message",
                        format!("a message holds 1 to {MAX_MESSAGE} characters"),
                    ));
                }
                let path = std::fs::canonicalize(base.join(&spot.path))
                    .ok()
                    .filter(|path| path.is_file())
                    .ok_or_else(|| invalid("no_file", &spot.path))?;
                let root = roots
                    .iter()
                    .find(|root| path.starts_with(root))
                    .ok_or_else(|| invalid("outside_tree", &spot.path))?;
                let rel = path.strip_prefix(root).ok().and_then(Path::to_str);
                let blob = rel
                    .and_then(|rel| self.hash_path(root, rel))
                    .ok_or_else(|| invalid("no_file", &spot.path))?;
                Ok(PlacedSpot {
                    path,
                    start: spot.start,
                    end: spot.end,
                    message: message.to_owned(),
                    blob,
                })
            })
            .collect()
    }

    pub fn read_spots<'a>(
        &self,
        top: &Path,
        posted: impl IntoIterator<Item = (&'a str, &'a PlacedSpot)>,
    ) -> Vec<Spot> {
        let mut spots: Vec<Spot> = posted
            .into_iter()
            .filter_map(|(source, placed)| {
                let rel = placed.path.strip_prefix(top).ok()?.to_str()?;
                Some(Spot {
                    source: SpotSource::Tool {
                        name: source.to_owned(),
                    },
                    path: rel.to_owned(),
                    start: placed.start,
                    end: placed.end,
                    message: Some(placed.message.clone()),
                    other: None,
                    stale: self.hash_path(top, rel).as_deref() != Some(placed.blob.as_str()),
                })
            })
            .collect();
        spots.sort_by(|a, b| (&a.path, a.start).cmp(&(&b.path, b.start)));
        spots
    }
}
