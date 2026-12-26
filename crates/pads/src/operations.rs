use crate::Error;
use provenance::now_ms;
use std::path::Path;
use std::sync::Mutex;

use contracts::agent::RailVisibility;
use contracts::pad::{
    AppendParams, AppendSectionParams, CreateParams, ExportParams, MoveParams, NeedParams, Pad,
    PadName, PadNeed, PadNeedKind, PadPickParams, PadPicked, PadReadParams, ReorderParams,
    SetStorageParams, SetVisibilityParams, WriteParams,
};
use contracts::{ActorKind, EventData, Verb};
use rpc::{Bus, Ctx, OpenError};

use crate::store::Store;

const NEED_WHY_MAX: usize = 80;
use crate::{Pads, files, name, pick, reference, section};

impl Pads {
    pub(crate) fn guard_note(&self, ctx: &Ctx, name: &str) -> Result<(), Error> {
        let key = crate::store::key(name);
        match key.strip_prefix("note-") {
            Some(owner)
                if ctx.actor.kind == ActorKind::Agent
                    && crate::store::key(&ctx.actor.id) != owner
                    && self.on_rail(owner) =>
            {
                Err(Error::forbidden(format!(
                    "{name} is the pickup note of Agent {owner}"
                )))
            }
            _ => Ok(()),
        }
    }

    pub fn set_roster(&self, agent_ids: impl Fn() -> Vec<String> + Send + Sync + 'static) {
        let _ = self.roster.set(Box::new(agent_ids));
    }

    fn on_rail(&self, key: &str) -> bool {
        self.roster
            .get()
            .is_none_or(|agent_ids| agent_ids().iter().any(|id| crate::store::key(id) == key))
    }

    pub fn open(dir: &Path, _bus: Bus) -> Result<Self, OpenError> {
        Ok(Self {
            store: Mutex::new(Store::open(dir)?),
            files_dir: dir.join("pads"),
            roster: Default::default(),
            clock: Box::new(now_ms),
        })
    }

    pub fn with_clock(mut self, clock: impl Fn() -> i64 + Send + Sync + 'static) -> Self {
        self.clock = Box::new(clock);
        self
    }

    pub(crate) fn now(&self) -> i64 {
        (self.clock)().max(0)
    }

    pub(super) async fn create(&self, ctx: &Ctx, p: CreateParams) -> Result<Pad, Error> {
        name::validate(&p.name)?;
        self.guard_note(ctx, &p.name)?;
        let pad = Pad {
            incarnation: String::new(),
            name: p.name,
            text: p.text.unwrap_or_default(),
            updated_at: now_ms().max(0),
            revision: 1,
            home: None,
            creator: ctx.actor.clone(),
            visibility: p.visibility.unwrap_or(match ctx.actor.kind {
                ActorKind::Agent => RailVisibility::Internal,
                _ => RailVisibility::Shown,
            }),
            written_by: None,
            current: None,
            need: None,
            kept: false,
            picks: Vec::new(),
        };
        let store = self.store()?;
        let pad = store.atomically(|_tx| {
            if !store.insert(&pad).map_err(Error::internal)? {
                return Err(Error::conflict(format!("pad exists: {}", pad.name)));
            }
            store
                .set_used(&pad.name, self.now())
                .map_err(Error::internal)?;
            self.mirror(&store, &pad.name, &pad.text)?;
            get(&store, &pad.name)
        })?;
        wrote(ctx, &pad.name)?;
        Ok(pad)
    }

    pub fn holds(&self, link: &reference::PadRef) -> Result<bool, Error> {
        let store = self.store()?;
        let pad = match get(&store, &link.name) {
            Ok(pad) => pad,
            Err(Error::NotFound(_)) => return Ok(false),
            Err(err) => return Err(err),
        };
        Ok(link
            .heading
            .as_deref()
            .is_none_or(|heading| section::find(&pad.text, &section::wanted(heading)).is_some()))
    }

    pub(super) async fn read(&self, ctx: &Ctx, p: PadReadParams) -> Result<Pad, Error> {
        let store = self.store()?;
        let pad = get(&store, &p.name)?;
        let pad = match p.revision {
            None => pad,
            Some(revision) => store
                .at_revision(&pad, revision)
                .map_err(Error::internal)?
                .ok_or_else(|| {
                    Error::not_found(format!(
                        "pad {} has no revision {revision}; it is at revision {}",
                        pad.name, pad.revision
                    ))
                })?,
        };
        if p.touch != Some(false) {
            ctx.touch(Verb::Read, &item(&pad.name))?;
            if ctx.actor.kind == ActorKind::User && p.revision.is_none() {
                store
                    .set_used(&pad.name, self.now())
                    .map_err(Error::internal)?;
            }
            let answered = ctx.actor.kind == ActorKind::User
                && p.revision.is_none()
                && pad
                    .need
                    .as_ref()
                    .is_some_and(|need| need.kind == PadNeedKind::Read);
            if answered {
                found(store.set_need(&pad.name, None), &pad.name)?;
                ctx.emit(EventData::PadChanged(PadName {
                    name: pad.name.clone(),
                }));
                return Ok(Pad { need: None, ..pad });
            }
        }
        Ok(pad)
    }

    pub(super) async fn row(
        &self,
        _ctx: &Ctx,
        p: contracts::pad::PadName,
    ) -> Result<contracts::pad::PadRow, Error> {
        let store = self.store()?;
        Ok(get(&store, &p.name)?.into())
    }

    pub(super) async fn list(&self, _ctx: &Ctx) -> Result<Vec<contracts::pad::PadRow>, Error> {
        let pads = self.store()?.list().map_err(Error::internal)?;
        Ok(pads.into_iter().map(Into::into).collect())
    }

    pub(super) async fn write(&self, ctx: &Ctx, p: WriteParams) -> Result<Pad, Error> {
        self.guard_note(ctx, &p.name)?;
        let store = self.store()?;
        let pad = store.atomically(|_tx| {
            let pad = get(&store, &p.name)?;
            if let Some(expected) = &p.expected_incarnation
                && expected != &pad.incarnation
            {
                return Err(Error::conflict(format!(
                    "pad {} is a different creation",
                    pad.name
                )));
            }
            if let Some(expected) = p.expected_revision
                && expected != pad.revision
            {
                return Err(Error::conflict(format!(
                    "pad {} is at revision {}, not {expected}",
                    pad.name, pad.revision
                )));
            }
            found(
                store.set_text(&pad.name, &p.text, now_ms().max(0), &ctx.actor),
                &pad.name,
            )?;
            self.mirror(&store, &pad.name, &p.text)?;
            get(&store, &pad.name)
        })?;
        wrote(ctx, &pad.name)?;
        Ok(pad)
    }

    pub(super) async fn append(&self, ctx: &Ctx, p: AppendParams) -> Result<Pad, Error> {
        self.guard_note(ctx, &p.name)?;
        let store = self.store()?;
        let pad = get(&store, &p.name)?;
        let text = pad.text + &p.text;
        store.atomically(|_tx| {
            found(
                store.set_text(&pad.name, &text, now_ms().max(0), &ctx.actor),
                &pad.name,
            )?;
            self.mirror(&store, &pad.name, &text)
        })?;
        wrote(ctx, &pad.name)?;
        get(&store, &pad.name)
    }

    pub(super) async fn append_section(
        &self,
        ctx: &Ctx,
        p: AppendSectionParams,
    ) -> Result<Pad, Error> {
        self.guard_note(ctx, &p.name)?;
        let store = self.store()?;
        get(&store, &p.name)?;
        let wanted = section::wanted(&p.heading);
        if wanted.is_empty() || p.text.is_empty() {
            return Err(Error::new(
                rpc::code::INVALID_PARAMS,
                "heading and text must not be empty",
            ));
        }
        let pad = store.atomically(|_tx| {
            let pad = get(&store, &p.name)?;
            if let Some(expected) = p.expected_revision
                && expected != pad.revision
            {
                return Err(Error::conflict(format!(
                    "pad {} is at revision {}, not {expected}",
                    pad.name, pad.revision
                )));
            }
            let text = section::insert(&pad.text, &wanted, &p.text).map_err(|headings| {
                let listed = if headings.is_empty() {
                    "the pad has no headings".to_string()
                } else {
                    format!("headings: \"{}\"", headings.join("\", \""))
                };
                Error::new(
                    rpc::code::INVALID_PARAMS,
                    format!("no heading \"{}\" in pad {}; {listed}", p.heading, pad.name),
                )
            })?;
            found(
                store.set_text(&pad.name, &text, now_ms().max(0), &ctx.actor),
                &pad.name,
            )?;
            self.mirror(&store, &pad.name, &text)?;
            get(&store, &pad.name)
        })?;
        wrote(ctx, &pad.name)?;
        Ok(pad)
    }

    pub(super) async fn reorder(&self, ctx: &Ctx, p: ReorderParams) -> Result<Pad, Error> {
        if ctx.actor.kind == ActorKind::Ext {
            return Err(Error::forbidden("an Extension may not reorder pads"));
        }
        let store = self.store()?;
        let (pad, changed) = store.atomically(|_tx| {
            let pad = get(&store, &p.name)?;
            if pad.incarnation != p.expected_incarnation || pad.name != p.name {
                return Err(Error::conflict("the original pad creation changed"));
            }
            let mut order = store.list().map_err(Error::internal)?;
            let original: Vec<_> = order.iter().map(|pad| pad.incarnation.clone()).collect();
            order.retain(|entry| entry.incarnation != pad.incarnation);
            let at = if let Some(before) = &p.before {
                let target = get(&store, before)?;
                if target.home != pad.home || target.incarnation == pad.incarnation {
                    return Err(Error::conflict(
                        "reorder needs another pad of the same Home",
                    ));
                }
                order
                    .iter()
                    .position(|entry| entry.incarnation == target.incarnation)
                    .ok_or_else(|| Error::conflict("pad target changed"))?
            } else {
                order.len()
            };
            order.insert(at, pad.clone());
            let changed = original
                != order
                    .iter()
                    .map(|pad| pad.incarnation.clone())
                    .collect::<Vec<_>>();
            if changed {
                store.set_order(&order).map_err(Error::internal)?;
            }
            Ok((pad, changed))
        })?;
        if changed {
            ctx.emit(EventData::PadChanged(PadName {
                name: pad.name.clone(),
            }));
        }
        Ok(pad)
    }

    pub(super) async fn move_to(&self, ctx: &Ctx, p: MoveParams) -> Result<Pad, Error> {
        self.guard_note(ctx, &p.name)?;
        let store = self.store()?;
        let pad = get(&store, &p.name)?;
        if pad.home == p.home {
            return Ok(pad);
        }
        found(store.set_home(&pad.name, p.home.as_deref()), &pad.name)?;
        wrote(ctx, &pad.name)?;
        Ok(Pad {
            home: p.home,
            ..pad
        })
    }

    pub(super) async fn set_visibility(
        &self,
        ctx: &Ctx,
        p: SetVisibilityParams,
    ) -> Result<Pad, Error> {
        self.guard_note(ctx, &p.name)?;
        let store = self.store()?;
        let pad = get(&store, &p.name)?;
        if pad.visibility == p.visibility {
            return Ok(pad);
        }
        found(store.set_visibility(&pad.name, p.visibility), &pad.name)?;
        wrote(ctx, &pad.name)?;
        get(&store, &pad.name)
    }

    pub(super) async fn need(&self, ctx: &Ctx, p: NeedParams) -> Result<Pad, Error> {
        self.guard_note(ctx, &p.name)?;
        let need = match p.kind {
            None => None,
            Some(kind) => {
                let why = p.why.unwrap_or_default();
                if why.chars().count() > NEED_WHY_MAX {
                    return Err(Error::new(
                        rpc::code::INVALID_PARAMS,
                        format!("why is at most {NEED_WHY_MAX} characters"),
                    ));
                }
                Some(PadNeed {
                    kind,
                    why,
                    by: ctx.actor.clone(),
                    at: now_ms().max(0),
                })
            }
        };
        let store = self.store()?;
        let pad = get(&store, &p.name)?;
        if pad.need == need {
            return Ok(pad);
        }
        found(store.set_need(&pad.name, need.as_ref()), &pad.name)?;
        store
            .set_used(&pad.name, self.now())
            .map_err(Error::internal)?;
        ctx.emit(EventData::PadChanged(PadName {
            name: pad.name.clone(),
        }));
        Ok(Pad { need, ..pad })
    }

    pub(super) async fn pick(&self, ctx: &Ctx, p: PadPickParams) -> Result<PadPicked, Error> {
        self.guard_note(ctx, &p.name)?;
        let store = self.store()?;
        let pad = get(&store, &p.name)?;
        let blocks = pick::blocks(&pad.text);
        let block = blocks
            .iter()
            .find(|block| block.name == p.block)
            .ok_or_else(|| Error::not_found(format!("{} in pad {}", p.block, pad.name)))?;
        let index = match p.letter.as_bytes() {
            [letter @ b'A'..=b'Z'] => usize::from(letter - b'A'),
            _ => {
                return Err(Error::new(
                    rpc::code::INVALID_PARAMS,
                    format!("letter {} is not one capital letter", p.letter),
                ));
            }
        };
        let caption = block
            .captions
            .get(index)
            .ok_or_else(|| Error::not_found(format!("option {} of {}", p.letter, block.name)))?;
        let mut picks = store.picks(&pad.name).map_err(Error::internal)?;
        picks.retain(|stashed| stashed.block != block.name);
        picks.push(pick::Stored {
            block: block.name.clone(),
            hash: pick::hash(&block.text),
            letter: p.letter,
            caption: caption.clone(),
            who: ctx.actor.clone(),
            at: now_ms().max(0),
        });
        let stashed = store.pick_need(&pad.name).map_err(Error::internal)?;
        found(
            store.set_picks(&pad.name, &picks, stashed.as_ref(), pad.need.as_ref()),
            &pad.name,
        )?;
        found(store.reconcile_picks(&pad.name).map(|()| true), &pad.name)?;
        store
            .set_used(&pad.name, self.now())
            .map_err(Error::internal)?;
        ctx.emit(EventData::PadChanged(PadName {
            name: pad.name.clone(),
        }));
        Ok(PadPicked {
            pad: get(&store, &pad.name)?,
            doors: Vec::new(),
        })
    }

    pub(super) async fn export(&self, ctx: &Ctx, p: ExportParams) -> Result<(), Error> {
        if !Path::new(&p.path).is_absolute() {
            return Err(Error::new(
                rpc::code::INVALID_PARAMS,
                format!("export path must be absolute: {}", p.path),
            ));
        }
        let images = p.images.as_deref().unwrap_or_default();
        let folder = if images.is_empty() {
            None
        } else {
            let Some(stem) = p.path.strip_suffix(".md") else {
                return Err(Error::new(
                    rpc::code::INVALID_PARAMS,
                    format!("export path must end in .md to hold images: {}", p.path),
                ));
            };
            for image in images {
                let plain = image.name.len() > ".svg".len()
                    && image.name.ends_with(".svg")
                    && !image.name.contains(['/', '\\', '\0']);
                if !plain || image.name.starts_with("..") {
                    return Err(Error::new(
                        rpc::code::INVALID_PARAMS,
                        format!("image name must be a plain .svg file name: {}", image.name),
                    ));
                }
            }
            Some(stem)
        };
        let store = self.store()?;
        let pad = get(&store, &p.name)?;
        let failed = |what: &str, err: std::io::Error| {
            let code = match err.kind() {
                std::io::ErrorKind::NotFound => rpc::code::INVALID_PARAMS,
                _ => rpc::code::INTERNAL,
            };
            Error::new(code, format!("cannot export to {what}: {err}"))
        };
        std::fs::write(&p.path, p.text.as_deref().unwrap_or(&pad.text))
            .map_err(|err| failed(&p.path, err))?;
        if let Some(folder) = folder {
            std::fs::create_dir_all(folder).map_err(|err| failed(folder, err))?;
            for image in images {
                let target = Path::new(folder).join(&image.name);
                std::fs::write(&target, &image.svg)
                    .map_err(|err| failed(&target.to_string_lossy(), err))?;
            }
        }
        ctx.touch(Verb::Read, &item(&pad.name))?;
        Ok(())
    }

    pub(super) async fn set_storage(&self, ctx: &Ctx, p: SetStorageParams) -> Result<(), Error> {
        let store = self.store()?;
        if store.files().map_err(Error::internal)? == p.files {
            return Ok(());
        }
        let imported = store.atomically(|_tx| {
            let pads = store.list().map_err(Error::internal)?;
            for pad in &pads {
                name::validate(&pad.name)?;
            }
            let mut imported = Vec::new();
            for pad in &pads {
                if p.files {
                    files::write(&self.files_dir, &pad.name, &pad.text)?;
                } else if let Some(text) = files::read(&self.files_dir, &pad.name)?
                    && text != pad.text
                {
                    found(
                        store.set_text(&pad.name, &text, now_ms().max(0), &ctx.actor),
                        &pad.name,
                    )?;
                    imported.push(pad.name.clone());
                }
            }
            store.set_files(p.files).map_err(Error::internal)?;
            Ok(imported)
        })?;
        for name in &imported {
            wrote(ctx, name)?;
        }
        Ok(())
    }

    pub(crate) fn mirror(&self, store: &Store, name: &str, text: &str) -> Result<(), Error> {
        if store.files().map_err(Error::internal)? {
            files::write(&self.files_dir, name, text)?;
        }
        Ok(())
    }

    pub(super) fn store(&self) -> Result<std::sync::MutexGuard<'_, Store>, Error> {
        self.store
            .lock()
            .map_err(|_| Error::internal("pad store poisoned"))
    }
}

pub(super) fn get(store: &Store, name: &str) -> Result<Pad, Error> {
    name::validate(name)?;
    store
        .get(name)
        .map_err(Error::internal)?
        .ok_or_else(|| missing(&store.db, name))
}

pub(super) fn missing(db: &rusqlite::Connection, name: &str) -> Error {
    let names: Vec<String> = match crate::store::list_in(db) {
        Ok(pads) => pads.into_iter().map(|pad| pad.name).collect(),
        Err(e) => return Error::internal(e),
    };
    let rows = match crate::deletion::archived_in(db) {
        Ok(rows) => rows,
        Err(e) => return e,
    };
    let archived = rows
        .iter()
        .rfind(|a| a.name.to_lowercase() == name.to_lowercase());
    if let Some(a) = archived {
        return Error::not_found(format!(
            "pad {name}; Pad {} is archived; restore it with pad.restore {{operation: {}}}",
            a.name, a.operation
        ));
    }
    let nearest = names
        .iter()
        .map(|n| {
            (
                strsim::levenshtein(&n.to_lowercase(), &name.to_lowercase()),
                n,
            )
        })
        .filter(|(distance, _)| *distance <= 3 && *distance < name.chars().count())
        .min_by_key(|(distance, _)| *distance);
    let hint = match (nearest, names.is_empty()) {
        (Some((_, near)), _) => format!("; nearest is {near}"),
        (None, true) => "; no Pads exist".to_owned(),
        (None, false) => {
            let wanted = words(name);
            let mut ranked: Vec<(usize, &String)> = names
                .iter()
                .map(|n| (words(n).intersection(&wanted).count(), n))
                .collect();
            ranked.sort_by_key(|(shared, _)| std::cmp::Reverse(*shared));
            let listed = ranked
                .iter()
                .take(5)
                .map(|(_, n)| n.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            match names.len().saturating_sub(5) {
                0 => format!("; Pads: {listed}"),
                more => format!("; Pads: {listed}, and {more} more; pad.list shows all"),
            }
        }
    };
    let near_archived = rows
        .iter()
        .rev()
        .map(|a| {
            (
                strsim::levenshtein(&a.name.to_lowercase(), &name.to_lowercase()),
                a,
            )
        })
        .filter(|(distance, _)| *distance <= 3 && *distance < name.chars().count())
        .min_by_key(|(distance, _)| *distance);
    let restore = near_archived.map_or_else(String::new, |(_, a)| {
        format!(
            "; nearest archived is {}; restore it with pad.restore {{operation: {}}}",
            a.name, a.operation
        )
    });
    Error::not_found(format!("pad {name}{hint}{restore}"))
}

fn words(text: &str) -> std::collections::HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

pub(super) fn found(updated: rusqlite::Result<bool>, name: &str) -> Result<(), Error> {
    match updated.map_err(Error::internal)? {
        true => Ok(()),
        false => Err(Error::not_found(format!("pad {name}"))),
    }
}

pub(super) fn wrote(ctx: &Ctx, name: &str) -> Result<(), Error> {
    ctx.touch(Verb::Wrote, &item(name))?;
    ctx.emit(EventData::PadChanged(PadName { name: name.into() }));
    Ok(())
}

fn item(name: &str) -> String {
    format!("pad:{name}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_that_changed_no_row_is_not_found() {
        assert!(found(Ok(true), "notes").is_ok());
        let err = found(Ok(false), "notes").unwrap_err();
        assert!(matches!(err, Error::NotFound(_)));
    }
}
