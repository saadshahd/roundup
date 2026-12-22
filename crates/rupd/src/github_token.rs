//! HU97, HU98: `github.prCreate` opens a PR with the token of the GitHub App the Project's settings
//! name, and sets the labels the repository has.

use rpc::{RpcError, code};
use serde::Deserialize;

use crate::github::{gh, gh_as};
use crate::{Conn, Daemon};

const CLIENT_ID: &str = "prAppClientId";
const KEY_SECRET: &str = "prAppKeySecret";

#[derive(Deserialize)]
struct Named {
    name: String,
}

/// The value the Daemon's environment holds under a secret's name.
#[expect(
    clippy::disallowed_methods,
    reason = "the setting names the variable that holds the secret; the Daemon never stores the value"
)]
fn secret(name: &str) -> Option<String> {
    #[cfg(test)]
    if let Some(value) = tests::SECRETS.with(|s| s.borrow().get(name).cloned()) {
        return Some(value);
    }
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// An error with `token` left out of its text.
pub(crate) fn hide(mut err: RpcError, token: &str) -> RpcError {
    err.message = err.message.replace(token, "***");
    err
}

fn jwt(client_id: &str, key: &str) -> Result<String, String> {
    use base64::Engine as _;
    use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};

    let pem = key.replace("\\n", "\n");
    let body: String = pem
        .lines()
        .filter(|line| !line.starts_with("-----"))
        .flat_map(str::split_whitespace)
        .collect();
    let der = STANDARD
        .decode(body)
        .map_err(|err| format!("the key is not an RSA private key in PEM: {err}"))?;
    let pair = ring::signature::RsaKeyPair::from_der(&der)
        .or_else(|_| ring::signature::RsaKeyPair::from_pkcs8(&der))
        .map_err(|err| format!("the key is not an RSA private key in PEM: {err}"))?;
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let claims = serde_json::json!({ "iss": client_id, "iat": now - 60, "exp": now + 540 });
    let head = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
    let unsigned = format!("{head}.{}", URL_SAFE_NO_PAD.encode(claims.to_string()));
    let mut sig = vec![0; pair.public().modulus_len()];
    pair.sign(
        &ring::signature::RSA_PKCS1_SHA256,
        &ring::rand::SystemRandom::new(),
        unsigned.as_bytes(),
        &mut sig,
    )
    .map_err(|err| err.to_string())?;
    Ok(format!("{unsigned}.{}", URL_SAFE_NO_PAD.encode(sig)))
}

impl Daemon {
    /// The App's installation token when both settings name a secret, else `None`: the owner's `gh`.
    pub(crate) async fn pr_token(&self, conn: &Conn) -> Result<Option<String>, RpcError> {
        let Some(dir) = conn.actor.id.strip_prefix("ext:") else {
            return Ok(None);
        };
        let set = self.extensions.setting_values(self, dir)?;
        let named = |setting: &str| {
            set.get(setting)
                .and_then(|value| value.as_str())
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
        };
        let (Some(id_name), Some(key_name)) = (named(CLIENT_ID), named(KEY_SECRET)) else {
            return Ok(None);
        };
        let fail = |setting: &str, cause: String| {
            RpcError::new(
                code::INVALID_PARAMS,
                format!("{setting}: no installation token: {cause}"),
            )
        };
        let client_id = secret(&id_name)
            .ok_or_else(|| fail(CLIENT_ID, format!("the environment holds no {id_name}")))?;
        let key = secret(&key_name)
            .ok_or_else(|| fail(KEY_SECRET, format!("the environment holds no {key_name}")))?;
        let signed = jwt(&client_id, &key).map_err(|cause| fail(KEY_SECRET, cause))?;
        let bearer = format!("Authorization: Bearer {signed}");
        let exchange = async {
            let id = gh(
                &self.project,
                &[
                    "api",
                    "-H",
                    &bearer,
                    "repos/{owner}/{repo}/installation",
                    "--jq",
                    ".id",
                ],
                None,
            )
            .await?;
            let path = format!("app/installations/{}/access_tokens", id.trim());
            gh(
                &self.project,
                &["api", "-X", "POST", "-H", &bearer, &path, "--jq", ".token"],
                None,
            )
            .await
        };
        let token = exchange
            .await
            .map_err(|err| fail(KEY_SECRET, hide(err, &signed).message))?;
        let token = token.trim().to_owned();
        if token.is_empty() {
            return Err(fail(KEY_SECRET, "GitHub answered with no token".into()));
        }
        Ok(Some(token))
    }

    /// HU98: the labels the repository has among `wanted`, and the ones it lacks.
    pub(crate) async fn split_labels(
        &self,
        token: Option<&str>,
        wanted: Vec<String>,
    ) -> Result<(Vec<String>, Vec<String>), RpcError> {
        let args = ["label", "list", "--json", "name", "--limit", "1000"];
        let listed = match token {
            Some(token) => gh_as(token, &self.project, &args, None).await?,
            None => gh(&self.project, &args, None).await?,
        };
        let known: Vec<Named> = serde_json::from_str(&listed)
            .map_err(|_| RpcError::internal("gh label list printed output that is not JSON"))?;
        let mut kept = Vec::new();
        let mut missing = Vec::new();
        for label in wanted {
            let has = known.iter().any(|row| row.name == label);
            let into = if has { &mut kept } else { &mut missing };
            if !into.contains(&label) {
                into.push(label);
            }
        }
        Ok((kept, missing))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        pub(crate) static SECRETS: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
    }
}
