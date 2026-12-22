use super::*;

pub(super) fn earlier_part(part: Part) -> Option<placement::AskPart> {
    let (project, destination) = match part.placement {
        Place::Routed {
            workstream,
            project,
        } => (project, Destination::Routed { workstream }),
        Place::New {
            title,
            workstream,
            project,
        } => (
            project,
            workstream.map_or(Destination::New { title }, |workstream| {
                Destination::Routed { workstream }
            }),
        ),
        Place::Unclear {
            question,
            candidates,
        } => (
            None,
            Destination::Unclear {
                question,
                candidates,
            },
        ),
        Place::Extension { .. } => return None,
    };
    Some(placement::AskPart {
        project,
        text: part.text,
        destination,
    })
}

pub(super) fn stored_part(part: placement::AskPart, fixed: Option<&str>) -> Part {
    let placement = match part.destination {
        Destination::Routed { workstream } => Place::Routed {
            workstream,
            project: part.project,
        },
        Destination::New { title } => Place::New {
            title,
            workstream: None,
            project: part.project.or_else(|| fixed.map(str::to_owned)),
        },
        Destination::Extension { extension } => Place::Extension {
            extension,
            item: None,
        },
        Destination::Unclear {
            question,
            candidates,
        } => Place::Unclear {
            question,
            candidates,
        },
    };
    let state = if matches!(placement, Place::Unclear { .. }) {
        State::Waiting
    } else {
        State::Queued
    };
    Part {
        text: part.text,
        placement,
        state,
        reason: None,
    }
}

pub(super) fn user_ctx(ctx: &Ctx) -> Ctx {
    Ctx {
        actor: Actor::user(),
        bus: ctx.bus.clone(),
        touches: ctx.touches.clone(),
    }
}
