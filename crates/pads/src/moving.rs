//! RM9814d: Pads brought in from another Project's Daemon.

use std::collections::HashMap;

use contracts::agent::MovedPadName;
use contracts::pad::Pad;

use crate::store::{PadDeletion, Store};
use crate::{Error, Pads, files, name};

impl Pads {
    /// Every Pad in `pads` is written here, or none is. A name this Project already holds is
    /// reissued with a number; `homes` maps the source Rail ids to this Project's, and a Pad whose
    /// Home is not in it lands at the Project root. The written names are in the order given.
    pub fn import_moved(
        &self,
        pads: &[Pad],
        homes: &HashMap<String, String>,
    ) -> Result<Vec<MovedPadName>, Error> {
        let store = self.store()?;
        store.atomically(|_tx| {
            let mut made: Vec<MovedPadName> = Vec::new();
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
                self.mirror(&store, &to, &pad.text)?;
                made.push(MovedPadName {
                    from: pad.name.clone(),
                    to,
                });
            }
            Ok(made)
        })
    }

    /// Takes back what `import_moved` wrote, files included.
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
