use super::*;

#[tokio::test]
async fn sb9_rup_board_library_lists_items() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let listed =
        json!({"items": [{"id": "forms-1", "name": "Button", "width": 90.0, "height": 36.0}]});
    let mut seen = stand_in(&socket, false, vec![("board.library", listed)], &[]);
    for (args, sent) in [
        (&["board", "library"][..], json!({})),
        (&["board", "library", "r1"][..], json!({"home": "r1"})),
    ] {
        let output = on(&socket).rup(args).await;
        assert_eq!(code(&output), 0, "{}", err(&output));
        assert_eq!(request_of(&mut seen, "board.library").await, sent);
        let text = out(&output);
        assert!(
            text.contains("forms-1") && text.contains("Button"),
            "{text}"
        );
    }
}
