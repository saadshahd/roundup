use std::path::{Path, PathBuf};
use std::process::Command;

use security_framework::os::macos::keychain::{CreateOptions, SecKeychain};
use security_framework::os::macos::passwords::find_generic_password;

use super::Keychain;
use crate::extensions::secrets::SecretStore;

const ACCOUNT: &str = "really/apiKey";
const VALUE: &str = "test-value \"é\"\nsecond line";
const IN_PROCESS: &str = "roundup.xm21.in-process";
const REBUILT: &str = "XM21_REBUILT_READS";

struct Throwaway(PathBuf);

impl Throwaway {
    fn new(name: &str) -> Self {
        let file = Path::new(&std::env::var("HOME").unwrap()).join(format!(
            "Library/Keychains/{name}-{}.keychain-db",
            std::process::id()
        ));
        CreateOptions::new()
            .password("throwaway")
            .create(&file)
            .unwrap();
        Self(file)
    }

    fn keep_in_process(&self) {
        SecKeychain::open(&self.0)
            .unwrap()
            .add_generic_password(IN_PROCESS, ACCOUNT, VALUE.as_bytes())
            .unwrap();
    }

    fn reads_in_process(&self) -> bool {
        find_generic_password(
            Some(&[SecKeychain::open(&self.0).unwrap()]),
            IN_PROCESS,
            ACCOUNT,
        )
        .is_ok()
    }
}

impl Drop for Throwaway {
    fn drop(&mut self) {
        let _ = Command::new("/usr/bin/security")
            .arg("delete-keychain")
            .arg(&self.0)
            .status();
    }
}

#[test]
fn xm21_a_rebuilt_daemon_reads_the_secret_without_a_prompt() {
    let _quiet = SecKeychain::disable_user_interaction().unwrap();
    if let Some(file) = std::env::var_os(REBUILT) {
        let kept = Throwaway(file.into());
        let (in_process, through_tool) = (
            kept.reads_in_process(),
            Keychain::at(kept.0.clone()).get(ACCOUNT),
        );
        std::mem::forget(kept);
        assert!(
            !in_process,
            "a rebuilt binary reads an item kept in-process, so this test proves nothing"
        );
        assert_eq!(through_tool.as_deref(), Some(VALUE));
        return;
    }
    let kept = Throwaway::new("xm21-rebuilt");
    let store = Keychain::at(kept.0.clone());
    store.set(ACCOUNT, VALUE, "").unwrap();
    kept.keep_in_process();
    assert!(kept.reads_in_process());

    let folder = tempfile::tempdir().unwrap();
    let rebuilt = folder.path().join("rebuilt");
    std::fs::copy(std::env::current_exe().unwrap(), &rebuilt).unwrap();
    let signed = Command::new("codesign")
        .args(["--force", "--sign", "-", "--identifier", "xm21-rebuilt"])
        .arg(&rebuilt)
        .output()
        .unwrap();
    assert!(signed.status.success(), "{signed:?}");
    let read = Command::new(&rebuilt)
        .args([
            "--exact",
            "extensions::keychain::tests::xm21_a_rebuilt_daemon_reads_the_secret_without_a_prompt",
        ])
        .env(REBUILT, &kept.0)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&read.stdout);
    assert!(read.status.success() && said.contains("1 passed"), "{said}");
    store.delete(ACCOUNT).unwrap();
    assert_eq!(store.note(ACCOUNT), None);
}

#[test]
fn xm21_a_value_too_long_is_refused_and_the_kept_one_stays() {
    let _quiet = SecKeychain::disable_user_interaction().unwrap();
    let kept = Throwaway::new("xm21-long");
    let store = Keychain::at(kept.0.clone());
    store.set(ACCOUNT, &"k".repeat(2800), "").unwrap();
    let refused = store.set(ACCOUNT, &"z".repeat(3000), "").unwrap_err();
    assert!(!refused.contains("zzz"), "{refused}");
    assert_eq!(store.get(ACCOUNT), Some("k".repeat(2800)));
}

#[test]
fn xm21_a_kept_secret_is_replaced_without_a_prompt() {
    let _quiet = SecKeychain::disable_user_interaction().unwrap();
    let kept = Throwaway::new("xm21-replaced");
    let store = Keychain::at(kept.0.clone());
    store.set(ACCOUNT, "mistyped", "").unwrap();
    store.set(ACCOUNT, VALUE, "").unwrap();
    assert_eq!(store.get(ACCOUNT).as_deref(), Some(VALUE));
}

#[test]
fn xm25_the_note_is_read_apart_from_the_value_and_replaced_with_it() {
    let _quiet = SecKeychain::disable_user_interaction().unwrap();
    let kept = Throwaway::new("xm25-note");
    let store = Keychain::at(kept.0.clone());
    assert_eq!(store.note(ACCOUNT), None);
    store.set(ACCOUNT, VALUE, "X-Org,X-Team").unwrap();
    assert_eq!(store.note(ACCOUNT).as_deref(), Some("X-Org,X-Team"));
    store.set(ACCOUNT, VALUE, "X-Team").unwrap();
    assert_eq!(store.note(ACCOUNT).as_deref(), Some("X-Team"));
    assert_eq!(store.get(ACCOUNT).as_deref(), Some(VALUE));
}
