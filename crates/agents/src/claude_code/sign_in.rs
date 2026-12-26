use crate::limits::run;
use std::time::Duration;

pub(crate) const INSTALL_URL: &str = "https://code.claude.com/docs/en/setup";
pub(crate) const SIGN_IN: [&str; 2] = ["auth", "login"];

fn logged_in(output: &str) -> Option<bool> {
    serde_json::from_str::<serde_json::Value>(output)
        .ok()?
        .get("loggedIn")?
        .as_bool()
}

fn answered(output: &str) -> bool {
    logged_in(output).is_some()
}

pub(crate) fn signed_in(bound: Duration) -> Option<bool> {
    let bin = super::Launcher::BIN.chosen();
    let output = run(&bin, &["auth", "status"], "", answered, bound).ok()?;
    logged_in(&output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn egp9_claude_status_keeps_only_logged_in() {
        let said = r#"{"loggedIn":true,"email":"me@example.com","orgName":"Acme"}"#;
        assert_eq!(logged_in(said), Some(true));
        assert_eq!(logged_in(r#"{"loggedIn":false}"#), Some(false));
        assert_eq!(logged_in("not json"), None);
        assert_eq!(logged_in(r#"{"email":"me@example.com"}"#), None);
        assert_eq!(logged_in(r#"{"loggedIn":"yes"}"#), None);
    }
}
