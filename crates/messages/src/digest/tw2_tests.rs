use super::tests::{ask, entries, rail, status};
use super::*;
use contracts::Kind;

#[test]
fn tw2_a_digest_reads_status_at_write_time() {
    let seen = Seen::default();
    let before = ask(&seen, &rail(), &[], &[], &[]);
    assert_eq!(entries(&before)[0].kind, Kind::Working);

    let label = "waiting on a trust prompt for /tmp/extra";
    let mut nodes = rail();
    nodes[1] = crate::tests::edit(nodes[1].clone(), |agent| {
        agent.status = Some(status(Kind::NeedsYou, label));
    });
    let after = ask(&seen, &nodes, &[], &[], &[]);
    let entry = entries(&after)[0];
    assert_eq!((entry.kind, entry.last.as_str()), (Kind::NeedsYou, label));
}
