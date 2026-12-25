use super::*;

fn skill_dirs(argv: &[String]) -> Vec<&str> {
    argv.windows(2)
        .filter(|pair| pair[0] == "--plugin-dir")
        .map(|pair| pair[1].as_str())
        .collect()
}

#[test]
fn lc33_agent_extras_lists_a_skill_claude_code_ships() {
    let s = setup();
    with_extras(&s);
    let listed = agents::claude_code::extras::available(
        &s.launcher().extras_sources(s.dir.parent().unwrap()),
    );
    assert!(listed.skills.iter().any(|skill| skill == "dataviz"));
    assert!(listed.skills.windows(2).all(|pair| pair[0] <= pair[1]));
    assert_eq!(listed.skills.iter().filter(|s| *s == "dataviz").count(), 1);
}

#[test]
fn lc33_a_skill_claude_code_ships_joins_the_start_and_adds_nothing() {
    let s = setup();
    with_extras(&s);
    let bare = s
        .prepare_lean("7", Role::Agent, &lean_pair(false, Extras::default()), None)
        .unwrap();
    let extras = Extras {
        skills: vec!["dataviz".into(), "loop".into()],
        ..Extras::default()
    };
    let argv = s
        .prepare_lean("7", Role::Agent, &lean_pair(false, extras), None)
        .unwrap();
    assert_eq!(skill_dirs(&argv), skill_dirs(&bare));
    assert_eq!(argv.len(), bare.len());

    let extras = Extras {
        skills: vec!["dataviz".into(), "ghostskill".into()],
        ..Extras::default()
    };
    let err = s
        .prepare_lean("7", Role::Agent, &lean_pair(false, extras), None)
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(err.message.contains("skill ghostskill"), "{}", err.message);
    assert!(!err.message.contains("skill dataviz"), "{}", err.message);
}

#[test]
fn lc33_a_skill_folder_shadows_a_skill_claude_code_ships() {
    let s = setup();
    with_extras(&s);
    let folder = s.dir.parent().unwrap().join(".claude/skills/dataviz");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("SKILL.md"), "---\nname: dataviz\n---\n").unwrap();
    let extras = Extras {
        skills: vec!["dataviz".into()],
        ..Extras::default()
    };
    let argv = s
        .prepare_lean("7", Role::Agent, &lean_pair(false, extras), None)
        .unwrap();
    assert!(!skill_dirs(&argv).is_empty());
}

#[test]
fn lc33_an_unknown_skill_still_fails_the_start_and_is_named() {
    let s = setup();
    with_extras(&s);
    let extras = Extras {
        skills: vec!["nosuchskill".into()],
        ..Extras::default()
    };
    let err = s
        .prepare_lean("7", Role::Agent, &lean_pair(false, extras), None)
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(err.message.contains("skill nosuchskill"), "{}", err.message);
}
