use super::*;

#[tokio::test]
async fn ax11690b_report_help_states_each_cap() {
    let dir = tempfile::tempdir().unwrap();
    let text = out(&on(&dir.path().join("none"))
        .rup(&["help", "message", "report"])
        .await);
    let schema = schemars::schema_for!(contracts::message::ReportParams);
    let props = &schema.as_value()["properties"];
    let cap = |node: &Value| {
        node["maxLength"]
            .as_u64()
            .or_else(|| node["items"]["maxLength"].as_u64())
            .unwrap()
    };
    for (field, wanted) in [
        ("result", "at most"),
        ("next", "at most"),
        ("caveats", "each at most"),
    ] {
        let line = text
            .lines()
            .skip_while(|l| !l.starts_with("Arguments:"))
            .collect::<Vec<_>>()
            .windows(2)
            .find(|w| w[0].trim_end().ends_with(&format!("<{field}>")))
            .unwrap_or_else(|| panic!("{field} in {text}"))[1];
        let line_cap = format!("{wanted} {} bytes", cap(&props[field]));
        assert!(line.contains(&line_cap), "{field}: {line}");
    }
}

#[tokio::test]
async fn ax11690b_every_text_argument_help_states_its_cap() {
    let dir = tempfile::tempdir().unwrap();
    let run = on(&dir.path().join("none"));
    let socket = dir.path().join("door.sock");
    let _requests = stand_in(&socket, true, Vec::new(), &[]);
    let mut checked = 0;
    for (name, schema) in mcp_tools(&socket).await {
        let Some((noun, verb)) = name.split_once('_') else {
            continue;
        };
        let verb = verb.replace('_', "-");
        let help = run.rup(&["help", noun, &verb]).await;
        if code(&help) != 0 {
            continue;
        }
        let text = out(&help);
        for (field, node) in schema["properties"].as_object().into_iter().flatten() {
            let cap = node["maxLength"]
                .as_u64()
                .or_else(|| node["items"]["maxLength"].as_u64());
            if let Some(cap) = cap {
                checked += 1;
                assert!(
                    text.contains(&format!("at most {cap} bytes")),
                    "{name}.{field} cap {cap} missing from help"
                );
            }
        }
    }
    assert!(checked > 0);
}
