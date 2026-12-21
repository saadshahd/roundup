use super::*;

#[test]
fn q6_pin() {
    assert_eq!(
        sha256_hex(asset("reduce.md").as_bytes()),
        "c0397f941ee2db71ab1ba870b6f53987e38f0b7b0cbfec23a780f5c393f3703f"
    );
}

#[test]
fn q6_brief() {
    let s = setup();
    for role in [Role::Agent, Role::Door] {
        let text = brief(&s, "7", role);
        assert!(text.contains(&asset("reduce.md")), "{role:?}");
        assert!(text.contains(
            "Run `reduce` on every Work order, Message to `you`, question to the user, Digest, Pad reply and Todo title"
        ));
    }
}

#[test]
fn q7_brief_names_each_view_and_its_place() {
    let s = setup();
    let text = brief(&s, "7", Role::Agent);
    for view in ["a table", "code-shape sketch", "`diff`"] {
        assert!(text.contains(view), "{view}");
    }
    assert!(text.contains("lives only in a Pad or a Todo's body, as depth"));
    assert!(text.contains("a table or code-shape sketch and gives that Pad's or Todo's link"));
    assert!(!brief(&s, "7", Role::Scout).contains("lives only in a Pad"));
}

#[test]
fn q7_brief_forbids_html() {
    let s = setup();
    let text = brief(&s, "7", Role::Agent);
    assert!(text.contains("Write no HTML file and never `open` one"));
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/reduce")
            .join(name),
    )
    .unwrap()
}

fn lines(name: &str) -> Vec<String> {
    fixture(name).lines().map(str::to_owned).collect()
}

fn missing_facts(name: &str, text: &str) -> Vec<String> {
    lines(&format!("{name}.facts"))
        .into_iter()
        .filter(|fact| !text.contains(fact.as_str()))
        .collect()
}

#[test]
fn q8_reduced_is_shorter() {
    assert!(
        fixture("door-question.reduced.md").chars().count()
            < fixture("door-question.md").chars().count()
    );
}

#[test]
fn q8_every_fact_survives() {
    assert!(missing_facts("door-question", &fixture("door-question.md")).is_empty());
    assert!(missing_facts("door-question", &fixture("door-question.reduced.md")).is_empty());
}

#[test]
fn q8_no_padding_phrase_survives() {
    let original = fixture("door-question.md");
    let reduced = fixture("door-question.reduced.md");
    let padding = lines("door-question.padding");
    assert_eq!(padding.len(), 4);
    for phrase in padding {
        assert!(original.contains(&phrase), "{phrase}");
        assert!(!reduced.contains(&phrase), "{phrase}");
    }
}

#[test]
fn q8_the_check_rejects_a_dropped_fact() {
    let dropped = fixture("door-question.reduced.md").replace("Friday 14 Nov", "");
    assert_eq!(missing_facts("door-question", &dropped), ["Friday 14 Nov"]);
}

#[test]
fn q9_door_guidance_names_the_four_paddings() {
    let s = setup();
    let text = brief(&s, "7", Role::Door);
    for rule in [
        "Open a question with the question.",
        "State a guess once, as a choice to confirm.",
        "Write a list as the choices and nothing around them; each choice may carry its sketch or rows.",
        "Leave out an acknowledgment such as \"On it.\", a connective such as \"Separately:\" and a list item that restates its question.",
    ] {
        assert!(text.contains(rule), "{rule}");
    }
}

#[test]
fn q9_ordinary_brief_has_no_door_guidance() {
    let s = setup();
    let text = brief(&s, "7", Role::Agent);
    assert!(!text.contains("Open a question with the question."));
    assert!(!text.contains("a connective such as"));
}

#[test]
fn m9_a_doors_brief_names_the_workstream_and_project_tools() {
    let s = setup();
    let door = brief(&s, "7", Role::Door);
    let agent = brief(&s, "8", Role::Agent);

    for needle in [
        "`rail_createWorkstream`",
        "`rail_startDoor`",
        "`project_open`",
        "`agent_stop`",
        "`agent_prompt`",
        "Reach",
    ] {
        assert!(door.contains(needle), "{needle}");
    }
    assert!(door.contains("never nested"));
    assert!(!agent.contains("You are this Workstream's coordinating Door"));
}

#[test]
fn q11_every_role_defaults_to_plain_in_settings() {
    for role in [Role::Door, Role::Scout, Role::Agent] {
        for resume in [None, Some("saved-conversation")] {
            let s = setup();
            let argv = s
                .launcher()
                .prepare(folders(&s.dir), "7", "1", &s.cwd, resume, role)
                .unwrap();
            let settings = read(Path::new(&argv[2]));
            assert_eq!(settings["outputStyle"], "hold:Plain", "{role:?} {resume:?}");
        }
    }
}

#[test]
fn q11_the_users_output_style_replaces_plain() {
    for local in [false, true] {
        let s = setup();
        std::fs::write(
            s.root.path().join("settings.json"),
            r#"{"outputStyle":"Learning"}"#,
        )
        .unwrap();
        if local {
            let project = s.dir.parent().unwrap().join(".claude");
            std::fs::create_dir_all(&project).unwrap();
            std::fs::write(
                project.join("settings.local.json"),
                r#"{"outputStyle":"Personal"}"#,
            )
            .unwrap();
        }
        for role in [Role::Door, Role::Scout, Role::Agent] {
            for resume in [None, Some("saved-conversation")] {
                let argv = s
                    .launcher()
                    .prepare(folders(&s.dir), "7", "1", &s.cwd, resume, role)
                    .unwrap();
                let settings = read(Path::new(&argv[2]));
                assert!(settings.get("outputStyle").is_none(), "{local}");
            }
        }
    }
}

#[test]
fn lc28_claude_code_takes_the_terminals_scheme_unless_the_user_sets_a_theme() {
    for theirs in [None, Some("dark")] {
        let s = setup();
        if let Some(theme) = theirs {
            std::fs::write(
                s.root.path().join("settings.json"),
                format!(r#"{{"theme":"{theme}"}}"#),
            )
            .unwrap();
        }
        for role in [Role::Door, Role::Scout, Role::Agent] {
            let argv = s
                .launcher()
                .prepare(folders(&s.dir), "7", "1", &s.cwd, None, role)
                .unwrap();
            let settings = read(Path::new(&argv[2]));
            match theirs {
                None => assert_eq!(settings["theme"], "auto", "{role:?}"),
                Some(_) => assert!(settings.get("theme").is_none(), "{role:?}"),
            }
        }
    }
}

#[test]
fn q11_the_brief_has_no_output_style_copy() {
    let s = setup();
    for role in [Role::Door, Role::Scout, Role::Agent] {
        let text = brief(&s, "7", role);
        assert!(!text.contains("hold:Plain"), "{role:?}");
        assert!(!text.contains(&asset("hold-plain.md")), "{role:?}");
        assert!(!text.contains("## Output style"), "{role:?}");
    }
}

#[test]
fn a3564c_each_brief_separates_peer_and_user_questions() {
    let s = setup();
    for role in [Role::Agent, Role::Door, Role::Scout] {
        let text = brief(&s, "7", role);
        for rule in [
            "ask the user with your own question tool",
            "Ask another Agent with `message_send` as a question",
            "names your question in `replyTo`",
            "Never answer another Agent's question or permission prompt, and never type into its Terminal",
        ] {
            assert!(text.contains(rule), "{role:?}: {rule}");
        }
        assert!(!text.contains(&["ask", "user"].join("_")), "{role:?}");
        assert!(!text.contains("decision_answer"), "{role:?}");
    }
}

#[test]
fn a5482a_each_brief_routes_user_questions_by_coordinator() {
    for role in [Role::Agent, Role::Door, Role::Scout] {
        for mcp in [true, false] {
            let s = setup();
            let pair = agents::claude_code::LaunchFacts {
                mcp_off: !mcp,
                ..Default::default()
            };
            s.launcher()
                .prepare_on(&agents::claude_code::Request {
                    folders: folders(&s.dir),
                    id: "7",
                    attempt: "1",
                    cwd: &s.cwd,
                    resume: None,
                    role,
                    facts: &pair,
                })
                .unwrap();
            let text = std::fs::read_to_string(s.dir.join("agents/7.brief.md")).unwrap();
            let send = if mcp {
                "message_send"
            } else {
                "rup message send"
            };
            assert!(
                text.contains(&format!(
                    "send it every question for the user with `{send}` as a question"
                )),
                "{role:?} {mcp}"
            );
            assert!(text.contains("including choices reserved to the user"));
            assert!(text.contains(
                "Never use your own question tool or send the user to your Terminal for a choice"
            ));
        }
    }
}

#[test]
fn a5482b_lead_brief_answers_or_asks_in_its_own_terminal() {
    let text = brief(&setup(), "7", Role::Door);
    assert!(text.contains("when the order supplies the answer or delegates the choice to you"));
    assert!(text.contains("Preserve explicit user limits"));
    assert!(text.contains("Treat a question in a child's Digest last text alike"));
    assert!(text.contains("before deciding from `[cut]`, read the whole final reply"));
}

#[test]
fn q5561_pad_guidance_reaches_each_writer() {
    for role in [Role::Agent, Role::Door] {
        for mcp in [true, false] {
            let s = setup();
            let pair = agents::claude_code::LaunchFacts {
                mcp_off: !mcp,
                ..Default::default()
            };
            s.launcher()
                .prepare_on(&agents::claude_code::Request {
                    folders: folders(&s.dir),
                    id: "7",
                    attempt: "1",
                    cwd: &s.cwd,
                    resume: None,
                    role,
                    facts: &pair,
                })
                .unwrap();
            let text = std::fs::read_to_string(s.dir.join("agents/7.brief.md")).unwrap();
            let rule = text
                .split("## Pads and Todos")
                .nth(1)
                .and_then(|rest| rest.split("\n## ").next())
                .unwrap_or_else(|| panic!("{role:?} {mcp}: no Pads and Todos section"));
            for instruction in [
                "only what the user needs to read",
                "verdict first in one line",
                "a table for five numbers or fewer",
                "a chart only for a trend or a comparison, its value axis from 0",
                "A comment is the verdict in its one line",
                "the same closing `For Agents` section",
                "paths, commands, ids, logs and raw evidence",
                "one final folded section named `For Agents`",
                "<details><summary>For Agents</summary>",
                "closing `</details>`, without `open`",
                "inside the same trailing section",
                "Facts the user needs to decide or act stay in the body",
                "make every sketch of structure or flow with the `structure:sketch` skill",
            ] {
                assert!(rule.contains(instruction), "{role:?} {mcp}: {instruction}");
            }
            for tool in [
                "pad_create",
                "pad_write",
                "pad_append",
                "pad_appendSection",
                "todo_create",
                "todo_update",
                "todo_comment",
            ] {
                let name = if mcp {
                    tool.to_owned()
                } else {
                    match tool {
                        "pad_appendSection" => "rup pad append-section".to_owned(),
                        _ => format!("rup {}", tool.replacen("_", " ", 1)),
                    }
                };
                assert!(rule.contains(&name), "{role:?} {mcp}: {name}");
            }
        }
    }
}

#[test]
fn u7416b_the_drawing_rule_is_absent_from_a_brief_without_pad_tools() {
    let s = setup();

    assert!(!brief(&s, "7", Role::Scout).contains("`excalidraw`"));
    assert!(brief(&s, "7", Role::Agent).contains("`structure:sketch`"));
}

#[test]
fn sks2_the_brief_sends_every_sketch_through_structure_sketch() {
    let s = setup();
    for role in [Role::Agent, Role::Door] {
        let text = brief(&s, "7", role);
        for clause in [
            "make every sketch of structure or flow with the `structure:sketch` skill and write the block it returns",
            "When one sentence makes the point the skill returns the sentence: write it as text",
            "lives only in a Pad or a Todo's body, as depth",
            "sketch through `structure:sketch`",
            "the block `structure:sketch` returned",
        ] {
            assert!(text.contains(clause), "{role:?}: {clause}");
        }
    }
}

#[test]
fn sks2_the_brief_no_longer_teaches_hand_written_mermaid() {
    let s = setup();
    for role in [Role::Agent, Role::Door] {
        let text = brief(&s, "7", role);
        let pads = text.split("## Pads and Todos").nth(1).unwrap();
        let pads = pads.split("\n## ").next().unwrap();
        for gone in [
            "write Mermaid flowchart or sequence source as the block's body",
            "write the skeleton form",
            "as a fenced `excalidraw` block",
            "draw a Mermaid diagram as Drawings says",
            "a `mermaid` block, an `excalidraw` block",
        ] {
            assert!(!text.contains(gone), "{role:?}: {gone}");
        }
        assert!(!pads.contains("a shape with a `label`"), "{role:?}");
    }
}

#[test]
fn sks2_the_brief_without_pad_tools_names_no_sketch_rule() {
    let s = setup();
    assert!(!brief(&s, "7", Role::Scout).contains("Drawings: make every sketch"));
}

#[test]
fn ty5_the_toy_rule_reaches_each_writer() {
    let s = setup();

    for role in [Role::Agent, Role::Door] {
        let text = brief(&s, "7", role);

        for part in [
            "fenced `toy` block",
            "`retry`, `limit` or `motion`",
            "easier felt than read",
            "current value and real samples, never a demo value",
            "`agent:` with your own name",
            "`@<name> set …` Message",
            "longer than any fence inside it",
            "`3 | 1..8`",
            "`motion` takes `duration` and `easing`",
            "never a formula or code",
            "change the setting or redraw the block with new values",
        ] {
            assert!(text.contains(part), "{role:?}: {part}");
        }
    }
}

#[test]
fn ty5_the_toy_rule_is_absent_from_a_brief_without_pad_tools() {
    let s = setup();

    assert!(!brief(&s, "7", Role::Scout).contains("`toy`"));
    assert!(brief(&s, "7", Role::Agent).contains("`toy`"));
}

#[test]
fn q12_door_brief_says_a_message_stands_on_its_own() {
    let s = setup();
    let door = brief(&s, "7", Role::Door);
    for part in [
        "stands on its own",
        "(a) each fact the user needs to follow it, and to answer it when it asks",
        "(b) each choice shown as what the user would see or get, a sketch, a wireframe or rows, never a bare title",
        "(c) plain words for each term the user has not used",
        "(d) what each answer starts",
        "it never carries a fact the user needs",
        "Give the link of a Pad or Todo you point to",
    ] {
        assert!(door.contains(part), "{part}");
        assert!(!brief(&s, "7", Role::Agent).contains(part), "{part}");
    }
    assert!(door.contains("where the user answers or acts, the message holding the same question"));
}

#[test]
fn al7_brief_says_to_copy_pad_and_todo_links() {
    let s = setup();
    for role in [Role::Agent, Role::Door] {
        let text = brief(&s, "7", role);
        assert!(
            text.contains(
                "give its clickable link in the same reply, copied from the reply's `link` and never made up"
            ),
            "{role:?}"
        );
    }
}

#[test]
fn pw6_brief_says_to_hand_a_walk_link() {
    let s = setup();
    for role in [Role::Agent, Role::Door] {
        let text = brief(&s, "7", role);
        assert!(
            text.contains("give the Pad's walk link instead"),
            "{role:?}"
        );
    }
}

#[test]
fn pl3_every_role_brief_asks_for_the_shelf_and_settings_links() {
    let s = setup();
    for role in [Role::Agent, Role::Door] {
        let text = brief(&s, "7", role);
        for token in [
            "roundup://shelf/<tab>?project=<key>",
            "roundup://settings/<page>?project=<key>#<control>",
            "you never change a setting",
        ] {
            assert!(text.contains(token), "{role:?}: {token}");
        }
    }
}

fn stand_alone(name: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/stand-alone")
            .join(name),
    )
    .unwrap()
}

fn stand_alone_cases() -> Vec<String> {
    (1..=5).map(|n| format!("case-{n}")).collect()
}

fn stand_alone_missing(case: &str, text: &str) -> Vec<String> {
    stand_alone(&format!("{case}.facts"))
        .lines()
        .filter(|fact| !text.contains(fact))
        .map(str::to_owned)
        .collect()
}

#[test]
fn q12_fixed_reply_holds_every_fact() {
    for case in stand_alone_cases() {
        let fixed = stand_alone(&format!("{case}.fixed.md"));
        assert!(stand_alone_missing(&case, &fixed).is_empty(), "{case}");
    }
}

#[test]
fn q12_original_shows_the_gap() {
    for case in stand_alone_cases() {
        let original = stand_alone(&format!("{case}.md"));
        assert!(!stand_alone_missing(&case, &original).is_empty(), "{case}");
    }
}

#[test]
fn q12_fixed_reply_links_each_pad_and_todo() {
    for case in stand_alone_cases() {
        for line in stand_alone(&format!("{case}.fixed.md")).lines() {
            if line.contains("Pad") || line.contains("Todo") {
                assert!(
                    line.contains("roundup://pad/") || line.contains("roundup://todo/"),
                    "{case}: {line}"
                );
            }
        }
    }
}

#[test]
fn q12_the_check_rejects_a_dropped_fact() {
    for case in stand_alone_cases() {
        let facts = stand_alone(&format!("{case}.facts"));
        let fact = facts.lines().next().unwrap();
        let dropped = stand_alone(&format!("{case}.fixed.md")).replace(fact, "");
        assert!(
            stand_alone_missing(&case, &dropped).contains(&fact.to_owned()),
            "{case}"
        );
    }
}

#[test]
fn pk7_the_brief_teaches_the_pick_block_to_each_pad_writer() {
    let s = setup();
    for role in [Role::Agent, Role::Door] {
        let text = brief(&s, "7", role);
        let line = text
            .lines()
            .find(|l| l.starts_with("Picks:"))
            .expect("the brief holds a picks line");
        for word in [
            "2 to 6 options",
            "`pick` block in a Pad and link that Pad",
            "`agent: <your own Rail name>`",
            "`--- <caption>`",
            "`@<name> picked <letter>: <words>`",
            "redraw the same block",
            "stays a plain question to the user",
        ] {
            assert!(line.contains(word), "{role:?}: {word}");
        }
        assert!(text.contains("`pick`, `toy` or `statechart` block lives only in a Pad"));
    }
    assert!(brief(&s, "7", Role::Door).contains("A choice of 2 to 6 options"));
}

#[test]
fn pk16_the_brief_tells_agents_to_read_picks_before_asking() {
    let s = setup();
    for role in [Role::Agent, Role::Door] {
        let text = brief(&s, "7", role);
        let line = text.lines().find(|l| l.starts_with("Picks:")).unwrap();
        assert!(
            line.contains("read its `picks` with `pad_read` and never ask a picked block again")
        );
    }
}

#[test]
fn pk7_the_picks_paragraph_is_absent_from_a_brief_without_pad_tools() {
    let s = setup();
    assert!(!brief(&s, "7", Role::Scout).contains("\nPicks:"));
}

#[test]
fn u365c_brief_says_how_to_write_links_and_files() {
    let s = setup();
    for role in [Role::Agent, Role::Door] {
        let text = brief(&s, "7", role);
        assert!(
            text.contains(
                "a Markdown link whose text names the object in words, its name as the reply gives it"
            ),
            "{role:?}"
        );
        assert!(
            text.contains("Name each file or picture by its absolute path, never by a bare file name or a path relative to the Worktree, and write each space in it as `\\ `"),
            "{role:?}"
        );
        assert!(text.contains("](roundup://agent/470?project="), "{role:?}");
    }
}
