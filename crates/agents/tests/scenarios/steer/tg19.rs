use super::*;

#[tokio::test]
async fn tg19_a_taken_prompt_is_not_refused_when_its_touch_cannot_be_saved() {
    let (f, id) = idle(Duration::from_secs(30)).await;
    let dir = tempfile::tempdir().unwrap();
    let ctx = Ctx {
        touches: Arc::new(provenance::Touches::open(dir.path()).unwrap()),
        ..f.ctx()
    };
    storage::connect(dir.path())
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER full BEFORE INSERT ON touches
             BEGIN SELECT RAISE(FAIL, 'database or disk is full'); END",
        )
        .unwrap();
    let call = {
        let f = Arc::clone(&f);
        let params = json!({"id": id, "text": "go on"});
        tokio::spawn(async move { f.agents.call(&ctx, "agent.prompt", params).await })
    };
    until_typed(&f, paste("go on").len()).await;
    signal(&f, &id, "UserPromptSubmit").await;
    call.await.unwrap().unwrap();
}
