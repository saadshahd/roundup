use crate::Terminals;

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
