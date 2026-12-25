use std::time::Duration;

use contracts::phone::PhoneOpen;
use rupd::test_support::PhoneSessions;

#[test]
fn unk2_the_phone_keeps_its_open_pad_and_last_seen_across_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let writer = PhoneOpen {
        agent: "7".into(),
        name: "writer".into(),
    };
    let before = PhoneSessions::kept_in(dir.path(), Duration::ZERO);
    let id = before.sign_in("iPhone");
    before.open(id, writer.clone());

    let hour = Duration::from_secs(3600);
    let after = PhoneSessions::kept_in(dir.path(), hour).phones();

    assert_eq!(after[0].open, Some(writer));
    assert!(
        after[0].last_seen >= hour - Duration::from_secs(60),
        "{:?}",
        after[0].last_seen
    );
}
