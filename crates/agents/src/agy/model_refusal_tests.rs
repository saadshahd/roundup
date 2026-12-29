use super::tests::Setup;
use super::*;
use crate::agy::launch::{Request, launch_with};

#[test]
fn ay31_a_slow_models_read_within_thirty_seconds_replaces_the_kept_list() {
    let mut offer = crate::model_listing::Offer::default();
    let kept = vec![("gemini-4-hydrogen-medium".to_owned(), "H".to_owned())];
    let fresh = vec![("gemini-4-helium-medium".to_owned(), "He".to_owned())];
    offer.record(Ok(kept.clone()));
    offer.record(Err("it did not answer".to_owned()));
    assert_eq!(offer.good, Some(kept));
    assert!(crate::model_listing::BOUND >= std::time::Duration::from_secs(25));
    offer.record(Ok(fresh.clone()));
    assert_eq!(offer.good, Some(fresh));
}

#[test]
fn ay31_a_not_recognized_screen_drops_the_id_and_starts_a_read() {
    let lines = vec![
        "warning".to_owned(),
        "model gemini-4-hydrogen-medium is not recognized as a known model or custom model in settings.".to_owned(),
    ];
    assert_eq!(
        models::refused_id(&lines).as_deref(),
        Some("gemini-4-hydrogen-medium")
    );
    assert_eq!(models::refused_id(&["all well".to_owned()]), None);
    super::model_ids_tests::list(&["gemini-4-hydrogen-medium", "gemini-4-neon-high"]);
    models::refuse("gemini-4-hydrogen-medium");
    let ids: Vec<String> = models::models().into_iter().map(|(id, _)| id).collect();
    models::TEST_READ.with(|read| *read.borrow_mut() = None);
    assert_eq!(ids, ["gemini-4-neon-high"]);
}

#[test]
fn ay31_a_dropped_id_launches_without_model_until_listed_again() {
    super::model_ids_tests::list(&["gemini-4-hydrogen-medium"]);
    models::refuse("gemini-4-hydrogen-medium");
    let setup = Setup::new();
    let request = Request {
        model: Some("sonnet"),
        effort: Some("medium"),
        ..setup.request()
    };
    let (argv, _) = launch_with(setup.var(), &request).unwrap();
    assert!(!argv.iter().any(|arg| arg == "--model"), "{argv:?}");
    let refused = crate::models::check_listed(Some("agy"), Some("gemini-4-hydrogen-medium"), None);
    super::model_ids_tests::list(&["gemini-4-hydrogen-medium"]);
    let again = crate::models::check_listed(Some("agy"), Some("gemini-4-hydrogen-medium"), None);
    let (argv, _) = launch_with(setup.var(), &request).unwrap();
    models::TEST_READ.with(|read| *read.borrow_mut() = None);
    assert_eq!(refused.unwrap_err().code, rpc::code::INVALID_PARAMS);
    again.unwrap();
    assert_eq!(argv[5..], ["--model", "gemini-4-hydrogen-medium"]);
}
