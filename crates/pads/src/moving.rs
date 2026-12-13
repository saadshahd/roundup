use std::collections::HashMap;

use contracts::agent::MovedPadName;
use contracts::pad::Pad;

use crate::store::{PadDeletion, Store};
use crate::{Error, Pads, files, name};

impl Pads {
    pub fn import_moved(
        &self,
        pads: &[Pad],
        homes: &HashMap<String, String>,
    ) -> Result<Vec<MovedPadName>, Error> {
        let store = self.store()?;
        let mut made: Vec<MovedPadName> = Vec::new();
        let mut written: Vec<String> = Vec::new();
        let imported = store.atomically(|_tx| {
            for pad in pads {
                name::validate(&pad.name)?;
                let to = free_name(&store, &pad.name, &made)?;
                let mut landed = pad.clone();
                landed.name.clone_from(&to);
                landed.home = pad.home.as_ref().and_then(|home| homes.get(home)).cloned();
                if !store.insert(&landed).map_err(Error::internal)? {
                    return Err(Error::conflict(format!("pad exists: {to}")));
                }
                if let Some(need) = &pad.need {
                    store.set_need(&to, Some(need)).map_err(Error::internal)?;
                }
                let fresh = files::read(&self.files_dir, &to)?.is_none();
                self.mirror(&store, &to, &pad.text)?;
                if fresh {
                    written.push(to.clone());
                }
                made.push(MovedPadName {
                    from: pad.name.clone(),
                    to,
                });
            }
            Ok(())
        });
        match imported {
            Ok(()) => Ok(made),
            Err(error) => {
                for name in &written {
                    files::remove(&self.files_dir, name);
                }
                Err(error)
            }
        }
    }

    pub fn discard_moved(&self, made: &[MovedPadName]) -> Result<(), Error> {
        let store = self.store()?;
        let files_on = store.files().map_err(Error::internal)?;
        store.atomically(|_tx| {
            for pad in made {
                store
                    .record_deletion(&pad.to, PadDeletion::Cleanup)
                    .map_err(Error::internal)?;
                store.delete(&pad.to).map_err(Error::internal)?;
            }
            Ok(())
        })?;
        if files_on {
            for pad in made {
                files::remove(&self.files_dir, &pad.to);
            }
        }
        Ok(())
    }
}

fn free_name(store: &Store, wanted: &str, made: &[MovedPadName]) -> Result<String, Error> {
    let taken = |candidate: &str| -> Result<bool, Error> {
        Ok(store.get(candidate).map_err(Error::internal)?.is_some()
            || made
                .iter()
                .any(|pad| crate::store::key(&pad.to) == crate::store::key(candidate)))
    };
    if !taken(wanted)? {
        return Ok(wanted.to_owned());
    }
    (2..)
        .map(|n| format!("{wanted}-{n}"))
        .find_map(|candidate| match taken(&candidate) {
            Ok(false) => Some(Ok(candidate)),
            Ok(true) => None,
            Err(error) => Some(Err(error)),
        })
        .unwrap_or_else(|| Err(Error::internal("no free pad name")))
}
