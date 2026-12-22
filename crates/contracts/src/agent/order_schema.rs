use super::{ASK_CAP, Order, TITLE_CAP};
use schemars::JsonSchema;

pub fn spawn_order_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    order_property::<Option<Order>>(
        generator,
        "O2: replaces `prompt` for a user's spawn; an Agent's spawn gives both, and `prompt` alone is\n`INVALID_PARAMS` (O8).",
    )
}

pub fn workstream_order_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    order_property::<Option<Order>>(generator, "O3: the Door's order.")
}

pub fn handoff_order_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    order_property::<Order>(
        generator,
        "The settled Work order: title, ask, done, limits.",
    )
}

pub fn set_order_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    order_property::<Order>(
        generator,
        "O4: the Order that replaces the Agent's or Door's.",
    )
}

fn order_property<T: JsonSchema>(
    generator: &mut schemars::SchemaGenerator,
    lead: &str,
) -> schemars::Schema {
    let mut schema = generator.subschema_for::<T>();
    schema.insert(
        "description".into(),
        format!("{lead} A Work order's `ask` should be one short line: over {ASK_CAP} characters it is shown cut, and the whole text is kept; its `title` is at most {TITLE_CAP} words, and a longer one is cut to its first {TITLE_CAP} words.").into(),
    );
    schema
}
