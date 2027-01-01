use super::launch::CLI_FALLBACK;

#[test]
fn ax11230e_the_agy_door_instructions_name_ask_question() {
    assert!(CLI_FALLBACK.contains("`ask_question`"));
}

#[test]
fn ay29_the_brief_names_ask_question_beside_a_linked_pad() {
    assert!(super::launch::ASK_NOTE.contains("`ask_question`"));
    assert!(super::launch::ASK_NOTE.contains("Pad"));
}
