use super::*;

const TEXT: &str = "## Colors\n\n````pick\nagent: a\n--- Red\n--- Blue\n````\n\n## Sizes\n\n````pick\nagent: a\n--- Small\n--- Large\n````\n";
const FIRST: &str = "pick 1 under “Colors”";
const SECOND: &str = "pick 2 under “Sizes”";

async fn pick(rig: &Rig, block: &str, letter: &str) -> Value {
    rig.ok(
        &Actor::user(),
        "pad.pick",
        json!({"name": "notes", "block": block, "letter": letter, "body": "picked"}),
    )
    .await
}

async fn read(rig: &Rig) -> Value {
    rig.ok(&Actor::user(), "pad.read", json!({"name": "notes"}))
        .await
}

#[tokio::test]
async fn pk14_a_pick_is_recorded_and_the_text_and_revision_stay() {
    let rig = Rig::new();
    rig.create("notes", TEXT).await;
    let before = read(&rig).await;
    let picked = pick(&rig, FIRST, "B").await;
    let after = read(&rig).await;
    assert_eq!(picked["pad"]["picks"], after["picks"]);
    let record = &after["picks"][0];
    assert_eq!(record["block"], FIRST);
    assert_eq!(record["letter"], "B");
    assert_eq!(record["caption"], "Blue");
    assert_eq!(record["who"]["kind"], "user");
    assert_eq!(after["text"], before["text"]);
    assert_eq!(after["revision"], before["revision"]);
}

#[tokio::test]
async fn pk14_a_write_that_keeps_a_block_keeps_its_pick_and_one_that_changes_it_drops_it() {
    let rig = Rig::new();
    rig.create("notes", TEXT).await;
    pick(&rig, FIRST, "A").await;
    pick(&rig, SECOND, "B").await;
    let redrawn = TEXT.replace("--- Large", "--- Huge");
    rig.ok(
        &Actor::user(),
        "pad.write",
        json!({"name": "notes", "text": redrawn}),
    )
    .await;
    let after = read(&rig).await;
    let picks = after["picks"].as_array().unwrap();
    assert_eq!(picks.len(), 1);
    assert_eq!(picks[0]["block"], FIRST);
}

#[tokio::test]
async fn pk14_the_need_stays_until_the_last_pick_block_holds_a_pick() {
    let rig = Rig::new();
    rig.create("notes", TEXT).await;
    rig.ok(
        &agent("a"),
        "pad.need",
        json!({"name": "notes", "kind": "pick", "why": "choose"}),
    )
    .await;
    let first = pick(&rig, FIRST, "A").await;
    assert_eq!(first["pad"]["need"]["why"], "1 pick waits");
    let last = pick(&rig, SECOND, "A").await;
    assert!(last["pad"]["need"].is_null());
    let redrawn = TEXT.replace("--- Large", "--- Huge");
    let back = rig
        .ok(
            &Actor::user(),
            "pad.write",
            json!({"name": "notes", "text": redrawn}),
        )
        .await;
    assert_eq!(back["need"]["kind"], "pick");
    assert_eq!(back["need"]["why"], "1 pick waits");
}

#[tokio::test]
async fn pk16_a_pad_with_no_picks_reads_an_empty_list() {
    let rig = Rig::new();
    rig.create("notes", TEXT).await;
    assert_eq!(read(&rig).await["picks"], json!([]));
}

#[tokio::test]
async fn pk16_pad_read_returns_each_recorded_pick() {
    let rig = Rig::new();
    rig.create("notes", TEXT).await;
    pick(&rig, FIRST, "B").await;
    pick(&rig, SECOND, "A").await;
    let picks = read(&rig).await["picks"].clone();
    let picks = picks.as_array().unwrap();
    assert_eq!(picks.len(), 2);
    assert!(
        picks
            .iter()
            .any(|p| p["block"] == SECOND && p["letter"] == "A" && p["caption"] == "Small")
    );
    assert!(
        picks
            .iter()
            .all(|p| p["who"]["kind"] == "user" && !p["at"].is_null())
    );
}

#[tokio::test]
async fn pk18_a_missing_block_and_a_missing_agent_read_differently() {
    let rig = Rig::new();
    rig.create("notes", TEXT).await;
    let err = rig
        .fail(
            &Actor::user(),
            "pad.pick",
            json!({"name": "notes", "block": "pick 9", "letter": "A", "body": "picked"}),
        )
        .await;
    assert!(err.message.contains("holds no pick block named “pick 9”"));
    assert!(err.message.contains(FIRST) && err.message.contains(SECOND));
    assert!(!err.message.starts_with("not found: "));
}
