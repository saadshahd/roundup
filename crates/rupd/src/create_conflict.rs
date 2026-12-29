use rpc::{RpcError, code};

pub trait PadNames {
    fn holds_name(&self, name: &str) -> bool;
}

impl PadNames for pads::Pads {
    fn holds_name(&self, name: &str) -> bool {
        self.get(name).ok().flatten().is_some()
    }
}

pub fn judge_create_conflict(
    names: &dyn PadNames,
    name: &str,
    mut error: RpcError,
) -> (RpcError, bool) {
    let exists = error.code == code::CONFLICT && names.holds_name(name);
    if exists {
        error.message = format!(
            "{}; a Pad that exists is changed by `pad_write` or `pad_append`",
            error.message
        );
    }
    (error, exists)
}
