#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::path::Path;

use rpc::spool;

#[test]
fn sp8684c_a_daemon_sees_only_its_own_spool() {
    let root = tempfile::tempdir().unwrap();
    let daemons = ["/p1/rupd.sock", "/p2/rupd.sock", "/app1.sock", "/app2.sock"];
    for socket in daemons {
        let queue = spool::queue(root.path(), Path::new(socket));
        spool::append(
            &queue,
            "7:1",
            &format!("{{\"id\":\"7:1\",\"from\":\"{socket}\"}}"),
        )
        .unwrap();
    }
    for socket in daemons {
        let queue = spool::queue(root.path(), Path::new(socket));
        let seen = spool::pending(&queue).unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].line().unwrap().contains(socket));
    }
}

#[test]
fn sp8684c_removing_an_item_writes_no_other_item() {
    let queue = tempfile::tempdir().unwrap();
    for seq in 1..=200 {
        let id = format!("a1:{seq}");
        spool::append(queue.path(), &id, &format!("{{\"id\":\"{id}\"}}")).unwrap();
    }
    let stamp = |id: &str| {
        std::fs::metadata(queue.path().join(id))
            .unwrap()
            .modified()
            .unwrap()
    };
    let (first, last) = (stamp("a1:2"), stamp("a1:200"));

    spool::remove(queue.path(), "a1:1").unwrap();

    assert_eq!(spool::pending(queue.path()).unwrap().len(), 199);
    assert_eq!((stamp("a1:2"), stamp("a1:200")), (first, last));
    assert!(!queue.path().join("a1:1").exists());
}

#[test]
fn oc8711i_a_spool_folder_unseen_for_the_window_is_removed() {
    let root = tempfile::tempdir().unwrap();
    let old = spool::queue(root.path(), Path::new("/gone.sock"));
    let seen = spool::queue(root.path(), Path::new("/seen.sock"));
    let own = spool::queue(root.path(), Path::new("/own.sock"));
    for queue in [&old, &seen, &own] {
        spool::append(queue, "a1:1", "{}").unwrap();
    }
    let ago = |queue: &Path, days: u64| {
        let at = std::time::SystemTime::now() - std::time::Duration::from_secs(days * 86_400);
        std::fs::File::open(queue)
            .unwrap()
            .set_modified(at)
            .unwrap();
    };
    ago(&old, 31);
    ago(&seen, 29);
    ago(&own, 40);

    let removed = spool::expire(root.path(), &own, spool::EXPIRY).unwrap();

    assert_eq!(removed, 1);
    assert!(!old.exists());
    assert!(seen.exists());
    assert!(own.exists());
}
