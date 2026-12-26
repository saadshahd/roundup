use super::tests::Setup;
use super::*;
use crate::agy::launch::{Request, launch_with};
use rpc::code;

const CLAUDE_LISTING: &str = "Fetching available models...\ngemini-4-neon-high\tGemini 4 Neon (High)\nclaude-sonnet-5-5-medium\tClaude Sonnet 5.5 (Medium)\nclaude-opus-5-5-high\tClaude Opus 5.5 (High)\n";

#[test]
fn ay17_the_parser_keeps_claude_ids_beside_gemini_ones() {
    let ids: Vec<String> = models::parse(CLAUDE_LISTING)
        .unwrap()
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(
        ids,
        [
            "gemini-4-neon-high",
            "claude-sonnet-5-5-medium",
            "claude-opus-5-5-high"
        ]
    );
}

#[test]
fn ay17_a_listed_claude_id_spawns_with_that_model_on_the_argv() {
    models::TEST_READ.with(|read| *read.borrow_mut() = models::parse(CLAUDE_LISTING));
    let listed = crate::models::check_listed(Some("agy"), Some("claude-opus-5-5-high"), None);
    let unlisted = crate::models::check_listed(Some("agy"), Some("claude-opus-5-5-low"), None);
    let setup = Setup::new();
    let request = Request {
        model: Some("claude-opus-5-5-high"),
        effort: Some("high"),
        ..setup.request()
    };
    let (argv, _) = launch_with(setup.var(), &request).unwrap();
    models::TEST_READ.with(|read| *read.borrow_mut() = None);
    listed.unwrap();
    assert_eq!(argv[5..], ["--model", "claude-opus-5-5-high"]);
    let err = unlisted.unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(
        err.message.contains("claude-sonnet-5-5-medium"),
        "{}",
        err.message
    );
}

pub(super) fn list(ids: &[&str]) {
    let read = ids
        .iter()
        .map(|id| ((*id).to_owned(), (*id).to_owned()))
        .collect();
    models::TEST_READ.with(|cell| *cell.borrow_mut() = Some(read));
}

fn argv_for(model: &str, chosen: bool) -> Vec<String> {
    let setup = Setup::new();
    let request = Request {
        model: Some(model),
        chosen,
        ..setup.request()
    };
    launch_with(setup.var(), &request).unwrap().0
}

#[test]
fn ay21_an_unlisted_built_in_id_launches_without_model() {
    let argv = argv_for("gemini-4-hydrogen-high", false);
    assert!(!argv.iter().any(|arg| arg == "--model"), "{argv:?}");
}

#[test]
fn ay21_a_listed_id_launches_with_model_as_given() {
    list(&["gemini-4-hydrogen-high"]);
    let argv = argv_for("gemini-4-hydrogen-high", false);
    assert_eq!(argv[5..], ["--model", "gemini-4-hydrogen-high"]);
}

#[test]
fn ay21_a_tier_name_without_a_listed_id_launches_without_model() {
    list(&["gemini-4-neon-high"]);
    let argv = argv_for("sonnet", false);
    assert!(!argv.iter().any(|arg| arg == "--model"), "{argv:?}");
}

#[test]
fn ay21_a_user_chosen_built_in_id_still_launches_with_model() {
    let argv = argv_for("gemini-4-hydrogen-high", true);
    assert_eq!(argv[5..], ["--model", "gemini-4-hydrogen-high"]);
}

pub(super) fn list_every_tier_level() {
    list(&[
        "gemini-4-hydrogen-low",
        "gemini-4-hydrogen-medium",
        "gemini-4-hydrogen-high",
        "gemini-4-neon-xhigh",
        "gemini-4-neon-high",
    ]);
}

#[test]
fn ay5_a_listed_model_id_passes_through_as_given() {
    let setup = Setup::new();
    let request = Request {
        model: Some("gemini-4-neon-low"),
        effort: Some("high"),
        ..setup.request()
    };
    let (argv, _) = launch_with(setup.var(), &request).unwrap();
    assert_eq!(argv[5..], ["--model", "gemini-4-neon-low"]);
}

#[test]
fn ay24_haiku_starts_the_newest_listed_hydrogen_low() {
    list(&["gemini-4-hydrogen-low", "gemini-4-neon-low"]);
    let argv = argv_for("haiku", false);
    assert_eq!(argv[5..], ["--model", "gemini-4-hydrogen-low"]);
}

#[test]
fn ay24_no_listed_id_at_the_level_is_no_match() {
    list(&["gemini-4-hydrogen-low", "gemini-4-neon-high"]);
    let argv = argv_for("sonnet", true);
    assert!(!argv.iter().any(|arg| arg == "--model"), "{argv:?}");
}

#[test]
fn ay24_the_greatest_version_wins() {
    list(&[
        "gemini-4-hydrogen-low",
        "gemini-10-hydrogen-low",
        "gemini-4.2-hydrogen-low",
    ]);
    let argv = argv_for("haiku", false);
    assert_eq!(argv[5..], ["--model", "gemini-10-hydrogen-low"]);
}

#[test]
fn ay24_haiku_follows_a_resolved_effort() {
    list(&["gemini-4-hydrogen-low", "gemini-4-hydrogen-high"]);
    let setup = Setup::new();
    let request = Request {
        model: Some("haiku"),
        effort: Some("high"),
        ..setup.request()
    };
    let (argv, _) = launch_with(setup.var(), &request).unwrap();
    assert_eq!(argv[5..], ["--model", "gemini-4-hydrogen-high"]);
}

#[test]
fn ay24_gemini_3_8_flash_is_gone() {
    assert!(!models::is_tier("gemini-3.8-flash"));
    list(&["gemini-3.8-flash-low"]);
    assert!(crate::models::check_listed(Some("agy"), Some("gemini-3.8-flash-low"), None).is_ok());
    let err = crate::models::check_listed(Some("agy"), Some("haiku"), None).unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
}

#[test]
fn ay24_an_unmatched_tier_name_is_refused() {
    list(&["gemini-4-neon-high"]);
    let err = crate::models::check_listed(Some("agy"), Some("sonnet"), None).unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(err.message.contains("sonnet"), "{}", err.message);
    assert!(
        err.message.contains("gemini-4-neon-high"),
        "{}",
        err.message
    );
}

#[test]
fn ay24_an_unlisted_family_id_is_refused() {
    list(&["gemini-4-neon-high"]);
    let err =
        crate::models::check_listed(Some("agy"), Some("gemini-4-hydrogen-low"), None).unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
}

#[test]
fn ay24_a_listed_id_is_accepted_whatever_its_level() {
    list(&["gemini-4-hydrogen-xhigh", "gemini-4-neon-medium"]);
    assert!(
        crate::models::check_listed(Some("agy"), Some("gemini-4-hydrogen-xhigh"), None).is_ok()
    );
    assert!(crate::models::check_listed(Some("agy"), Some("opus"), None).is_ok());
}

#[test]
fn ay24_a_filled_in_unlisted_model_starts_without_model() {
    list(&["gemini-4-neon-high"]);
    let argv = argv_for("gemini-4-hydrogen-high", false);
    assert!(!argv.iter().any(|arg| arg == "--model"), "{argv:?}");
}

#[test]
fn ay24_with_no_read_ay15_and_ay21_hold() {
    assert!(crate::models::check_listed(Some("agy"), Some("sonnet"), None).is_ok());
    assert!(crate::models::check_listed(Some("agy"), Some("gemini-4-neon-xhigh"), None).is_ok());
    let argv = argv_for("sonnet", false);
    assert!(!argv.iter().any(|arg| arg == "--model"), "{argv:?}");
}
