#![allow(clippy::unwrap_used)]

use contracts::methods::metadata;

#[test]
fn ax11771a_the_interrupt_tool_description_warns_the_vendor_shows_it_as_the_users() {
    let description = metadata()
        .into_iter()
        .find(|method| method.name == "agent.interrupt")
        .unwrap()
        .description;
    assert!(
        description.contains("shows the Escape as the user's"),
        "{description}"
    );
    assert!(description.contains("go-ahead"), "{description}");
}
