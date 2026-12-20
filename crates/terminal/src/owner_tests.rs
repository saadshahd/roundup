use crate::Terminals;
use contracts::terminal::TerminalInfo;

fn open(count: usize) -> (tempfile::TempDir, Terminals, Vec<String>) {
    let dir = tempfile::tempdir().unwrap();
    let terminals = Terminals::open(dir.path(), rpc::Bus::new()).unwrap();
    let ids = (0..count)
        .map(|n| {
            terminals
                .open_read_only(&format!("owner-{n}"), 80, 24)
                .unwrap()
        })
        .collect();
    (dir, terminals, ids)
}

#[tokio::test]
async fn dod_owner_names_one_terminal_without_listing_all() {
    let (_dir, terminals, ids) = open(3);
    assert_eq!(terminals.owner(&ids[1]), Some(Some("owner-1".to_owned())));
    assert_eq!(terminals.owner("9999"), None);
    assert_eq!(terminals.owner("not-a-number"), None);
}

/// The guard's old path (`terminal.list` as JSON, decoded, searched) against `owner`.
/// `cargo test -p terminal --release dod_owner_bench -- --ignored --nocapture`
#[tokio::test]
#[ignore = "timing loop"]
async fn dod_owner_bench() {
    let (_dir, terminals, ids) = open(40);
    let id = &ids[20];
    let rounds = 20_000;
    let start = std::time::Instant::now();
    for _ in 0..rounds {
        let listed = serde_json::to_value(terminals.list().await).unwrap();
        let infos: Vec<TerminalInfo> = serde_json::from_value(listed).unwrap();
        let owner = infos
            .iter()
            .find(|info| &info.id == id)
            .map(|i| i.owner.clone());
        std::hint::black_box(owner);
    }
    let before = start.elapsed();
    let start = std::time::Instant::now();
    for _ in 0..rounds {
        std::hint::black_box(terminals.owner(id));
    }
    let after = start.elapsed();
    println!(
        "owner lookup, 40 terminals: list+json {:.0} ns, owner {:.0} ns",
        before.as_nanos() as f64 / f64::from(rounds),
        after.as_nanos() as f64 / f64::from(rounds)
    );
}
