use contracts::{
    EventData,
    pad::{Pad, RenameParams},
};
use rpc::Ctx;

use crate::{Error, Pads, get, name, store, wrote};

impl Pads {
    pub(super) async fn rename(&self, ctx: &Ctx, p: RenameParams) -> Result<Pad, Error> {
        name::validate(&p.new_name)?;
        self.guard_note(ctx, &p.name)?;
        self.guard_note(ctx, &p.new_name)?;
        let store = self.store()?;
        let pad = store.atomically(|_tx| {
            let pad = get(&store, &p.name)?;
            if pad.incarnation != p.expected_incarnation || pad.name != p.name {
                return Err(Error::conflict("the original pad name or creation changed"));
            }
            if store::key(&pad.name) != store::key(&p.new_name)
                && store.get(&p.new_name).map_err(Error::internal)?.is_some()
            {
                return Err(Error::conflict(format!("pad exists: {}", p.new_name)));
            }
            if pad.name == p.new_name {
                return Ok(pad);
            }
            store
                .rename(&pad.name, &p.new_name)
                .map_err(Error::internal)?;
            get(&store, &p.new_name)
        })?;
        if p.name != pad.name {
            wrote(ctx, &pad.name)?;
            ctx.emit(EventData::PadRenamed {
                incarnation: pad.incarnation.clone(),
                name: pad.name.clone(),
                previous_name: p.name,
            });
        }
        Ok(pad)
    }
}
