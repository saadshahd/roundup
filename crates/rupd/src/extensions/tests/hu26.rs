use super::*;

pub(super) fn github_manifest(
    granted: Vec<contracts::extension::Capability>,
) -> crate::extensions::manifest::Manifest {
    crate::extensions::manifest::Manifest {
        name: "hum".into(),
        module: "index.mjs".into(),
        permissions: Vec::new(),
        uses: granted.clone(),
        dir: "hum".into(),
        granted,
        ..Default::default()
    }
}

const GITHUB_CALLS: [(&str, &str); 3] = [
    (
        "prCreate",
        r#"{"head":"b","base":"main","title":"T","body":"B"}"#,
    ),
    ("branchRules", r#"{"branch":"main"}"#),
    ("prAutoMerge", r#"{"number":7}"#),
];

#[tokio::test]
async fn hu26_github_calls_run_through_the_users_gh() {
    let bin = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let pr = r#"{"number":7,"url":"https://github.com/o/r/pull/7","title":"T","body":"B","state":"OPEN","isDraft":false,"autoMergeRequest":null,"headRefOid":"abc","mergedAt":null}"#;
    let rules = r#"[{"type":"pull_request","parameters":{"allowed_merge_methods":["merge"]}},{"type":"required_status_checks","parameters":{"required_status_checks":[{"context":"check"}]}}]"#;
    let fake = crate::github::tests::fake_gh(
        bin.path(),
        &format!(
            "case \"$1 $2\" in 'pr create') cp \"$0.stdin\" \"$0.create\"; echo https://github.com/o/r/pull/7;; 'pr view') echo '{pr}';; api*) echo '{rules}';; esac; exit 0"
        ),
    );
    crate::github::tests::FAKE.with(|f| *f.borrow_mut() = Some(fake));
    let daemon = Arc::new(crate::tests::daemon_in(project.path()));
    let host = crate::extensions::Host::new(bin.path().join("ext"));
    let manifest = github_manifest(vec![contracts::extension::Capability::Github]);
    let argv = || std::fs::read_to_string(bin.path().join("gh.argv")).unwrap_or_default();

    let created = host
        .call(
            &daemon,
            &manifest,
            "github.prCreate",
            serde_json::from_str(GITHUB_CALLS[0].1).unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(created["number"], 7);
    assert_eq!(
        argv().lines().next().unwrap(),
        "pr create --head b --base main --title T --body-file -"
    );
    assert_eq!(
        std::fs::read_to_string(bin.path().join("gh.create")).unwrap(),
        "B"
    );

    let before = argv().lines().count();
    let found = host
        .call(
            &daemon,
            &manifest,
            "github.branchRules",
            json!({"branch":"main"}),
        )
        .await
        .unwrap();
    assert_eq!(
        found,
        json!({"requiresPr":true,"requiredChecks":["check"],"mergeMethods":["merge"]})
    );
    assert_eq!(argv().lines().count(), before + 1);
    assert!(argv().contains("api repos/{owner}/{repo}/rules/branches/main"));

    host.call(
        &daemon,
        &manifest,
        "github.prAutoMerge",
        json!({"number":7}),
    )
    .await
    .unwrap();
    assert_eq!(argv().matches("pr merge 7 --auto --merge").count(), 1);
    let cwd = std::fs::canonicalize(&daemon.project).unwrap();
    assert_eq!(
        std::fs::read_to_string(bin.path().join("gh.cwd"))
            .unwrap()
            .trim(),
        cwd.to_str().unwrap()
    );
}

#[tokio::test]
async fn hu26_an_extension_without_the_capability_is_refused() {
    let bin = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let fake = crate::github::tests::fake_gh(bin.path(), "exit 0");
    crate::github::tests::FAKE.with(|f| *f.borrow_mut() = Some(fake));
    let daemon = Arc::new(crate::tests::daemon_in(project.path()));
    let host = crate::extensions::Host::new(bin.path().join("ext"));
    let mut manifest = github_manifest(Vec::new());
    manifest.permissions = vec!["github".into()];
    for (function, params) in GITHUB_CALLS {
        let err = host
            .call(
                &daemon,
                &manifest,
                &format!("github.{function}"),
                serde_json::from_str(params).unwrap(),
            )
            .await
            .unwrap_err();
        assert_eq!(err.code, code::FORBIDDEN, "{function}");
    }
    assert!(!bin.path().join("gh.argv").exists());
}
