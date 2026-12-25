use super::*;

async fn archived(w: &World) -> Vec<Value> {
    call(w, "pad.archived", Value::Null)
        .await
        .as_array()
        .unwrap()
        .clone()
}

fn row<'a>(rows: &'a [Value], name: &str) -> &'a Value {
    rows.iter().find(|r| r["name"] == name).unwrap()
}

#[tokio::test]
async fn pa30_an_agents_deleted_pad_restores_for_the_user() {
    let w = world().await;
    let home = call(&w, "rail.createWorkstream", json!({"name":"maker"})).await;
    identify(&w, home["id"].as_str().unwrap()).await;
    let pad = call(&w, "pad.create", json!({"name":"owned","text":"mine"})).await;
    call(
        &w,
        "pad.delete",
        json!({"name":"owned","operation":"by-agent"}),
    )
    .await;
    let id = deletion_id(&archived(&w).await[0]);
    user(&w).await;
    let restored = call(&w, "pad.restore", id).await;
    assert_eq!(restored["pad"], pad);
    assert_eq!(restored["restored"], true);
    assert_eq!(call(&w, "pad.read", json!({"name":"owned"})).await, pad);
    assert_eq!(archived(&w).await, Vec::<Value>::new());
}

#[tokio::test]
async fn pa30_a_pad_of_a_removed_workstream_restores_alone() {
    let w = world().await;
    let home = call(&w, "rail.createWorkstream", json!({"name":"Doomed"})).await;
    for name in ["one", "two"] {
        call(&w, "pad.create", json!({"name":name,"text":name})).await;
        call(&w, "pad.move", json!({"name":name,"home":home["id"]})).await;
    }
    let removed = call(
        &w,
        "rail.remove",
        json!({"id":home["id"],"operation":"remove-doomed"}),
    )
    .await;
    let rows = archived(&w).await;
    assert_eq!(rows.len(), 2);
    assert_eq!(row(&rows, "one")["home_name"], "Doomed");
    assert_eq!(row(&rows, "one")["home"], home["id"]);
    let restored = call(&w, "pad.restore", deletion_id(row(&rows, "one"))).await;
    assert_eq!(restored["pad"]["home"], Value::Null);
    assert_eq!(restored["pad"]["name"], "one");
    let listed = call(&w, "pad.list", Value::Null).await;
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(archived(&w).await.len(), 1);

    call(&w, "rail.restore", removed["deletion"].clone()).await;
    let listed = call(&w, "pad.list", Value::Null).await;
    assert_eq!(listed.as_array().unwrap().len(), 2);
    for pad in listed.as_array().unwrap() {
        assert_eq!(pad["home"], home["id"]);
    }
    assert_eq!(archived(&w).await, Vec::<Value>::new());
}

#[tokio::test]
async fn pa30_a_pad_deleted_by_an_older_build_restores() {
    for operation_null in [false, true] {
        let w = world().await;
        let (pad, receipt) = deleted(&w, "old").await;
        {
            let db = rusqlite::Connection::open(w._dir.path().join("project.db")).unwrap();
            db.execute(
                "UPDATE pad_deletions SET operation=?1, request=?2",
                rusqlite::params![
                    "legacy-key",
                    if operation_null {
                        json!({"name":"old","operation":null}).to_string()
                    } else {
                        receipt.to_string()
                    }
                ],
            )
            .unwrap();
        }
        let rows = archived(&w).await;
        assert_eq!(rows[0]["operation"], "legacy-key");
        let restored = call(&w, "pad.restore", deletion_id(&rows[0])).await;
        assert_eq!(restored["pad"], pad);
        assert_eq!(archived(&w).await, Vec::<Value>::new());
    }
}

#[tokio::test]
async fn pa30_a_pad_whose_home_is_gone_restores_in_the_project() {
    let w = world().await;
    let home = call(&w, "rail.createWorkstream", json!({"name":"Home"})).await;
    call(&w, "pad.create", json!({"name":"notes"})).await;
    call(&w, "pad.move", json!({"name":"notes","home":home["id"]})).await;
    let receipt = call(
        &w,
        "pad.delete",
        json!({"name":"notes","operation":"missing-home"}),
    )
    .await;
    call(&w, "rail.remove", json!({"id":home["id"]})).await;
    let rows = archived(&w).await;
    assert_eq!(rows[0]["home"], home["id"]);
    assert_eq!(rows[0]["home_name"], "Home");
    let restored = call(&w, "pad.restore", deletion_id(&receipt)).await;
    assert_eq!(restored["pad"]["home"], Value::Null);
    assert_eq!(restored["restored"], true);
    assert_eq!(
        call(&w, "pad.read", json!({"name":"notes"})).await["home"],
        Value::Null
    );
}

#[tokio::test]
async fn pa30_a_taken_name_fails_and_changes_nothing() {
    let w = world().await;
    let (_, receipt) = deleted(&w, "notes").await;
    let other = call(&w, "pad.create", json!({"name":"notes","text":"new"})).await;
    let error = w
        .client
        .request("pad.restore", deletion_id(&receipt))
        .await
        .unwrap_err();
    assert_eq!(error.code, rpc::code::CONFLICT);
    assert_eq!(
        serde_json::to_value(error.data).unwrap()["kind"],
        "undo-pad-name"
    );
    assert_eq!(call(&w, "pad.read", json!({"name":"notes"})).await, other);
    assert_eq!(archived(&w).await.len(), 1);
    assert_eq!(
        call(&w, "pad.getDeletion", json!({"operation":"delete-notes"})).await["restored"],
        false
    );
}
