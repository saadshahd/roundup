use super::Sidecar;
use super::tests::script;

fn resolver(dir: &std::path::Path) -> Sidecar {
    script(
        dir,
        "node",
        r#"echo start >>starts
while read -r line; do
  id=${line#*sessionId\":\"}
  id=${id%%\"*}
  case $id in
    refused) echo '{"sdk":"0.3.309","error":"not found"}' ;;
    fatal) exit 1 ;;
    *) echo "{\"sdk\":\"0.3.309\",\"path\":\"$id\"}" ;;
  esac
done"#,
    );
    std::fs::write(dir.join("list.mjs"), "").unwrap();
    Sidecar::at(dir.to_owned())
}

fn look_up_together<const N: usize>(
    sidecar: &Sidecar,
    ids: [&str; N],
) -> [Option<std::path::PathBuf>; N] {
    let config = &sidecar.dir;
    ids.map(|id| {
        sidecar.queue(
            config,
            serde_json::json!({"op": "resolve", "sessionId": id}),
        )
    })
    .map(|answer| sidecar.answered(config, &answer).ok())
}

#[test]
fn ro6_lookups_that_wait_together_share_one_sidecar() {
    let dir = tempfile::tempdir().unwrap();

    let paths = look_up_together(&resolver(dir.path()), ["a", "refused", "b"]);

    assert_eq!(paths, [Some("a".into()), None, Some("b".into())]);
    let starts = std::fs::read_to_string(dir.path().join("starts")).unwrap();
    assert_eq!(starts.lines().count(), 1);
}

#[test]
fn ro6_a_sidecar_that_dies_fails_its_waiters_and_the_next_lookup_starts_another() {
    let dir = tempfile::tempdir().unwrap();
    let sidecar = resolver(dir.path());

    let paths = look_up_together(&sidecar, ["a", "fatal", "b"]);

    assert_eq!(paths, [Some("a".into()), None, None]);
    assert_eq!(look_up_together(&sidecar, ["b"]), [Some("b".into())]);
}
