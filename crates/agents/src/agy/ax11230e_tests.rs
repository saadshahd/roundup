use super::launch::CLI_FALLBACK;

#[test]
fn ax11230e_the_agy_door_instructions_name_ask_question() {
    assert!(CLI_FALLBACK.contains("`ask_question`"));
}
