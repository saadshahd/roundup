use super::*;

fn with_plugin_skills(s: &Setup) {
    with_extras(s);
    let plugin = s.root.path().join("cache/zzplug");
    for skill in ["alpha", "beta"] {
        std::fs::create_dir_all(plugin.join("skills").join(skill)).unwrap();
    }
}

#[test]
fn lc32_agent_extras_lists_a_plugin_skill_by_its_qualified_name() {
    let s = setup();
    with_plugin_skills(&s);
    let listed = agents::claude_code::extras::available(
        &s.launcher().extras_sources(s.dir.parent().unwrap()),
    );
    for name in ["zzplug:alpha", "zzplug:beta", "zzskill"] {
        assert!(listed.skills.iter().any(|skill| skill == name), "{name}");
    }
}

#[test]
fn lc32_a_plugin_skill_joins_the_start_through_its_plugin() {
    let s = setup();
    with_plugin_skills(&s);
    for plugins in [vec![], vec!["zzplug".to_owned()]] {
        let extras = Extras {
            skills: vec!["zzplug:alpha".into(), "zzplug:beta".into()],
            plugins,
            ..Extras::default()
        };
        let argv = s
            .prepare_lean("7", Role::Agent, &lean_pair(false, extras), None)
            .unwrap();
        let dirs: Vec<&str> = argv
            .windows(2)
            .filter(|pair| pair[0] == "--plugin-dir")
            .map(|pair| pair[1].as_str())
            .collect();
        assert_eq!(
            dirs.iter()
                .filter(|dir| dir.ends_with("cache/zzplug"))
                .count(),
            1
        );
    }
}

#[test]
fn lc32_an_unknown_plugin_skill_fails_the_start_and_is_named() {
    let s = setup();
    with_plugin_skills(&s);
    let extras = Extras {
        skills: vec!["ghost:alpha".into(), "zzplug:nope".into(), "alpha".into()],
        ..Extras::default()
    };
    let err = s
        .prepare_lean("7", Role::Agent, &lean_pair(false, extras), None)
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    for named in ["skill ghost:alpha", "skill zzplug:nope", "skill alpha"] {
        assert!(err.message.contains(named), "{}", err.message);
    }
    assert!(!s.dir.join("agents/7.settings.json").exists());
}

fn with_manifest(s: &Setup, skills: serde_json::Value) {
    with_extras(s);
    let plugin = s.root.path().join("cache/zzplug");
    for folder in [
        "skills/group/deep",
        "skills/group/bare",
        "skills/group/other",
    ] {
        std::fs::create_dir_all(plugin.join(folder)).unwrap();
    }
    for folder in ["skills/group/deep", "skills/group/other"] {
        std::fs::write(plugin.join(folder).join("SKILL.md"), "---\n---\n").unwrap();
    }
    std::fs::create_dir_all(s.root.path().join("cache/outside")).unwrap();
    std::fs::write(s.root.path().join("cache/outside/SKILL.md"), "---\n---\n").unwrap();
    std::fs::create_dir_all(plugin.join(".claude-plugin")).unwrap();
    std::fs::write(
        plugin.join(".claude-plugin/plugin.json"),
        json!({ "skills": skills }).to_string(),
    )
    .unwrap();
}

#[test]
fn lc34_agent_extras_lists_a_skill_a_plugin_manifest_names() {
    let s = setup();
    with_manifest(&s, json!(["./skills/group/deep", "./skills/group/other"]));
    let listed = agents::claude_code::extras::available(
        &s.launcher().extras_sources(s.dir.parent().unwrap()),
    );
    let names: Vec<&str> = listed.skills.iter().map(String::as_str).collect();
    assert!(names.contains(&"zzplug:deep") && names.contains(&"zzplug:other"));
    assert!(names.windows(2).all(|pair| pair[0] <= pair[1]));
}

#[test]
fn lc34_a_manifest_listed_skill_joins_the_start_through_its_plugin() {
    let s = setup();
    with_manifest(&s, json!(["./skills/group/deep", "./skills/group/other"]));
    let extras = Extras {
        skills: vec!["zzplug:deep".into(), "zzplug:other".into()],
        ..Extras::default()
    };
    let argv = s
        .prepare_lean("7", Role::Agent, &lean_pair(false, extras), None)
        .unwrap();
    let dirs = argv
        .windows(2)
        .filter(|pair| pair[0] == "--plugin-dir" && pair[1].ends_with("cache/zzplug"))
        .count();
    assert_eq!(dirs, 1);
}

#[test]
fn lc34_a_manifest_path_outside_the_plugin_or_without_a_skill_yields_none() {
    let s = setup();
    with_manifest(
        &s,
        json!(["../outside", "./skills/group/bare", "./skills/missing"]),
    );
    let extras = Extras {
        skills: vec![
            "zzplug:outside".into(),
            "zzplug:bare".into(),
            "zzplug:missing".into(),
        ],
        ..Extras::default()
    };
    let err = s
        .prepare_lean("7", Role::Agent, &lean_pair(false, extras), None)
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    for named in [
        "skill zzplug:outside",
        "skill zzplug:bare",
        "skill zzplug:missing",
    ] {
        assert!(err.message.contains(named), "{}", err.message);
    }
    assert!(!s.dir.join("agents/7.settings.json").exists());

    for bad in [json!("./skills/group/deep"), json!(null)] {
        with_manifest(&s, bad);
        let listed = agents::claude_code::extras::available(
            &s.launcher().extras_sources(s.dir.parent().unwrap()),
        );
        assert!(!listed.skills.iter().any(|skill| skill == "zzplug:deep"));
    }
    std::fs::write(
        s.root
            .path()
            .join("cache/zzplug/.claude-plugin/plugin.json"),
        "{not json",
    )
    .unwrap();
    let listed = agents::claude_code::extras::available(
        &s.launcher().extras_sources(s.dir.parent().unwrap()),
    );
    assert!(listed.skills.iter().any(|skill| skill == "zzplug:group"));
}
