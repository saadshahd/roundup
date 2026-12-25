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
