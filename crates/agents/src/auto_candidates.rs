use crate::models::{AUTO, History, list};
use crate::{agy, auto_route, claude_code, codex, opencode};

pub(crate) fn auto_candidates(
    only: impl Fn(&str) -> bool,
    history: &History,
    limits: &crate::limits::Limits,
) -> Vec<auto_route::Candidate> {
    candidates_named(only, None, history, limits)
}

fn launched_id(engine: &str, model: &str, effort: Option<&str>) -> String {
    if engine == agy::engine().0 {
        agy::models::launch_model(model, effort, true).unwrap_or_else(|| model.to_owned())
    } else {
        model.to_owned()
    }
}

pub(crate) fn candidates_named(
    only: impl Fn(&str) -> bool,
    named: Option<(&str, Option<&str>)>,
    history: &History,
    limits: &crate::limits::Limits,
) -> Vec<auto_route::Candidate> {
    let mut out = Vec::new();
    for offer in list()
        .engines
        .into_iter()
        .filter(|offer| offer.id != AUTO && only(&offer.id))
    {
        let none = if offer.id == agy::engine().0 {
            agy::quota_headroom()
        } else if offer.id == codex::engine().0 {
            codex::quota_headroom()
        } else if offer.id == opencode::engine().0 {
            opencode::quota_headroom()
        } else {
            claude_code::quota_headroom()
        };
        let effort = offer
            .efforts
            .iter()
            .find(|choice| choice.id == "medium")
            .or(offer.efforts.first())
            .map(|choice| choice.id.clone())
            .unwrap_or_default();
        let launched = named.map(|(model, effort)| launched_id(&offer.id, model, effort));
        let judged: Vec<_> = match launched
            .as_ref()
            .filter(|id| offer.models.iter().any(|model| &model.id == *id))
        {
            Some(id) => offer.models.iter().filter(|m| &m.id == id).collect(),
            None => offer.models.iter().collect(),
        };
        for model in judged {
            let key = (offer.id.clone(), model.id.clone());
            let is_claude = claude_code::engines()
                .iter()
                .any(|(own, _)| *own == offer.id);
            let reading = if offer.id == agy::engine().0 {
                limits.reading(&offer.id, agy::group_of(&model.id), none.clone())
            } else if is_claude {
                let group = claude_code::group_of(&model.id);
                let own = limits.reading(&offer.id, group, none.clone());
                if group == claude_code::OPUS && own.read_at.is_none() {
                    limits.reading(&offer.id, "", none.clone())
                } else {
                    own
                }
            } else {
                limits.reading(&offer.id, "", none.clone())
            };
            let mut headroom = reading.headroom;
            let exhausted_until = history.exhausted.get(&key).map(|until_ms| *until_ms / 1000);
            let exhausted_until = exhausted_until.map(|until| {
                if offer.id == agy::engine().0 {
                    agy::limit::mark_end(until, agy::limit::MARK_MS, &reading, limits.now())
                } else {
                    until
                }
            });
            if let Some(until) = exhausted_until {
                headroom.remaining_pct = 0.0;
                headroom.resets_at = until;
            }
            let is_opencode = offer.id == opencode::engine().0;
            let tier = if opencode::is_free(&model.id) {
                auto_route::Tier::Free
            } else if !limits.reads(&offer.id) {
                auto_route::Tier::PayAsYouGo
            } else if reading.read_at.is_none() {
                auto_route::Tier::Unread
            } else {
                auto_route::Tier::Subscription
            };
            out.push(auto_route::Candidate {
                engine: offer.id.clone(),
                model: model.id.clone(),
                effort: effort.clone(),
                tier,
                headroom,
                burn_ratio: reading.burn_ratio,
                windows: reading.windows,
                exhausted_until,
                last_resort: is_opencode,
                outcomes: history.outcomes.get(&key).copied().unwrap_or_default(),
            });
        }
    }
    out
}
