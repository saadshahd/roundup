#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use std::path::PathBuf;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};

const MODULE: &str = r#"import { writeFileSync } from "node:fs";
import { getCACertificates } from "node:tls";
export async function register() {
  const trusted = new Set(getCACertificates("default"));
  const system = getCACertificates("system").every((certificate) => trusted.has(certificate));
  writeFileSync(new URL("system", import.meta.url), `${system}`);
  await fetch("https://jira.test/").catch(() => {});
}
"#;

#[tokio::test]
async fn jr25_an_extension_uses_the_proxy_and_the_system_certificates() {
    let root = tempfile::tempdir().unwrap();
    let base = root.path().canonicalize().unwrap();
    let project = base.join("proj");
    let home = base.join("home");
    let extension = home.join(".roundup/extensions/net");
    for dir in [&project, &extension, &base.join("data")] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(
        extension.join("rup-extension.json"),
        r#"{"name":"net","module":"index.mjs","permissions":[]}"#,
    )
    .unwrap();
    std::fs::write(extension.join("index.mjs"), MODULE).unwrap();
    let proxy = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", proxy.local_addr().unwrap());

    let bin = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
    let _daemon = rupd_harness::start(&bin, &project, true, |cmd| {
        cmd.env("HOME", &home)
            .env("ROUNDUP_SIDECAR_DIR", base.join("unused-sidecar"))
            .env("CLAUDE_CONFIG_DIR", base.join("config"))
            .env("ROUNDUP_DATA_DIR", base.join("data"))
            .env_remove("NO_PROXY")
            .env_remove("no_proxy")
            .env_remove("https_proxy")
            .env("HTTPS_PROXY", &address);
    });

    let (connection, _) = tokio::time::timeout(Duration::from_secs(20), proxy.accept())
        .await
        .expect("no call reached the proxy")
        .unwrap();
    let mut asked = String::new();
    BufReader::new(connection)
        .read_line(&mut asked)
        .await
        .unwrap();
    assert_eq!(asked.trim_end(), "CONNECT jira.test:443 HTTP/1.1");
    assert_eq!(
        std::fs::read_to_string(extension.join("system")).unwrap(),
        "true"
    );
}
