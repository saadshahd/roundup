use contracts::project::{Choice, EngineOffer, ModelList, ProjectModels};
use rpc::{RpcError, code};

use crate::Role;
use crate::auto_route;
use crate::claude_code;
use crate::{agy, codex, opencode};

fn choices(table: impl IntoIterator<Item = (impl Into<String>, impl Into<String>)>) -> Vec<Choice> {
    table
        .into_iter()
        .map(|(id, label)| Choice {
            id: id.into(),
            label: label.into(),
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Adapter {
    ClaudeCode,
    OpenCode,
    Codex,
    Agy,
}

impl Adapter {
    pub(crate) fn starting(
        self,
        clock: impl Fn() -> i64 + Send + 'static,
    ) -> (Box<dyn crate::AgentAdapter + Send>, crate::View) {
        match self {
            Self::ClaudeCode => claude_code::starting::starting(clock),
            Self::OpenCode => opencode::starting(clock),
            Self::Codex => codex::starting(clock),
            Self::Agy => agy::starting(clock),
        }
    }

    pub(crate) fn starting_prompted(
        self,
        clock: impl Fn() -> i64 + Send + 'static,
    ) -> (Box<dyn crate::AgentAdapter + Send>, crate::View) {
        match self {
            Self::Agy => agy::starting_prompted(clock),
            Self::ClaudeCode => claude_code::starting::starting_prompted(clock),
            other => other.starting(clock),
        }
    }

    pub(crate) fn launch_ack(self, conversation: &str) -> Option<serde_json::Value> {
        match self {
            Self::Agy => Some(agy::launch_ack(conversation)),
            Self::OpenCode => Some(opencode::launch_ack(conversation)),
            Self::Codex => Some(codex::launch_ack(conversation)),
            Self::ClaudeCode => None,
        }
    }

    pub(crate) fn delivers_prompt(self) -> bool {
        self != Self::ClaudeCode
    }

    pub(crate) fn read_stop(self, payload: &serde_json::Value) -> crate::StopRead {
        match self {
            Self::Codex => codex::read_stop(payload),
            Self::Agy => agy::read_stop(payload),
            Self::ClaudeCode | Self::OpenCode => crate::StopRead::Off,
        }
    }

    pub(crate) fn has_inbox(self) -> bool {
        self == Self::ClaudeCode
    }
}

pub(crate) fn discard_launch(dir: &std::path::Path, id: &str) -> std::io::Result<()> {
    claude_code::Launcher::discard(dir, id)?;
    opencode::discard(dir, id)?;
    codex::discard(dir, id)?;
    agy::discard(dir, id)
}

pub(crate) fn adapter(engine: Option<&str>) -> Result<Adapter, RpcError> {
    match engine {
        None => Ok(Adapter::ClaudeCode),
        Some(id) if claude_code::engines().iter().any(|(own, _)| *own == id) => {
            Ok(Adapter::ClaudeCode)
        }
        Some(id) if id == opencode::engine().0 => Ok(Adapter::OpenCode),
        Some(id) if id == codex::engine().0 => Ok(Adapter::Codex),
        Some(id) if id == agy::engine().0 => Ok(Adapter::Agy),
        Some(id) => Err(invalid(format!(
            "engine {id:?} is not one the Daemon lists"
        ))),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub engine: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub route_reason: Option<String>,
}

pub const AUTO: &str = "auto";

#[derive(Clone, Debug, Default)]
pub(crate) struct History {
    pub exhausted: std::collections::HashMap<(String, String), i64>,
    pub outcomes: std::collections::HashMap<(String, String), auto_route::Outcomes>,
}

pub(crate) fn auto_candidates(
    only: impl Fn(&str) -> bool,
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
        for model in &offer.models {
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

pub(crate) fn default_order() -> Vec<String> {
    claude_code::engines()
        .iter()
        .map(|engine| engine.0)
        .chain([codex::engine().0, agy::engine().0, opencode::engine().0])
        .map(str::to_owned)
        .collect()
}

pub(crate) fn ordered(kept: &[String]) -> Vec<String> {
    let last = opencode::engine().0;
    let defaults = default_order();
    let mut order: Vec<String> = Vec::new();
    for engine in kept.iter().chain(&defaults) {
        if engine != last && defaults.contains(engine) && !order.contains(engine) {
            order.push(engine.clone());
        }
    }
    order.push(last.to_owned());
    order
}

pub(crate) fn route_auto(
    class: auto_route::WorkClass,
    order: &[String],
    only: impl Fn(&str) -> bool,
    history: &History,
    limits: &crate::limits::Limits,
) -> Result<Resolved, RpcError> {
    let candidates = auto_candidates(only, history, limits);
    match auto_route::auto_route(class, order, &candidates, limits.now()) {
        Ok(routed) => {
            let pick = candidates
                .get(routed.index)
                .ok_or_else(|| RpcError::conflict("no Engine has headroom for this work"))?;
            Ok(Resolved {
                engine: pick.engine.clone(),
                model: Some(pick.model.clone()),
                effort: Some(pick.effort.clone()).filter(|effort| !effort.is_empty()),
                route_reason: Some(routed.route_reason),
            })
        }
        Err(conflict) => Err(RpcError::conflict(match conflict.earliest_resets_at {
            Some(at) => format!("no Engine has headroom for this work until {at}"),
            None => "no Engine has headroom for this work".to_owned(),
        })),
    }
}

pub fn current() -> String {
    list()
        .engines
        .first()
        .map(|offer| offer.id.clone())
        .unwrap_or_default()
}

pub fn list() -> ModelList {
    let claude_code = claude_code::engines()
        .iter()
        .map(|&(id, label)| EngineOffer {
            id: id.to_owned(),
            label: label.to_owned(),
            models: choices(claude_code::models().iter().copied()),
            efforts: choices(claude_code::efforts().iter().copied()),
        });
    let (id, label) = opencode::engine();
    let opencode = EngineOffer {
        id: id.to_owned(),
        label: label.to_owned(),
        models: choices(opencode::models()),
        efforts: Vec::new(),
    };
    let (id, label) = codex::engine();
    let codex = EngineOffer {
        id: id.to_owned(),
        label: label.to_owned(),
        models: choices(codex::models()),
        efforts: choices(codex::efforts().iter().copied()),
    };
    let (id, label) = agy::engine();
    let agy = EngineOffer {
        id: id.to_owned(),
        label: label.to_owned(),
        models: choices(agy::models()),
        efforts: Vec::new(),
    };
    let auto = EngineOffer {
        id: AUTO.to_owned(),
        label: "Automatic".to_owned(),
        models: Vec::new(),
        efforts: Vec::new(),
    };
    ModelList {
        engines: claude_code.chain([opencode, codex, agy, auto]).collect(),
    }
}

fn invalid(message: String) -> RpcError {
    RpcError::new(code::INVALID_PARAMS, message)
}

pub fn check_listed(
    engine: Option<&str>,
    model: Option<&str>,
    effort: Option<&str>,
) -> Result<(), RpcError> {
    check_in(&list().engines, engine, model, effort)
}

fn unlisted_provider(model: &str, offered: &[&str]) -> Option<String> {
    let (provider, _) = model.split_once('/')?;
    let mut providers: Vec<&str> = Vec::new();
    for id in offered {
        let listed = id.split_once('/').map_or(*id, |(listed, _)| listed);
        if listed == provider {
            return None;
        }
        if !providers.contains(&listed) {
            providers.push(listed);
        }
    }
    Some(format!(
        "provider {provider:?} lists no Model; providers listed: {}",
        providers.join(", ")
    ))
}

fn check_in(
    engines: &[EngineOffer],
    engine: Option<&str>,
    model: Option<&str>,
    effort: Option<&str>,
) -> Result<(), RpcError> {
    let offer = match engine {
        None => engines.first(),
        Some(id) => engines.iter().find(|offer| offer.id == id),
    }
    .ok_or_else(|| {
        invalid(match engine {
            Some(id) => format!("engine {id:?} is not one the Daemon lists"),
            None => "the Daemon lists no Engine".to_owned(),
        })
    })?;
    for (what, id, listed) in [
        ("model", model, &offer.models),
        ("effort", effort, &offer.efforts),
    ] {
        if let Some(id) = id
            && !listed.iter().any(|choice| choice.id == *id)
            && !(what == "model" && offer.id == agy::engine().0 && agy::refusal_exempt(id, effort))
            && !(what == "model"
                && claude_code::engines()
                    .iter()
                    .any(|(engine, _)| *engine == offer.id)
                && claude_code::is_full_id(id))
        {
            let offered: Vec<&str> = listed.iter().map(|choice| choice.id.as_str()).collect();
            let why = if what == "model" && offer.id == opencode::engine().0 {
                opencode::why_short()
            } else {
                String::new()
            };
            let why = if !why.is_empty() {
                format!("; {why}")
            } else if what == "model" && offer.id == opencode::engine().0 {
                unlisted_provider(id, &offered).map_or_else(String::new, |line| format!("; {line}"))
            } else {
                why
            };
            return Err(invalid(format!(
                "{what} {id:?} is not one the Engine lists: {}{why}",
                offered.join(", ")
            )));
        }
    }
    Ok(())
}

pub fn check_settings(settings: &ProjectModels) -> Result<(), RpcError> {
    let mut seen = Vec::new();
    for entry in &settings.roles {
        if !Role::ALL.iter().any(|role| role.id() == entry.role) {
            return Err(invalid(format!("{:?} is not a role", entry.role)));
        }
        if seen.contains(&entry.role.as_str()) {
            return Err(invalid(format!("role {:?} appears twice", entry.role)));
        }
        seen.push(entry.role.as_str());
        check_listed(
            entry.engine.as_deref(),
            entry.model.as_deref(),
            entry.effort.as_deref(),
        )?;
    }
    Ok(())
}

pub fn mcp_on(env: Option<&std::ffi::OsStr>, project: bool) -> bool {
    project && env != Some(std::ffi::OsStr::new("off"))
}

pub fn resolve(
    project: &ProjectModels,
    role: Role,
    engine: Option<String>,
    model: Option<String>,
    effort: Option<String>,
) -> Resolved {
    let engine = engine.unwrap_or_else(current);
    let own = project.roles.iter().find(|entry| {
        entry.role == role.id() && entry.engine.clone().unwrap_or_else(|| engine.clone()) == engine
    });
    Resolved {
        model: model.or_else(|| own.and_then(|entry| entry.model.clone())),
        effort: effort.or_else(|| own.and_then(|entry| entry.effort.clone())),
        route_reason: None,
        engine,
    }
}

pub const DEFAULTS: [(Work, &str, &str); 2] = [
    (Work::Builder, "sonnet", "medium"),
    (Work::Housekeeping, "haiku", "low"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    Builder,
    Housekeeping,
}

pub fn default_for(work: Work) -> (&'static str, &'static str) {
    let [builder, housekeeping] = DEFAULTS;
    let (_, model, effort) = match work {
        Work::Builder => builder,
        Work::Housekeeping => housekeeping,
    };
    (model, effort)
}

pub fn with_defaults(mut pair: Resolved, role: Role, child: bool, scout: bool) -> Resolved {
    if !child || scout {
        return pair;
    }
    if pair.engine != current() {
        return pair;
    }
    if role == Role::Agent {
        let (model, effort) = default_for(Work::Builder);
        pair.model.get_or_insert_with(|| model.to_owned());
        pair.effort.get_or_insert_with(|| effort.to_owned());
    }
    pair
}

pub fn check_engine(engine: Option<&str>) -> Result<(), RpcError> {
    match engine {
        Some(id) if !list().engines.iter().any(|offer| offer.id == id) => Err(invalid(format!(
            "engine {id:?} is not one the Daemon lists"
        ))),
        _ => Ok(()),
    }
}

pub fn check_permissions(
    actor: &contracts::Actor,
    mode: Option<contracts::agent::PermissionMode>,
) -> Result<(), RpcError> {
    if mode.is_some() && actor.kind != contracts::ActorKind::User {
        return Err(RpcError::forbidden(
            "only the user selects a permission mode",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use contracts::project::RoleModels;

    use super::*;

    #[test]
    fn u11246f_wait_back_reads_the_same_instant_as_the_exhausted_until() {
        let mut history = History::default();
        let until_ms = 4_102_444_800_000;
        for offer in list().engines.iter().filter(|o| o.id != AUTO) {
            for model in &offer.models {
                history
                    .exhausted
                    .insert((offer.id.clone(), model.id.clone()), until_ms);
            }
        }
        let candidates = auto_candidates(
            |id: &str| id == "claude-code",
            &history,
            &crate::limits::Limits::new(Vec::new()),
        );
        assert!(!candidates.is_empty());
        assert!(
            candidates
                .iter()
                .all(|candidate| candidate.headroom.resets_at == until_ms / 1000)
        );
    }

    #[test]
    fn ar12_the_default_order_is_claude_code_codex_antigravity_opencode() {
        assert_eq!(default_order(), ["claude-code", "codex", "agy", "opencode"]);
        assert_eq!(
            ordered(&["opencode".to_owned(), "agy".to_owned(), "codex".to_owned()]),
            ["agy", "codex", "claude-code", "opencode"]
        );
    }

    #[test]
    fn ar1_an_explicit_engine_model_and_effort_is_never_overridden() {
        let project = ProjectModels { roles: Vec::new() };
        let named = resolve(
            &project,
            Role::Agent,
            Some(claude_code::engines()[0].0.to_owned()),
            Some("opus".to_owned()),
            Some("high".to_owned()),
        );
        assert_eq!(named.model.as_deref(), Some("opus"));
        assert_eq!(named.effort.as_deref(), Some("high"));
        assert_eq!(named.route_reason, None);
    }

    #[test]
    fn ar1_route_auto_returns_a_route_reason() {
        let routed = route_auto(
            auto_route::WorkClass::Fix,
            &default_order(),
            |_| true,
            &History::default(),
            &crate::limits::Limits::new(Vec::new()),
        )
        .unwrap();
        assert!(routed.model.is_some());
        let reason = routed.route_reason.unwrap();
        assert!(reason.contains(&routed.engine));
        assert!(!reason.contains('$'));
        assert!(!reason.contains('%'));
    }

    #[test]
    fn ar1_models_list_offers_automatic_last_without_models_or_efforts() {
        let engines = list().engines;
        let auto = engines.last().unwrap();
        assert_eq!((auto.id.as_str(), auto.label.as_str()), (AUTO, "Automatic"));
        assert!(auto.models.is_empty() && auto.efforts.is_empty());
        assert_ne!(current(), AUTO);
        let routed = route_auto(
            auto_route::WorkClass::Fix,
            &default_order(),
            |_| true,
            &History::default(),
            &crate::limits::Limits::new(Vec::new()),
        )
        .unwrap();
        assert_ne!(routed.engine, AUTO);
    }

    #[test]
    fn ar1_a_role_may_save_auto_with_no_model() {
        let on = |engine: &str, model: Option<&str>| ProjectModels {
            roles: vec![RoleModels {
                role: "door".into(),
                engine: Some(engine.into()),
                model: model.map(Into::into),
                effort: None,
            }],
        };
        assert!(check_settings(&on(AUTO, None)).is_ok());
        assert_eq!(
            check_settings(&on(AUTO, Some("opus"))).unwrap_err().code,
            code::INVALID_PARAMS
        );
    }

    #[test]
    fn ar2_a_scout_routes_only_among_the_engines_it_may_run_on() {
        let capable = |id: &str| claude_code::engines().iter().any(|(own, _)| *own == id);
        let routed = route_auto(
            auto_route::WorkClass::Scout,
            &default_order(),
            capable,
            &History::default(),
            &crate::limits::Limits::new(Vec::new()),
        )
        .unwrap();
        assert!(capable(&routed.engine));
        assert!(
            route_auto(
                auto_route::WorkClass::Scout,
                &default_order(),
                |_| false,
                &History::default(),
                &crate::limits::Limits::new(Vec::new())
            )
            .is_err()
        );
    }

    #[test]
    fn ar_guard_vendor_quota_strings_stay_in_adapters() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let needles = ["anthropic-ratelimit-", "api/oauth/usage", "openrouter.ai"];
        let mut stack = vec![src.clone()];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                let rel = path.strip_prefix(&src).unwrap();
                let vendor = ["claude_code", "agy", "opencode", "codex"]
                    .iter()
                    .any(|v| rel.starts_with(v));
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                let is_guard = rel.ends_with("models.rs") && rel.components().count() == 1;
                if !vendor && !is_guard {
                    for n in needles {
                        assert!(!text.contains(n), "{n} in {}", rel.display());
                    }
                }
            }
        }
    }

    #[test]
    fn lc18_codex_and_pi_do_not_offer_computer_use() {
        for engine in ["pi", "amp"] {
            let err = check_engine(Some(engine)).unwrap_err();
            assert_eq!(err.code, code::INVALID_PARAMS);
        }
    }

    #[test]
    fn mi11680a_a_full_id_of_a_listed_tier_is_accepted() {
        for id in [
            "claude-opus-5-6",
            "claude-sonnet-5-5",
            "claude-haiku-5",
            "claude-opus-5-6[1m]",
        ] {
            assert!(check_listed(None, Some(id), None).is_ok(), "{id}");
            assert!(
                check_listed(Some("claude-code"), Some(id), None).is_ok(),
                "{id}"
            );
        }
    }

    #[test]
    fn mi11680b_an_unlisted_tier_a_bare_prefix_and_a_suffixed_id_are_refused() {
        for id in [
            "claude-gpt-5",
            "claude-opus",
            "claude-opus-5-6-preview",
            "opus-5-6",
        ] {
            let err = check_listed(None, Some(id), None).unwrap_err();
            assert_eq!(err.code, code::INVALID_PARAMS, "{id}");
        }
        assert!(check_listed(Some("codex"), Some("claude-opus-5-6"), None).is_err());
    }

    #[test]
    fn ay5_agy_lists_its_tier_names_as_models_and_no_other_engine_does() {
        assert!(check_listed(Some("agy"), Some("sonnet"), None).is_ok());
        let err = check_listed(Some("agy"), Some("gpt-9"), None).unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS);
        assert!(check_listed(Some("codex"), Some("sonnet"), None).is_err());
    }

    #[test]
    fn ay15_a_family_level_id_is_accepted_while_the_offer_lists_only_the_built_in() {
        for id in [
            "gemini-4-neon-high",
            "gemini-4-neon-xhigh",
            "gemini-4-hydrogen-low",
        ] {
            assert!(check_listed(Some("agy"), Some(id), None).is_ok(), "{id}");
        }
    }

    #[test]
    fn ay15_an_unknown_family_a_missing_level_and_a_suffixed_id_are_refused() {
        for id in [
            "gemini-5-neon-high",
            "gemini-4-hydrogen-xhigh",
            "gemini-4-neon-high-preview",
            "gemini-4-neon",
        ] {
            let err = check_listed(Some("agy"), Some(id), None).unwrap_err();
            assert_eq!(err.code, code::INVALID_PARAMS, "{id}");
        }
    }

    fn project() -> ProjectModels {
        ProjectModels {
            roles: vec![RoleModels {
                role: "subagent".into(),
                engine: Some("claude-code".into()),
                model: Some("haiku".into()),
                effort: Some("low".into()),
            }],
        }
    }

    #[test]
    fn rr8703b_the_readback_role_is_gone() {
        let ids: Vec<&str> = Role::ALL.iter().map(|role| role.id()).collect();
        assert_eq!(ids, ["door", "subagent"]);
        let stored = ProjectModels {
            roles: ["door", "readback"]
                .map(|role| RoleModels {
                    role: role.into(),
                    engine: None,
                    model: Some("opus".into()),
                    effort: None,
                })
                .into(),
        };
        assert_eq!(
            check_settings(&stored).unwrap_err().code,
            code::INVALID_PARAMS
        );
        let dir = tempfile::tempdir().unwrap();
        let mut rail = crate::rail::Rail::open(&dir.path().join("agents.db")).unwrap();
        rail.set_models(&stored).unwrap();
        let read = rail.get_models(&ids).unwrap();
        let roles: Vec<&str> = read.roles.iter().map(|row| row.role.as_str()).collect();
        assert_eq!(roles, ids);
        assert_eq!(read.roles[0].model.as_deref(), Some("opus"));
    }

    #[test]
    fn a_call_sets_each_half_apart() {
        let pair = resolve(
            &project(),
            Role::Agent,
            Some("claude-code".into()),
            Some("opus".into()),
            None,
        );
        assert_eq!(pair.engine.as_str(), "claude-code");
        assert_eq!(pair.model.as_deref(), Some("opus"));
        assert_eq!(pair.effort.as_deref(), Some("low"));
    }

    #[test]
    fn a_role_never_set_resolves_to_the_current_adapter() {
        assert_eq!(
            resolve(&project(), Role::Door, None, None, None),
            Resolved {
                engine: "claude-code".into(),
                model: None,
                effort: None,
                route_reason: None,
            }
        );
    }

    #[test]
    fn cc2_a_role_with_no_project_row_gets_its_default_model() {
        let none = Resolved {
            engine: current(),
            model: None,
            effort: None,
            route_reason: None,
        };
        let builder = with_defaults(none.clone(), Role::Agent, true, false);
        assert_eq!(builder.model.as_deref(), Some("sonnet"));
        assert!(builder.effort.is_some());
        assert_eq!(
            with_defaults(none.clone(), Role::Agent, true, true),
            none.clone()
        );
        assert_eq!(default_for(Work::Housekeeping).0, "haiku");
        let offered = list();
        let offer = offered
            .engines
            .first()
            .expect("the Daemon offers its current Adapter");
        for (_, model, effort) in DEFAULTS {
            assert!(offer.models.iter().any(|c| c.id == model));
            assert!(offer.efforts.iter().any(|c| c.id == effort));
        }
    }

    #[test]
    fn cc2_a_project_row_beats_the_default() {
        let pair = resolve(&project(), Role::Agent, None, None, None);
        let pair = with_defaults(pair, Role::Agent, true, false);
        assert_eq!(pair.model.as_deref(), Some("haiku"));
        assert_eq!(pair.effort.as_deref(), Some("low"));
        let call = resolve(&project(), Role::Agent, None, Some("opus".into()), None);
        assert_eq!(
            with_defaults(call, Role::Agent, true, false)
                .model
                .as_deref(),
            Some("opus")
        );
    }

    #[test]
    fn u3802_a_roles_default_does_not_transfer_across_engines() {
        let mut other = project();
        let role = other.roles.first_mut().expect("the fixture sets one Role");
        role.engine = Some("pi".into());
        let pair = resolve(&other, Role::Agent, None, None, None);
        assert_eq!(pair.engine.as_str(), "claude-code");
        assert_eq!(pair.model, None);
        assert_eq!(pair.effort, None);
    }

    fn listed_opencode() -> Vec<EngineOffer> {
        let ids = [
            "google-ai-plan/gemini-4-neon",
            "ollama/qwen4",
            "opencode-go/glm-5.4",
            "opencode/iceman-free",
        ];
        vec![EngineOffer {
            id: "opencode".to_owned(),
            label: "OpenCode".to_owned(),
            models: choices(ids.map(|id| (id, id))),
            efforts: Vec::new(),
        }]
    }

    #[test]
    fn up12911a_an_unlisted_provider_is_named_in_the_refusal() {
        let id = "openrouter/z-ai/glm-5.3:free";
        let err = check_in(&listed_opencode(), Some("opencode"), Some(id), None).unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS);
        assert!(err.message.contains(id));
        assert!(
            err.message
                .contains("opencode-go/glm-5.4, opencode/iceman-free")
        );
        assert!(err.message.contains(
            "provider \"openrouter\" lists no Model; providers listed: google-ai-plan, ollama, opencode-go, opencode"
        ));
    }

    #[test]
    fn up12911b_a_listed_provider_or_a_bare_id_gets_no_provider_line() {
        let engines = listed_opencode();
        for id in ["opencode-go/glm-9", "glm-5.4"] {
            let err = check_in(&engines, Some("opencode"), Some(id), None).unwrap_err();
            assert_eq!(err.code, code::INVALID_PARAMS);
            assert!(err.message.contains("is not one the Engine lists"));
            assert!(!err.message.contains("lists no Model"), "{id}");
        }
        assert!(
            check_in(
                &engines,
                Some("opencode"),
                Some("opencode-go/glm-5.4"),
                None
            )
            .is_ok()
        );
    }

    #[test]
    fn oa1_models_list_offers_each_adapters_engine() {
        let engines = list().engines;
        let offered: Vec<_> = engines
            .iter()
            .map(|e| (e.id.as_str(), e.label.as_str()))
            .collect();
        assert_eq!(
            offered,
            [
                ("claude-code", "Claude Code"),
                ("opencode", "OpenCode"),
                ("codex", "Codex"),
                ("agy", "Antigravity"),
                ("auto", "Automatic")
            ]
        );
        assert_eq!(current(), "claude-code");
        assert!(check_engine(Some("opencode")).is_ok());
    }

    #[test]
    fn oa1_the_offer_lists_no_efforts_and_keeps_the_builtin_models() {
        let engines = list().engines;
        let offer = &engines[1];
        assert!(offer.efforts.is_empty());
        assert_eq!(offer.models.len(), 1);
        let model = offer.models[0].id.as_str();
        assert!(check_listed(Some("opencode"), Some(model), None).is_ok());
        let err = check_listed(Some("opencode"), None, Some("high")).unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS);
    }

    #[test]
    fn oa4_the_fold_sites_dispatch_by_engine() {
        assert_eq!(adapter(None).unwrap(), Adapter::ClaudeCode);
        assert_eq!(adapter(Some("claude-code")).unwrap(), Adapter::ClaudeCode);
        assert_eq!(adapter(Some("opencode")).unwrap(), Adapter::OpenCode);
        assert_eq!(adapter(Some("codex")).unwrap(), Adapter::Codex);
        assert_eq!(adapter(Some("pi")).unwrap_err().code, code::INVALID_PARAMS);
        let hooked = |adapter: Adapter| adapter.starting(|| 0).1.status_source.is_hooked();
        assert!(hooked(Adapter::ClaudeCode));
        assert!(!hooked(Adapter::OpenCode));
    }

    #[test]
    fn ca1_models_list_offers_codex_third() {
        let engines = list().engines;
        assert_eq!(engines[2].id, "codex");
        assert_eq!(engines[2].label, "Codex");
        assert!(check_engine(Some("codex")).is_ok());
    }

    #[test]
    fn ca1_the_offer_lists_efforts_and_builtin_models() {
        let offer = list().engines.remove(2);
        assert!(!offer.models.is_empty());
        assert!(!offer.efforts.is_empty());
        let model = offer.models[0].id.as_str();
        let effort = offer.efforts[0].id.as_str();
        assert!(check_listed(Some("codex"), Some(model), Some(effort)).is_ok());
    }

    #[test]
    fn ca1_an_effort_the_offer_does_not_list_is_refused() {
        let err = check_listed(Some("codex"), None, Some("max")).unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS);
    }

    #[test]
    fn ca4_the_fold_sites_dispatch_to_codex() {
        assert_eq!(adapter(Some("codex")).unwrap(), Adapter::Codex);
        assert!(!Adapter::Codex.starting(|| 0).1.status_source.is_hooked());
    }

    #[test]
    fn ca4_a_codex_node_is_launched_as_codex_not_another_adapter() {
        assert_ne!(adapter(Some("codex")).unwrap(), Adapter::OpenCode);
        assert_ne!(adapter(Some("opencode")).unwrap(), Adapter::Codex);
    }

    #[test]
    fn u3802_a_node_naming_an_unlisted_engine_is_refused_not_launched() {
        let err = adapter(Some("pi")).unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS);
        assert!(err.message.contains("pi"));
    }

    #[test]
    fn ar9_opencode_big_pickle_is_not_classified_as_subscription() {
        let limits = crate::limits::Limits::new(Vec::new());
        let candidates = auto_candidates(|id| id == "opencode", &History::default(), &limits);
        let big_pickle = candidates
            .iter()
            .find(|c| c.model == "opencode/big-pickle")
            .unwrap();
        assert_eq!(big_pickle.tier, auto_route::Tier::PayAsYouGo);
        assert!(big_pickle.last_resort);
        let readers: Vec<(&'static str, crate::limits::Reader)> =
            vec![("claude-code", std::sync::Arc::new(|_| Ok(Vec::new())))];
        let with_reader = crate::limits::Limits::new(readers);
        let candidates = auto_candidates(
            |id| id == "opencode" || id == "claude-code",
            &History::default(),
            &with_reader,
        );
        let opencode_non_free: Vec<_> = candidates
            .iter()
            .filter(|c| c.engine == "opencode" && !opencode::is_free(&c.model))
            .collect();
        assert!(!opencode_non_free.is_empty());
        assert!(
            opencode_non_free
                .iter()
                .all(|c| c.tier == auto_route::Tier::PayAsYouGo)
        );
        let claude = candidates
            .iter()
            .find(|c| c.engine == "claude-code")
            .unwrap();
        assert_eq!(claude.tier, auto_route::Tier::Unread);
    }

    #[test]
    fn ar6_claude_opus_falls_back_to_all_models_when_unread() {
        let readers: Vec<(&'static str, crate::limits::Reader)> =
            vec![("claude-code", std::sync::Arc::new(|_| Ok(Vec::new())))];
        let limits = crate::limits::Limits::new(readers);
        limits.set_now(0);
        let all = auto_route::Reading::from_windows(
            &[auto_route::Window {
                used_pct: 40.0,
                resets_at: 7 * 24 * 60 * 60,
                window_secs: 7 * 24 * 60 * 60,
            }],
            0,
            3.0,
        );
        limits.settle("claude-code", Ok(vec![(String::new(), all)]), 0);
        let candidates = auto_candidates(|id| id == "claude-code", &History::default(), &limits);
        let opus = candidates.iter().find(|c| c.model == "opus").unwrap();
        assert_eq!(opus.tier, auto_route::Tier::Subscription);
        assert!((opus.headroom.remaining_pct - 60.0).abs() < 1e-9);
    }
}
