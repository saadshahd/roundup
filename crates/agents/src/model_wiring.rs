use super::*;
use crate::core::here;

impl Agents {
    pub(super) async fn choose(
        &self,
        role: Role,
        engine: Option<String>,
        model: Option<String>,
        effort: Option<String>,
    ) -> Result<models::Resolved, RpcError> {
        let startable = self.startable()?;
        let engine = match engine {
            None => Some(
                if models::list()
                    .engines
                    .iter()
                    .any(|offer| offer.id != models::AUTO && startable(&offer.id))
                {
                    models::AUTO.to_owned()
                } else {
                    models::current()
                },
            ),
            named => named,
        };
        self.check_on(engine.as_deref())?;
        if engine.as_deref() == Some(models::AUTO) {
            let class = match role {
                Role::Door => auto_route::WorkClass::Door,
                Role::Agent => auto_route::WorkClass::Fix,
                Role::Scout => auto_route::WorkClass::Scout,
            };
            let history = self.route_history_of(class).await?;
            return self.choose_auto(class, false, model, effort, history, |id| startable(id));
        }
        self.resolve_named(role, engine, model, effort)
    }

    fn resolve_named(
        &self,
        role: Role,
        engine: Option<String>,
        model: Option<String>,
        effort: Option<String>,
    ) -> Result<models::Resolved, RpcError> {
        self.check_on(engine.as_deref())?;
        models::check_listed(engine.as_deref(), model.as_deref(), effort.as_deref())?;
        Ok(models::resolve(
            &ProjectModels { roles: Vec::new() },
            role,
            engine,
            model,
            effort,
        ))
    }

    async fn route_history_of(
        &self,
        class: auto_route::WorkClass,
    ) -> Result<models::History, RpcError> {
        let now = self.now();
        Ok(self
            .shared
            .on_state(here!(), move |state| {
                state.rail().route_history(class.name(), now)
            })
            .await?)
    }

    fn choose_auto(
        &self,
        class: auto_route::WorkClass,
        builder: bool,
        model: Option<String>,
        effort: Option<String>,
        history: models::History,
        only: impl Fn(&str) -> bool,
    ) -> Result<models::Resolved, RpcError> {
        let lists =
            |id: &str| models::check_listed(Some(id), model.as_deref(), effort.as_deref()).is_ok();
        let listed = models::list()
            .engines
            .iter()
            .any(|offer| only(&offer.id) && lists(&offer.id));
        if !listed {
            models::check_listed(
                Some(&models::current()),
                model.as_deref(),
                effort.as_deref(),
            )?;
        }
        let routed = models::route_named(
            class,
            &self.engine_order()?,
            |id| only(id) && lists(id),
            model.as_deref().map(|named| (named, effort.as_deref())),
            &history,
            limits::global(),
        )?;
        let on_claude_code = claude_code::engines()
            .iter()
            .any(|(id, _)| *id == routed.engine);
        let (model, effort) = if class == auto_route::WorkClass::Door {
            (model, effort)
        } else if builder
            && on_claude_code
            && !history.exhausted.contains_key(&(
                routed.engine.clone(),
                models::default_for(models::Work::Builder).0.to_owned(),
            ))
        {
            let (default_model, default_effort) = models::default_for(models::Work::Builder);
            (
                model.or_else(|| Some(default_model.to_owned())),
                effort.or_else(|| Some(default_effort.to_owned())),
            )
        } else {
            (model.or(routed.model), effort.or(routed.effort))
        };
        let mut pair = self.resolve_named(Role::Agent, Some(routed.engine), model, effort)?;
        pair.route_reason = routed.route_reason.map(|reason| {
            let why = reason.split_once(": ").map_or("", |(_, why)| why);
            format!(
                "{} {} {}: {why}",
                pair.engine,
                pair.model.as_deref().unwrap_or_default(),
                pair.effort.as_deref().unwrap_or_default()
            )
        });
        Ok(pair)
    }

    pub(super) async fn choose_child(
        &self,
        launch: &mut contracts::agent::LaunchParams,
        lean: Option<&claude_code::Lean>,
        engine: Option<String>,
    ) -> Result<models::Resolved, RpcError> {
        let scout = lean.is_some_and(|lean| lean.scout);
        let startable = self.startable()?;
        let engine = engine.or_else(|| {
            (!models::list()
                .engines
                .iter()
                .any(|offer| offer.id != models::AUTO && startable(&offer.id)))
            .then(models::current)
        });
        if scout
            && let Some(engine) = engine.as_deref()
            && engine != models::AUTO
            && !claude_code::engines().iter().any(|(id, _)| *id == engine)
        {
            let capable = claude_code::engines()
                .iter()
                .map(|(id, _)| *id)
                .collect::<Vec<_>>()
                .join(", ");
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!(
                    "engine {engine} cannot run a scout; start it on {capable} or start a job without scout"
                ),
            ));
        }
        if engine.is_none() || engine.as_deref() == Some(models::AUTO) {
            let class = match (scout, lean.is_some()) {
                (true, _) => auto_route::WorkClass::Scout,
                (false, true) => auto_route::WorkClass::JobBuild,
                (false, false) => auto_route::WorkClass::Fix,
            };
            self.check_on(engine.as_deref())?;
            let startable = self.startable()?;
            let off = self.engines_off()?;
            let builder = !scout && lean.is_some();
            let history = self.route_history_of(class).await?;
            return self.choose_auto(
                class,
                builder,
                launch.model.take(),
                launch.effort.take(),
                history,
                |id| {
                    (!scout || claude_code::engines().iter().any(|(own, _)| *own == id))
                        && !off.iter().any(|own| own == id)
                        && startable(id)
                },
            );
        }
        let pair = self
            .choose(
                Role::Agent,
                engine,
                launch.model.take(),
                launch.effort.take(),
            )
            .await?;
        Ok(models::with_defaults(
            pair,
            Role::Agent,
            lean.is_some(),
            scout,
        ))
    }

    async fn restart_on(
        &self,
        ctx: &Ctx,
        parked: &RailNode,
        pair: models::Resolved,
    ) -> Result<(), RpcError> {
        let id = parked.id.as_str();
        let live = parked.channel().is_some();
        let saved = if live {
            let agent = crate::rail::agent_id(id)?;
            self.shared
                .on_state(here!(), move |state| state.rail().has_conversation(agent))
                .await?
        } else {
            true
        };
        if !saved {
            return Err(RpcError::conflict(format!(
                "{id} has no saved conversation yet to resume on the new model"
            )));
        }
        if live {
            self.shared.stop(ctx.actor.clone(), id).await?;
        }
        let agent = crate::rail::agent_id(id)?;
        let engine = parked.engine();
        let (model, effort) = (pair.model.clone(), pair.effort.clone());
        self.shared
            .on_state(here!(), move |state| {
                state.rail().set_pair(
                    agent,
                    engine.as_deref(),
                    model.as_deref(),
                    effort.as_deref(),
                    None,
                )
            })
            .await?;
        if live {
            let bound = match parked.kind() {
                NodeKind::Workstream => START_DOOR_ACK_BOUND,
                _ => RESUME_ACK_BOUND,
            };
            self.resume_saved(
                ctx,
                id,
                bound,
                self.launcher.selected_permission_mode(id),
                self.default_terminal_size(),
            )
            .await?;
        }
        Ok(())
    }

    pub(super) async fn raise_failed_builder(
        &self,
        ctx: &Ctx,
        id: &str,
        state: &contracts::agent::WorktreeState,
    ) {
        use contracts::agent::{WorktreeCheckConclusion, WorktreeCiState};
        let ci_failed = state
            .ci
            .as_ref()
            .is_some_and(|ci| !ci.stale && ci.state == WorktreeCiState::Failed);
        let check_failed = state.evidence.as_ref().is_some_and(|evidence| {
            !evidence.stale
                && evidence
                    .checks
                    .iter()
                    .any(|check| check.conclusion == WorktreeCheckConclusion::Failed)
        });
        if !(ci_failed || check_failed) {
            return;
        }
        let Ok(parked) = self.shared.node_on_core(id).await else {
            return;
        };
        let (builder, _) = models::default_for(models::Work::Builder);
        if parked.kind() != NodeKind::Agent
            || parked.parent.is_none()
            || parked.channel().is_none()
            || parked.model().as_deref() != Some(builder)
            || parked
                .engine()
                .as_deref()
                .is_some_and(|e| e != models::current())
        {
            return;
        }
        let pair = models::Resolved {
            engine: models::current(),
            model: Some("opus".to_owned()),
            effort: parked.effort(),
            route_reason: None,
        };
        if self.restart_on(ctx, &parked, pair).await.is_ok() {
            ctx.emit(EventData::RailChanged);
        }
    }
}

impl Agents {
    pub fn refresh_limits(&self) {
        limits::global().refresh_all();
    }

    pub async fn working(&self) -> bool {
        self.shared
            .on_state(here!(), |state| {
                state
                    .runs()
                    .values()
                    .any(|agent| matches!(&agent.slot, Slot::Running(run) if !run.ended()))
            })
            .await
    }

    pub async fn note_spent(&self, id: &str, payload: &serde_json::Value) -> Option<i64> {
        let (id, payload, now) = (id.to_owned(), payload.clone(), self.now());
        self.shared
            .on_state(here!(), move |state| {
                let node = state.shared().node(&id).ok()?;
                let (engine, model) = (node.engine()?, node.model()?);
                if engine != opencode::engine().0 {
                    return None;
                }
                let spent = opencode::spent(&payload, now)?;
                let listed: Vec<String> =
                    opencode::models().into_iter().map(|(id, _)| id).collect();
                let (until, models) = opencode::marked(&spent, &model, &listed);
                let mut rail = state.rail();
                for model in &models {
                    rail.mark_exhausted(&engine, model, until).ok()?;
                }
                Some(until)
            })
            .await
    }
}

#[cfg(test)]
mod five_hour_limit_tests {
    use super::*;
    use crate::auto_route::{Reading, WorkClass};
    use crate::limits::Limits;

    const NOW: i64 = 1_798_655_756;
    const RAW: &str = r#"{"command":{"data":{"groups":[{"name":"Gemini Models","buckets":[{"id":"gemini-weekly","name":"Weekly Limit Remaining","window":"weekly","remaining_fraction":0.42104173,"reset_time":"2026-12-30T23:55:49Z"},{"id":"gemini-5h","name":"Five Hour Limit Remaining","window":"5h","remaining_fraction":0,"reset_time":"2026-12-30T20:34:07Z"}]},{"name":"Claude and GPT models","buckets":[{"id":"3p-weekly","name":"Weekly Limit Remaining","window":"weekly","remaining_fraction":0.8689402,"reset_time":"2027-01-03T22:49:06Z"},{"id":"3p-5h","name":"Five Hour Limit Remaining","window":"5h","remaining_fraction":0.7731717,"reset_time":"2026-12-30T23:30:36Z"}]}]}}}"#;
    const FIVE_HOUR_RESET: i64 = 1_798_662_847;

    fn agents() -> (tempfile::TempDir, Agents) {
        let dir = tempfile::tempdir().unwrap();
        let bus = rpc::Bus::new();
        let terminals =
            std::sync::Arc::new(terminal::Terminals::open(dir.path(), bus.clone()).unwrap());
        let launcher = crate::Launcher::new(
            "claude",
            dir.path().join("claude.json"),
            dir.path().join("rup"),
            None,
        );
        let agents = Agents::open_with(
            dir.path(),
            bus,
            terminals,
            launcher,
            worktree::Git::from_env(),
            crate::Quiet::default().shared(),
        )
        .unwrap();
        (dir, agents)
    }

    fn list_agy() {
        crate::agy::models::TEST_READ.with(|read| {
            *read.borrow_mut() = Some(
                ["gemini-4-neon-medium", "claude-opus-5-5-low"]
                    .map(|id| (id.to_owned(), id.to_owned()))
                    .to_vec(),
            );
        });
    }

    fn read_agy() {
        limits::global().set_now(NOW);
        limits::global().settle("agy", crate::agy::limit::parse_usage(RAW, NOW), NOW);
    }

    #[tokio::test]
    async fn egp14_a_spent_five_hour_window_shows_out_until_its_own_reset() {
        let (_dir, agents) = agents();
        read_agy();
        let status = agents.engines_view().await.unwrap();
        let row = status.engines.iter().find(|r| r.engine == "agy").unwrap();
        let gemini = row
            .limits
            .iter()
            .find(|l| l.label.starts_with("Gemini"))
            .unwrap();
        assert!(
            gemini.out && gemini.resets_at == FIVE_HOUR_RESET,
            "{gemini:?}"
        );
    }

    #[test]
    fn ar13d_a_restart_keeps_the_five_hour_window() {
        let (dir, _agents) = agents();
        let db = dir.path().join("agents.db");
        let gemini = crate::agy::group_of("gemini");
        let before = Limits::new(Vec::new());
        before.set_now(NOW);
        before.keep_in(&db, NOW);
        before.settle("agy", crate::agy::limit::parse_usage(RAW, NOW), NOW);
        let after = Limits::new(Vec::new());
        after.set_now(NOW + 60);
        after.keep_in(&db, NOW + 60);
        let live = before.reading("agy", gemini, Reading::unknown(3.0));
        let kept = after.reading("agy", gemini, Reading::unknown(3.0));
        assert_eq!(kept.windows.len(), live.windows.len(), "{kept:?}");
    }

    #[test]
    fn ar2_a_named_tier_is_judged_on_the_group_agy_launches_it_in() {
        let (_dir, agents) = agents();
        list_agy();
        read_agy();
        let got = agents.choose_auto(
            WorkClass::JobBuild,
            true,
            Some("opus".into()),
            None,
            models::History::default(),
            |id| id == "agy",
        );
        let launched = crate::agy::models::launch_model("opus", None, true);
        assert!(got.is_err(), "{got:?} launches {launched:?}");
    }

    #[test]
    fn ar15_a_stop_mark_ends_at_the_reset_of_the_spent_window_once_read() {
        list_agy();
        read_agy();
        let stopped_at = NOW - 10;
        let mut history = models::History::default();
        history.exhausted.insert(
            ("agy".to_owned(), "gemini-4-neon-medium".to_owned()),
            (stopped_at + 5 * 60 * 60) * 1000,
        );
        let candidates = models::auto_candidates(|id| id == "agy", &history, limits::global());
        let neon = candidates
            .iter()
            .find(|c| c.model == "gemini-4-neon-medium")
            .unwrap();
        assert_eq!(neon.exhausted_until, Some(FIVE_HOUR_RESET));
    }

    #[test]
    fn ar7_a_named_opus_is_judged_on_the_opus_group() {
        let (_dir, agents) = agents();
        limits::global().set_now(NOW);
        let window = |used_pct| crate::auto_route::Window {
            used_pct,
            resets_at: NOW + 86_400,
            window_secs: 604_800,
        };
        let read = |windows: &[_]| Reading::from_windows(windows, NOW, 3.0);
        limits::global().settle(
            "claude-code",
            Ok(vec![
                (String::new(), read(&[window(20.0)])),
                ("Opus".into(), read(&[window(20.0), window(100.0)])),
            ]),
            NOW,
        );
        let got = agents.choose_auto(
            WorkClass::JobBuild,
            true,
            Some("opus".into()),
            None,
            models::History::default(),
            |id| id == "claude-code",
        );
        assert!(got.is_err(), "{got:?}");
    }

    #[tokio::test]
    async fn egp14_every_engine_shows_a_spent_five_hour_window() {
        let (_dir, agents) = agents();
        limits::global().set_now(NOW);
        let window = |used_pct, resets_at, window_secs| crate::auto_route::Window {
            used_pct,
            resets_at,
            window_secs,
        };
        for engine in ["claude-code", "codex"] {
            let read = Reading::from_windows(
                &[
                    window(20.0, NOW + 86_400, 604_800),
                    window(100.0, NOW + 3_600, 18_000),
                ],
                NOW,
                3.0,
            );
            limits::global().settle(engine, Ok(vec![(String::new(), read)]), NOW);
        }
        let status = agents.engines_view().await.unwrap();
        let shown: Vec<_> = status
            .engines
            .iter()
            .filter(|r| ["claude-code", "codex"].contains(&r.engine.as_str()))
            .map(|r| (r.engine.clone(), r.limits[0].out, r.limits[0].remaining_pct))
            .collect();
        assert!(shown.iter().all(|(_, out, _)| *out), "{shown:?}");
    }
}
