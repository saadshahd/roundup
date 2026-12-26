use crate::limits::{never, run};
use std::time::Duration;

pub(crate) const INSTALL_URL: &str = "https://developers.openai.com/codex/cli";
pub(crate) const SIGN_IN: [&str; 1] = ["login"];

pub(crate) fn signed_in(bound: Duration) -> Option<bool> {
    let bin = super::launch::BIN.chosen();
    match run(&bin, &["login", "status"], "", never, bound) {
        Ok(_) => Some(true),
        Err(reason) if reason == "non-zero exit" => Some(false),
        Err(_) => None,
    }
}
