use super::*;
use contracts::engines::{
    EngineLimit, EnginePick, EngineRow, EngineSessions, EngineWait, EnginesStatus, SetEngineOn,
    SetEngineOrder,
};

const WEEK_SECS: i64 = 7 * 24 * 60 * 60;
const STALE_SECS: i64 = 5 * 60;

fn plan_of(engine: &str) -> &'static str {
    match models::adapter(Some(engine)) {
        Ok(models::Adapter::ClaudeCode) => "Claude subscription",
        Ok(models::Adapter::Codex) => "ChatGPT plan",
        Ok(models::Adapter::Agy) => "Google AI plan",
        _ => "Free models",
    }
}

fn installed(engine: &str) -> bool {
    let bin = match models::adapter(Some(engine)) {
        Ok(models::Adapter::ClaudeCode) => Launcher::BIN,
        Ok(models::Adapter::OpenCode) => opencode::BIN,
        Ok(models::Adapter::Codex) => codex::BIN,
        Ok(models::Adapter::Agy) => agy::BIN,
        Err(_) => return false,
    };
    which::which(bin.chosen()).is_ok()
}

fn limit_label(group: &str, window_secs: i64) -> String {
    let span = if window_secs > 8 * 24 * 60 * 60 {
        "this month"
    } else {
        "this week"
    };
    match group {
        "" => {
            let mut label = span.to_owned();
            label.get_mut(..1).map(str::make_ascii_uppercase);
            label
        }
        own if own == agy::group_of("gemini") => format!("Gemini, {span}"),
        _ => format!("Claude and GPT, {span}"),
    }
}

impl Agents {
    pub(super) fn engines_off(&self) -> Result<Vec<String>, RpcError> {
        self.shared.wiring.engines_off()
    }

    pub(super) fn engine_order(&self) -> Result<Vec<String>, RpcError> {
        Ok(models::ordered(&self.shared.wiring.engine_order()?))
    }

    pub(super) fn engine_label(&self, engine: &str) -> String {
        models::list()
            .engines
            .into_iter()
            .find(|offer| offer.id == engine)
            .map_or_else(|| engine.to_owned(), |offer| offer.label)
    }

    pub(super) fn check_on(&self, engine: Option<&str>) -> Result<(), RpcError> {
        match engine {
            Some(id) if id != models::AUTO && self.engines_off()?.iter().any(|off| off == id) => {
                Err(RpcError::conflict(format!(
                    "{} is turned off in Settings › Engines.",
                    self.engine_label(id)
                )))
            }
            _ => Ok(()),
        }
    }

    pub(super) fn startable(&self) -> Result<impl Fn(&str) -> bool + use<>, RpcError> {
        let off = self.engines_off()?;
        Ok(move |id: &str| !off.iter().any(|own| own == id) && installed(id))
    }

    fn pick_of(
        &self,
        startable: &dyn Fn(&str) -> bool,
    ) -> Result<(Option<EnginePick>, Option<EngineWait>), RpcError> {
        let history = self
            .shared
            .rail()
            .route_history(auto_route::WorkClass::Fix.name(), self.now())?;
        let candidates = models::auto_candidates(startable, &history, limits::global());
        let order = self.engine_order()?;
        match auto_route::auto_route(auto_route::WorkClass::Fix, &order, &candidates) {
            Ok(routed) => {
                let Some(pick) = candidates.get(routed.index) else {
                    return Ok((None, None));
                };
                let free = pick.tier == auto_route::Tier::Free;
                let label = if free {
                    format!("{} free models", self.engine_label(&pick.engine))
                } else {
                    self.engine_label(&pick.engine)
                };
                let span = limit_label(
                    "",
                    limits::global()
                        .groups(&pick.engine)
                        .first()
                        .map_or(0, |(_, r)| r.window_secs),
                );
                let span = span.to_lowercase().replace("this ", "");
                let why = if free {
                    "Every plan is out, and free models have no limit.".to_owned()
                } else if pick.tier == auto_route::Tier::Unread {
                    "Its limit has not been read yet.".to_owned()
                } else if order.last() == Some(&pick.engine) && order.len() > 1 {
                    "Every other engine is out or off.".to_owned()
                } else {
                    format!(
                        "First in your order, with {:.0}% of its {span} left.",
                        pick.headroom.remaining_pct
                    )
                };
                Ok((
                    Some(EnginePick {
                        engine: pick.engine.clone(),
                        label,
                        why,
                    }),
                    None,
                ))
            }
            Err(_) => {
                let wait = candidates
                    .iter()
                    .min_by_key(|candidate| candidate.headroom.resets_at)
                    .filter(|candidate| candidate.headroom.resets_at != i64::MAX)
                    .map(|candidate| EngineWait {
                        engine: candidate.engine.clone(),
                        label: self.engine_label(&candidate.engine),
                        back: candidate.headroom.resets_at,
                    });
                Ok((None, wait))
            }
        }
    }

    pub(super) fn engines_view(&self) -> Result<EnginesStatus, RpcError> {
        let off = self.engines_off()?;
        let now = self.now();
        let global = limits::global();
        let order = self.engine_order()?;
        let mut offers: Vec<_> = models::list()
            .engines
            .into_iter()
            .filter(|o| o.id != models::AUTO)
            .collect();
        offers.sort_by_key(|offer| {
            order
                .iter()
                .position(|own| own == &offer.id)
                .unwrap_or(order.len())
        });
        let mut rows = Vec::new();
        for offer in offers {
            let installed = installed(&offer.id);
            let free = offer.id == opencode::engine().0;
            let groups = global.groups(&offer.id);
            let failed = global.failed(&offer.id);
            if installed
                && global.reads(&offer.id)
                && (groups.is_empty()
                    || failed
                    || groups
                        .iter()
                        .any(|(_, r)| r.read_at.is_some_and(|at| now - at > STALE_SECS)))
            {
                global.refresh(&offer.id);
            }
            let limits = groups
                .iter()
                .map(|(group, reading)| {
                    let left = reading.headroom.remaining_pct.clamp(0.0, 100.0).round();
                    EngineLimit {
                        label: limit_label(group, reading.window_secs),
                        remaining_pct: left as u8,
                        resets_at: reading.headroom.resets_at,
                        out: left <= 0.0,
                    }
                })
                .collect();
            rows.push(EngineRow {
                plan: plan_of(&offer.id).to_owned(),
                on: !off.iter().any(|own| own == &offer.id),
                read_at: groups.iter().filter_map(|(_, r)| r.read_at).max(),
                engine: offer.id,
                label: offer.label,
                installed,
                free,
                limits,
                failed,
            });
        }
        let startable = self.startable()?;
        let (pick, wait) = self.pick_of(&startable)?;
        let sessions = self
            .shared
            .wiring
            .starts_since(now - WEEK_SECS)?
            .into_iter()
            .map(|(engine, count)| EngineSessions { engine, count })
            .collect::<Vec<_>>();
        let sessions = rows
            .iter()
            .map(|row| EngineSessions {
                engine: row.engine.clone(),
                count: sessions
                    .iter()
                    .find(|own| own.engine == row.engine)
                    .map_or(0, |own| own.count),
            })
            .collect();
        Ok(EnginesStatus {
            pick,
            wait,
            read_at: rows.iter().filter_map(|row| row.read_at).max(),
            engines: rows,
            sessions,
        })
    }

    pub(super) async fn engines_set_on(&self, ctx: &Ctx, p: SetEngineOn) -> Result<(), RpcError> {
        if p.engine == models::AUTO {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "Automatic is not an engine to turn on or off",
            ));
        }
        models::check_engine(Some(&p.engine))?;
        self.shared.wiring.set_engine_off(&p.engine, !p.on)?;
        ctx.touch(contracts::Verb::Wrote, &format!("engines:{}", p.engine))?;
        Ok(())
    }

    pub(super) async fn engines_set_order(
        &self,
        ctx: &Ctx,
        p: SetEngineOrder,
    ) -> Result<(), RpcError> {
        for engine in &p.order {
            if engine == models::AUTO {
                return Err(RpcError::new(
                    code::INVALID_PARAMS,
                    "Automatic is not an engine to order",
                ));
            }
            models::check_engine(Some(engine))?;
        }
        self.shared
            .wiring
            .set_engine_order(&models::ordered(&p.order))?;
        ctx.touch(contracts::Verb::Wrote, "engines:order")?;
        Ok(())
    }

    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    pub(super) async fn engines_read(&self, _ctx: &Ctx) -> Result<EnginesStatus, RpcError> {
        let global = limits::global();
        global.refresh_all();
        let waiting = Arc::clone(global);
        let _ = tokio::task::spawn_blocking(move || {
            waiting.wait_idle(limits::BOUND + std::time::Duration::from_secs(1));
        })
        .await;
        self.engines_view()
    }
}
