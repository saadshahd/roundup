#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use agents::tokens::{EngineFacts, Reply, Spent, fold, read_replies};
use contracts::engines::EngineLimit;
use serde_json::json;

const NOW: i64 = 1_800_000_000;

fn at(tokens: u64) -> Reply {
    Reply {
        at: NOW - 100,
        tokens,
    }
}

fn spent(workstream: &str, door: bool, engine: &str, tokens: Option<u64>) -> Spent {
    Spent {
        workstream: workstream.into(),
        door,
        engine: engine.into(),
        replies: tokens.map(|tokens| vec![at(tokens)]),
    }
}

fn week(left: u8) -> EngineLimit {
    EngineLimit {
        label: "This week".into(),
        remaining_pct: left,
        resets_at: NOW + 3600,
        out: left == 0,
        known: true,
        runs_out_at: None,
    }
}

fn facts(engine: &str, limits: Vec<EngineLimit>) -> EngineFacts {
    EngineFacts {
        engine: engine.into(),
        label: engine.into(),
        free: false,
        failed: false,
        limits,
    }
}

#[test]
fn wtk1_a_workstream_sums_its_door_and_every_agent() {
    let mut all = vec![spent("w", true, "claude-code", Some(400_000))];
    all.extend((0..7).map(|_| spent("w", false, "claude-code", Some(800_000 / 7))));
    all.push(spent("other", false, "claude-code", Some(9_000_000)));
    let got = fold("w", &all, &[]);
    assert_eq!(got.door, Some(400_000));
    assert_eq!(got.agents.count, 7);
    assert_eq!(got.agents.tokens, Some(7 * (800_000 / 7)));
    assert_eq!(got.total, 400_000 + 7 * (800_000 / 7));
    assert!(!got.at_least);
    assert_eq!(got.engines.len(), 1);
    assert_eq!(got.engines[0].tokens, Some(got.total));

    let none = fold("w", &[spent("w", true, "claude-code", Some(5))], &[]);
    assert_eq!((none.agents.count, none.agents.tokens), (0, Some(0)));
}

#[test]
fn wtk1_an_unreadable_transcript_is_not_known_and_not_zero() {
    let all = [
        spent("w", true, "claude-code", Some(100)),
        spent("w", false, "claude-code", None),
        spent("w", false, "claude-code", Some(50)),
    ];
    let got = fold("w", &all, &[]);
    assert!(got.at_least);
    assert_eq!(got.total, 150);
    let only = fold("w", &[spent("w", false, "claude-code", None)], &[]);
    assert_eq!(only.agents.tokens, None);
    assert_eq!(only.engines[0].tokens, None);
    assert_eq!(only.total, 0);
    assert!(only.at_least);
}

#[test]
fn wtk1_an_ended_agent_still_counts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ended.jsonl");
    let line = json!({"type":"assistant","timestamp":"2027-01-01T00:00:00Z",
        "message":{"id":"m1","usage":{"input_tokens":7,"output_tokens":3}}});
    std::fs::write(&path, format!("{line}\n")).unwrap();
    let replies = read_replies(&std::fs::read(&path).unwrap());
    let got = fold(
        "w",
        &[Spent {
            workstream: "w".into(),
            door: false,
            engine: "claude-code".into(),
            replies: Some(replies),
        }],
        &[],
    );
    assert_eq!(got.agents.tokens, Some(10));
    assert_eq!(got.total, 10);
}

#[test]
fn wtk2_cache_reads_are_left_out_of_the_total() {
    let line = json!({"type":"assistant","message":{"id":"m","usage":{
        "input_tokens":10_000,"output_tokens":2_000,
        "cache_creation_input_tokens":5_000,"cache_read_input_tokens":300_000}}});
    let again = json!({"type":"assistant","message":{"id":"m","usage":{
        "input_tokens":10_000,"output_tokens":2_000,
        "cache_creation_input_tokens":5_000,"cache_read_input_tokens":300_000}}});
    let replies = read_replies(format!("{line}\n{again}\nnot json\n").as_bytes());
    assert_eq!(replies.iter().map(|r| r.tokens).sum::<u64>(), 17_000);
}

#[test]
fn wtk3_a_share_is_tokens_over_the_tokens_per_percent_of_its_window() {
    let all = [
        spent("w", false, "claude-code", Some(200_000)),
        spent("other", false, "claude-code", Some(1_800_000)),
    ];
    let got = fold("w", &all, &[facts("claude-code", vec![week(60)])]);
    let entry = &got.engines[0];
    assert_eq!(entry.engine, "claude-code");
    assert_eq!(entry.limits[0].label, "This week");
    assert_eq!(entry.limits[0].share, Some(4));
}

#[test]
fn wtk3_two_engines_give_two_shares_and_no_sum() {
    let all = [
        spent("w", false, "claude-code", Some(100_000)),
        spent("w", false, "codex", Some(300_000)),
        spent("other", false, "codex", Some(100_000)),
    ];
    let got = fold(
        "w",
        &all,
        &[
            facts("claude-code", vec![week(90)]),
            facts("codex", vec![week(60)]),
        ],
    );
    assert_eq!(got.engines.len(), 2);
    assert_eq!(got.engines[0].limits[0].share, Some(10));
    assert_eq!(got.engines[1].limits[0].share, Some(30));
    assert_eq!(got.total, 400_000);
}

#[test]
fn wtk3_an_unknown_limit_or_a_free_engine_has_no_share() {
    let all = [spent("w", false, "claude-code", Some(100))];
    let unread = EngineLimit {
        known: false,
        ..week(60)
    };
    let mut failed = facts("claude-code", vec![week(60)]);
    failed.failed = true;
    let mut free = facts("claude-code", vec![week(60)]);
    free.free = true;
    for facts in [
        facts("claude-code", vec![unread]),
        facts("claude-code", vec![week(0)]),
        failed,
        free,
    ] {
        let got = fold("w", &all, &[facts]);
        assert_eq!(got.engines[0].tokens, Some(100));
        assert!(got.engines[0].limits.iter().all(|l| l.share.is_none()));
    }
}

#[test]
fn wtk3_nothing_used_gives_no_share() {
    let old = Spent {
        replies: Some(vec![Reply {
            at: NOW - 30 * 86_400,
            tokens: 500,
        }]),
        ..spent("w", false, "claude-code", None)
    };
    let got = fold("w", &[old], &[facts("claude-code", vec![week(60)])]);
    assert_eq!(got.engines[0].limits[0].share, None);
    let got = fold(
        "w",
        &[spent("w", false, "claude-code", Some(5))],
        &[facts("claude-code", vec![week(100)])],
    );
    assert_eq!(got.engines[0].limits[0].share, None);
}
