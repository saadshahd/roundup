use super::ay19_tests::{Typist, idle_agy, note};
use super::*;
use contracts::agent::Channel;
use contracts::message::{StopHandoverParams, TranscriptEnd};
use serde_json::json;
use std::io::Write;

async fn mid_turn() -> (
    Messages,
    Arc<crate::inbox::tests::BatchRail>,
    Arc<Typist>,
    Ctx,
) {
    let (messages, rail, typist, ctx) = idle_agy(Channel::Up).await;
    set_kind(&rail, Kind::Working);
    (messages, rail, typist, ctx)
}

fn set_kind(rail: &crate::inbox::tests::BatchRail, kind: Kind) {
    let mut nodes = lock(&rail.nodes);
    let door = nodes[0].door_mut().unwrap();
    let status = door.status.as_mut().unwrap();
    status.kind = kind;
    door.status_revision = door.status_revision.as_ref().and_then(|at| at.next());
}

async fn stop(messages: &Messages, turn: &str, continued: bool) -> Value {
    let last = lock(&messages.inner.store)
        .handed_to("agy-1")
        .unwrap()
        .into_iter()
        .map(|handed| handed.asked_at + 1)
        .max();
    let asked_at = last.unwrap_or_default().max((messages.inner.clock)());
    ask(messages, turn, continued, asked_at, false).await
}

async fn pass_the_grace() {
    let grace = std::time::Duration::from_millis(failure::RECEIPT_GRACE_MS.unsigned_abs());
    tokio::time::advance(grace).await;
}

async fn give_up(messages: &Messages, turn: &str) {
    let asked_at = lock(&messages.inner.store).handed_to("agy-1").unwrap()[0].asked_at;
    ask(messages, turn, false, asked_at, true).await;
}

async fn ask(
    messages: &Messages,
    turn: &str,
    continued: bool,
    asked_at: i64,
    gave_up: bool,
) -> Value {
    let ctx = Ctx {
        actor: Actor {
            kind: ActorKind::Agent,
            id: "agy-1".into(),
            parent: None,
        },
        bus: Bus::new(),
        touches: Arc::new(provenance::Touches::in_memory().unwrap()),
    };
    let path = transcript(messages);
    let bytes = i64::try_from(std::fs::metadata(&path).unwrap().len()).unwrap();
    let path = path.to_str().unwrap().to_owned();
    let params = StopHandoverParams {
        id: "agy-1".into(),
        attempt: contracts::agent::Ordinal::first(),
        payload: json!({
            "hook_event_name": "Stop",
            "turn_id": turn,
            "stop_hook_active": continued,
        }),
        asked_at,
        gave_up,
        transcript: Some(TranscriptEnd { path, bytes }),
    };
    messages.stop_handover(&ctx, params).await.unwrap().answer
}

fn transcript(messages: &Messages) -> std::path::PathBuf {
    let db = lock(&messages.inner.store).db.path().unwrap().to_owned();
    let path = std::path::Path::new(&db).with_file_name("rollout.jsonl");
    if !path.exists() {
        std::fs::write(&path, format!("{}\n", json!({"text": "[from you]\none"}))).unwrap();
    }
    path
}

fn write_down(messages: &Messages, text: &str) {
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(transcript(messages))
        .unwrap();
    let line = json!({"payload": {"content": [{"text": text}]}});
    writeln!(file, "{line}").unwrap();
}

fn next_attempt(rail: &crate::inbox::tests::BatchRail) {
    let mut nodes = lock(&rail.nodes);
    let door = nodes[0].door_mut().unwrap();
    door.attempt = door.attempt.as_ref().and_then(|at| at.next());
}

fn status(messages: &Messages, id: u32) -> (MessageStatus, Option<String>) {
    let got = lock(&messages.inner.store).get(id).unwrap().unwrap();
    let shown = failure::with_waiting(&messages.inner, got).unwrap();
    (shown.status, shown.waiting)
}

fn block(reason: &str) -> Value {
    json!({"decision": "block", "reason": reason})
}

#[tokio::test(start_paused = true)]
async fn ch2_a_stop_hands_every_queued_message_in_one_reason_or_lets_it_stop() {
    let (messages, _rail, typist, ctx) = mid_turn().await;
    assert_eq!(stop(&messages, "t1", false).await, json!({}));
    let one = messages.send(&ctx, note("one")).await.unwrap().id;
    let two = messages.send(&ctx, note("two")).await.unwrap().id;
    assert_eq!(
        stop(&messages, "t1", false).await,
        block("[from you]\none\n\n[from you]\ntwo")
    );
    assert!(lock(&typist.typed).is_empty());
    for id in [one, two] {
        assert_eq!(
            status(&messages, id),
            (MessageStatus::Pending, Some(handover::HANDED.to_owned()))
        );
    }
}

#[tokio::test(start_paused = true)]
async fn ch3_only_the_same_turn_continued_acknowledges_a_handover() {
    let (messages, _rail, _typist, ctx) = mid_turn().await;
    let one = messages.send(&ctx, note("one")).await.unwrap().id;
    stop(&messages, "t1", false).await;
    assert_eq!(stop(&messages, "t1", true).await, json!({}));
    assert_eq!(status(&messages, one), (MessageStatus::Delivered, None));

    let (messages, _rail, _typist, ctx) = mid_turn().await;
    messages.send(&ctx, note("one")).await.unwrap();
    stop(&messages, "t1", false).await;
    assert_eq!(
        stop(&messages, "t1", false).await,
        block("[from you, resent]\none")
    );

    let (messages, _rail, _typist, ctx) = mid_turn().await;
    let one = messages.send(&ctx, note("one")).await.unwrap().id;
    stop(&messages, "t1", false).await;
    assert_eq!(
        stop(&messages, "t2", false).await,
        block("[from you, resent]\none")
    );
    assert_eq!(stop(&messages, "t3", true).await, json!({}));
    assert_eq!(
        status(&messages, one),
        (
            MessageStatus::Pending,
            Some(failure::UNCONFIRMED.to_owned())
        )
    );
}

#[tokio::test(start_paused = true)]
async fn ch3_a_word_that_cannot_be_saved_never_gives_the_message_again() {
    let (messages, rail, typist, ctx) = mid_turn().await;
    let one = messages.send(&ctx, note("one")).await.unwrap().id;
    stop(&messages, "t1", false).await;
    let sql = |text: &str| lock(&messages.inner.store).db.execute_batch(text).unwrap();
    sql("CREATE TEMP TRIGGER full BEFORE UPDATE ON messages
         BEGIN SELECT RAISE(ABORT, 'disk is full'); END");
    assert_eq!(stop(&messages, "t1", true).await, json!({}));
    assert_eq!(stop(&messages, "t2", false).await, json!({}));
    set_kind(&rail, Kind::Idle);
    pass_the_grace().await;
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    assert!(lock(&typist.typed).is_empty());

    sql("DROP TRIGGER full");
    failure::sweep(&messages.inner).await;
    assert_eq!(status(&messages, one), (MessageStatus::Delivered, None));
}

#[tokio::test(start_paused = true)]
async fn ch4_typing_skips_a_handed_message_until_the_grace_ends() {
    let (messages, rail, typist, ctx) = mid_turn().await;
    let one = messages.send(&ctx, note("one")).await.unwrap().id;
    stop(&messages, "t1", false).await;
    set_kind(&rail, Kind::Idle);
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    assert!(lock(&typist.typed).is_empty());

    pass_the_grace().await;
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    assert_eq!(*lock(&typist.typed), ["[from you, resent]\none"]);
    assert_eq!(status(&messages, one).0, MessageStatus::Delivered);
}

#[tokio::test(start_paused = true)]
async fn ch3_the_engines_word_delivers_even_after_a_failed_retyping() {
    let (messages, rail, typist, ctx) = mid_turn().await;
    let one = messages.send(&ctx, note("one")).await.unwrap().id;
    stop(&messages, "t1", false).await;
    set_kind(&rail, Kind::Idle);
    pass_the_grace().await;
    typist.fail.store(true, std::sync::atomic::Ordering::SeqCst);
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    assert!(!lock(&messages.inner.store).in_flight(one).unwrap());

    assert_eq!(stop(&messages, "t1", true).await, json!({}));
    assert_eq!(status(&messages, one), (MessageStatus::Delivered, None));
}

#[tokio::test(start_paused = true)]
async fn ch8_a_restarted_daemon_knows_what_a_stop_handed_over() {
    let (messages, rail, typist, ctx) = mid_turn().await;
    let one = messages.send(&ctx, note("one")).await.unwrap().id;
    stop(&messages, "t1", false).await;
    drop(messages);

    let (messages, _ctx) = super::ay19_tests::open(&rail, &typist);
    set_kind(&rail, Kind::Idle);
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    assert!(lock(&typist.typed).is_empty());
    assert_eq!(
        status(&messages, one),
        (MessageStatus::Pending, Some(handover::HANDED.to_owned()))
    );
    assert_eq!(stop(&messages, "t1", true).await, json!({}));
    assert_eq!(status(&messages, one), (MessageStatus::Delivered, None));
}

#[tokio::test(start_paused = true)]
async fn ch8_a_handover_the_hook_never_printed_is_given_again_as_new() {
    let (messages, rail, typist, ctx) = mid_turn().await;
    let one = messages.send(&ctx, note("one")).await.unwrap().id;
    stop(&messages, "t1", false).await;
    drop(messages);

    let (messages, _ctx) = super::ay19_tests::open(&rail, &typist);
    give_up(&messages, "t1").await;
    set_kind(&rail, Kind::Idle);
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    assert_eq!(*lock(&typist.typed), ["[from you]\none"]);
    assert_eq!(status(&messages, one).0, MessageStatus::Delivered);
}

#[tokio::test(start_paused = true)]
async fn ch8_a_new_attempt_gets_only_what_the_ended_engine_did_not_take() {
    for (wrote, typed) in [
        ("<hook_prompt>[from you]\none</hook_prompt>", vec![]),
        ("[from you]\none more", vec!["[from you, resent]\none"]),
    ] {
        let (messages, rail, typist, ctx) = mid_turn().await;
        let id = messages.send(&ctx, note("one")).await.unwrap().id;
        stop(&messages, "t1", false).await;
        write_down(&messages, wrote);
        next_attempt(&rail);
        set_kind(&rail, Kind::Idle);
        let at = crate::delivery::binding(&lock(&rail.nodes)[0]);
        lock(&messages.inner.store)
            .release_restart("agy-1", "", at)
            .unwrap();
        crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
        assert_eq!(*lock(&typist.typed), typed);
        assert_eq!(status(&messages, id).0, MessageStatus::Delivered);
    }
}

#[tokio::test(start_paused = true)]
async fn ch8_a_stop_answered_after_its_hook_gave_up_hands_nothing_over() {
    let (messages, _rail, _typist, ctx) = mid_turn().await;
    let one = messages.send(&ctx, note("one")).await.unwrap().id;
    let typing = messages.inner.delivery.write().await;
    let told = ask(&messages, "t1", false, 5, true);
    tokio::time::timeout(std::time::Duration::from_secs(1), told)
        .await
        .expect("the hook's word waits for no typing");
    drop(typing);
    assert_eq!(ask(&messages, "t1", false, 5, false).await, json!({}));
    assert!(!lock(&messages.inner.store).in_flight(one).unwrap());
    assert_eq!(
        ask(&messages, "t1", false, 6, false).await,
        block("[from you]\none")
    );
}

#[tokio::test(start_paused = true)]
async fn ch8_a_handover_the_conversation_holds_is_never_given_again() {
    for next_stop in [true, false] {
        let (messages, rail, typist, ctx) = mid_turn().await;
        let one = messages.send(&ctx, note("one")).await.unwrap().id;
        stop(&messages, "t1", false).await;
        write_down(&messages, "<hook_prompt>[from you]\none</hook_prompt>");
        if next_stop {
            assert_eq!(stop(&messages, "t2", false).await, json!({}));
        } else {
            set_kind(&rail, Kind::Idle);
            pass_the_grace().await;
            crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
        }
        assert!(lock(&typist.typed).is_empty());
        assert_eq!(status(&messages, one), (MessageStatus::Delivered, None));
    }
}

#[tokio::test(start_paused = true)]
async fn tg20_a_typed_message_the_conversation_holds_is_never_typed_again() {
    for taken in [true, false] {
        let (messages, rail, typist, ctx) = idle_agy(Channel::Up).await;
        typist.late.store(true, std::sync::atomic::Ordering::SeqCst);
        transcript(&messages);
        let one = messages.send(&ctx, note("one")).await.unwrap().id;
        if taken {
            write_down(&messages, "[from you]\none");
        }

        next_attempt(&rail);
        crate::delivery::on_status(&messages.inner, "agy-1", "2", "1", Kind::Idle).await;
        crate::delivery::deliver_pending(&messages.inner, "agy-1").await;

        let typed = lock(&typist.typed).clone();
        if taken {
            assert_eq!(typed, ["[from you]\none"]);
            assert_eq!(status(&messages, one), (MessageStatus::Delivered, None));
        } else {
            assert_eq!(typed, ["[from you]\none", "[from you, resent]\none"]);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn tg20_a_prompt_typed_by_hand_is_looked_up_by_the_lead_in_too() {
    let lead_in = agents::claude_code::LEAD_IN;
    for (stored, inbox, taken) in [
        (format!("{lead_in}yes"), false, true),
        (format!("{lead_in}yes"), true, true),
        ("yes".to_owned(), false, false),
    ] {
        let (messages, rail, typist, _ctx) = idle_agy(Channel::Up).await;
        typist
            .inbox
            .store(inbox, std::sync::atomic::Ordering::SeqCst);
        transcript(&messages);
        let user = Actor::user();
        messages
            .record_typed_prompt(&user, "agy-1", "yes")
            .await
            .unwrap();
        write_down(&messages, &stored);
        let id = messages
            .hold_typed_prompt(&user, "agy-1", "yes")
            .await
            .unwrap();

        next_attempt(&rail);
        typist.late.store(true, std::sync::atomic::Ordering::SeqCst);
        crate::delivery::on_status(&messages.inner, "agy-1", "2", "1", Kind::Idle).await;
        crate::delivery::deliver_pending(&messages.inner, "agy-1").await;

        let typed = lock(&typist.typed).clone();
        if taken {
            assert!(typed.is_empty());
            assert_eq!(status(&messages, id), (MessageStatus::Delivered, None));
        } else {
            assert_eq!(typed, ["[from you, resent]\nyes"]);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn tg21_a_prompt_answered_yes_that_the_engine_never_wrote_down_is_given_again() {
    let again = "[from you, resent]\nyes";
    for (inbox, kept, ended, restarted, given) in [
        (false, None, false, false, vec![again]),
        (false, None, false, true, vec![again]),
        (true, None, false, false, vec!["yes"]),
        (
            false,
            Some("Follow this instruction: yes"),
            false,
            false,
            vec![],
        ),
        (
            false,
            Some("Follow this instruction: yes"),
            false,
            true,
            vec![],
        ),
        (false, None, true, false, vec![]),
    ] {
        let (messages, rail, typist, _ctx) = idle_agy(Channel::Up).await;
        typist
            .inbox
            .store(inbox, std::sync::atomic::Ordering::SeqCst);
        transcript(&messages);
        let user = Actor::user();
        for text in ["earlier", "yes"] {
            messages
                .record_typed_prompt(&user, "agy-1", text)
                .await
                .unwrap();
            messages.confirm_submitted("agy-1", text).await;
            messages.answer_typed_prompt(&user, "agy-1", text);
        }
        if !inbox {
            crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
        }
        if let Some(text) = kept {
            write_down(&messages, text);
        }
        if ended {
            stop(&messages, "t1", false).await;
        }
        if restarted {
            set_kind(&rail, Kind::Done);
            let terminal = lock(&rail.nodes)[0].door_mut().unwrap().terminal_id.take();
            messages.recover().await.unwrap();
            messages.confirm_submitted("agy-1", "yes").await;
            let waits = lock(&messages.inner.store)
                .list_pending_to("agy-1")
                .unwrap();
            assert_eq!(waits.len(), given.len());
            lock(&rail.nodes)[0].door_mut().unwrap().terminal_id = terminal;
        }

        next_attempt(&rail);
        crate::delivery::on_status(&messages.inner, "agy-1", "2", "1", Kind::Idle).await;
        crate::delivery::deliver_pending(&messages.inner, "agy-1").await;

        assert_eq!(*lock(&typist.typed), given);
    }
}

#[tokio::test(start_paused = true)]
async fn ch4_a_macs_sleep_ends_no_grace() {
    let (messages, rail, typist, ctx) = mid_turn().await;
    messages.send(&ctx, note("one")).await.unwrap();
    stop(&messages, "t1", false).await;
    set_kind(&rail, Kind::Idle);

    typist
        .now
        .fetch_add(8 * 3_600_000, std::sync::atomic::Ordering::SeqCst);
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    assert!(lock(&typist.typed).is_empty());
}
