//! AY17: every id `agy models` prints is offered and spawns, Claude ids included.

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
