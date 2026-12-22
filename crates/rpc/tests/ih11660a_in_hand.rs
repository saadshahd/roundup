//! IH11660a: an item is marked in hand on disk before its handler runs.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use rpc::spool::{self, Hand};

fn modified(queue: &std::path::Path, id: &str) -> std::time::SystemTime {
    std::fs::metadata(queue.join(id))
        .unwrap()
        .modified()
        .unwrap()
}

#[test]
fn ih11660a_an_item_is_in_hand_on_disk_before_its_handler_runs() {
    let queue = tempfile::tempdir().unwrap();
    let queue = queue.path();
    for id in ["a1:7", "b2:1"] {
        spool::append(queue, id, &format!("{{\"id\":\"{id}\"}}")).unwrap();
    }
    let untouched = modified(queue, "b2:1");
    std::thread::sleep(std::time::Duration::from_millis(20));

    assert_eq!(spool::hold(queue, "a1:7").unwrap(), Hand::Marked);
    assert_eq!(spool::hold(queue, "a1:7").unwrap(), Hand::Marked);
    assert_eq!(spool::hold(queue, "a1:7").unwrap(), Hand::SetAside);
    assert_eq!(modified(queue, "b2:1"), untouched);
    assert!(queue.join(spool::SET_ASIDE).join("a1:7").is_file());
    assert_eq!(
        spool::pending(queue)
            .unwrap()
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>(),
        ["b2:1"]
    );

    spool::append(queue, "a1:8", "{}").unwrap();
    for _ in 0..3 {
        assert_eq!(spool::hold(queue, "a1:8").unwrap(), Hand::Marked);
        spool::release(queue, "a1:8").unwrap();
    }
    assert_eq!(spool::hold(queue, "a1:8").unwrap(), Hand::Marked);
    spool::remove(queue, "a1:8").unwrap();
    spool::append(queue, "a1:8", "{}").unwrap();
    assert_eq!(spool::hold(queue, "a1:8").unwrap(), Hand::Marked);
    assert_eq!(spool::hold(queue, "a1:8").unwrap(), Hand::Marked);
}
