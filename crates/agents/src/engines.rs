use super::*;
use contracts::engines::{
    EngineLimit, EnginePick, EngineRow, EngineSessions, EngineSignIn, EngineWait, EngineWhy,
    EnginesStatus, SetEngineOn, SetEngineOrder,
};

const WEEK_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const STALE_SECS: i64 = 5 * 60;

fn plan_of(engine: &str) -> &'static str {
    match models::adapter(Some(engine)) {
        Ok(models::Adapter::ClaudeCode) => "Claude subscription",
        Ok(models::Adapter::Codex) => "ChatGPT plan",
        Ok(models::Adapter::Agy) => "Google AI plan",
        _ => "Free models",
    }
}

fn bin_of(engine: &str) -> Option<launch_files::Bin> {
    match models::adapter(Some(engine)) {
        Ok(models::Adapter::ClaudeCode) => Some(Launcher::BIN),
        Ok(models::Adapter::OpenCode) => Some(opencode::BIN),
        Ok(models::Adapter::Codex) => Some(codex::BIN),
        Ok(models::Adapter::Agy) => Some(agy::BIN),
        Err(_) => None,
    }
}

fn installed(engine: &str) -> bool {
    bin_of(engine).is_some_and(|bin| which::which(bin.chosen()).is_ok())
}

fn install_url(engine: &str) -> &'static str {
    match models::adapter(Some(engine)) {
        Ok(models::Adapter::ClaudeCode) => claude_code::INSTALL_URL,
        Ok(models::Adapter::Codex) => codex::INSTALL_URL,
        Ok(models::Adapter::Agy) => agy::INSTALL_URL,
        _ => opencode::INSTALL_URL,
    }
}

fn sign_in_args(engine: &str) -> Vec<&'static str> {
    match models::adapter(Some(engine)) {
        Ok(models::Adapter::ClaudeCode) => claude_code::SIGN_IN.to_vec(),
        Ok(models::Adapter::Codex) => codex::SIGN_IN.to_vec(),
        Ok(models::Adapter::Agy) => agy::SIGN_IN.to_vec(),
        _ => opencode::SIGN_IN.to_vec(),
    }
}

fn sign_in_argv(engine: &str) -> Option<Vec<String>> {
    let bin = which::which(bin_of(engine)?.chosen()).ok()?;
    let mut argv = vec![bin.to_string_lossy().into_owned()];
    argv.extend(sign_in_args(engine).into_iter().map(str::to_owned));
    Some(argv)
}

fn limit_label(group: &str, window_secs: i64) -> String {
    const DAY: i64 = 24 * 60 * 60;
    let span = if window_secs > 0 && window_secs < DAY {
        let hours = (window_secs + 1800) / 3600;
        format!("{hours} hours")
    } else if window_secs > 8 * DAY {
        "this month".to_owned()
    } else {
        "this week".to_owned()
    };
    match group {
        "" => {
            let mut label = span;
            label.get_mut(..1).map(str::make_ascii_uppercase);
            label
        }
        own if own == agy::group_of("gemini") => format!("Gemini, {span}"),
        own if own == agy::group_of("claude") => format!("Claude and GPT, {span}"),
        _ => format!("{group}, {span}"),
    }
}

fn failure_words(reason: &str) -> Option<String> {
    let words = match reason {
        "command missing" => return None,
        own if own.starts_with("no answer within") => "no answer in time",
        "no weekly line" | "no bucket" | "no window" => "no limit in its answer",
        "non-zero exit" => "it stopped with an error",
        _ => "an answer roundup can't read",
    };
    Some(words.to_owned())
}

fn default_limits(engine: &str) -> Vec<(String, i64)> {
    const WEEK: i64 = 7 * 24 * 60 * 60;
    match models::adapter(Some(engine)) {
        Ok(models::Adapter::ClaudeCode) => vec![(String::new(), WEEK)],
        Ok(models::Adapter::Codex) => vec![(String::new(), 30 * 24 * 60 * 60)],
        Ok(models::Adapter::Agy) => vec![
            (agy::group_of("gemini").to_owned(), WEEK),
            (agy::group_of("claude").to_owned(), WEEK),
        ],
        _ => Vec::new(),
    }
}

fn pick_facts(
    order: &[String],
    candidates: &[auto_route::Candidate],
    pick: &auto_route::Candidate,
    now: i64,
    failed: &dyn Fn(&str) -> bool,
    signed_out: &dyn Fn(&str) -> bool,
    label: &dyn Fn(&str) -> String,
) -> (EngineWhy, Option<String>) {
    let skipped = order
        .iter()
        .take_while(|engine| **engine != pick.engine)
        .find_map(|engine| {
            let own: Vec<_> = candidates.iter().filter(|c| &c.engine == engine).collect();
            let spent = !own.is_empty()
                && own
                    .iter()
                    .all(|c| !auto_route::has_headroom(auto_route::WorkClass::Fix, c, now));
            spent.then(|| EngineWhy::Skipped {
                label: label(engine),
                reserved: own.iter().any(|c| auto_route::is_reserved(c, now)),
                until: own
                    .iter()
                    .filter_map(|c| {
                        auto_route::blocking_resets_at(auto_route::WorkClass::Fix, c, now)
                    })
                    .min()
                    .unwrap_or(0),
            })
        });
    let why = if pick.tier == auto_route::Tier::Free {
        EngineWhy::Free
    } else if let Some(skipped) = skipped {
        skipped
    } else if signed_out(&pick.engine) {
        EngineWhy::SignedOut
    } else if failed(&pick.engine) {
        EngineWhy::Failed
    } else if pick.tier == auto_route::Tier::Unread {
        EngineWhy::Unread
    } else {
        EngineWhy::First {
            remaining_pct: auto_route::remaining_pct(pick, now)
                .clamp(0.0, 100.0)
                .round() as u8,
        }
    };
    let rest: Vec<_> = candidates
        .iter()
        .filter(|c| c.engine != pick.engine)
        .cloned()
        .collect();
    let next = auto_route::auto_route(auto_route::WorkClass::Fix, order, &rest, now)
        .ok()
        .and_then(|routed| rest.get(routed.index))
        .map(|c| label(&c.engine));
    (why, next)
}

fn reserved_of(limits: &[EngineLimit]) -> bool {
    let floor = auto_route::WorkClass::Fix.reserve_floor();
    let known: Vec<_> = limits.iter().filter(|limit| limit.known).collect();
    !known.is_empty()
        && known.iter().any(|limit| !limit.out)
        && known
            .iter()
            .all(|limit| f64::from(limit.remaining_pct) / 100.0 <= floor)
}

fn runs_out_at(reading: &auto_route::Reading, now_read: i64) -> Option<i64> {
    let remaining = reading.headroom.remaining_pct;
    let used = 100.0 - remaining;
    let window = reading.window_secs as f64;
    let start = (reading.headroom.resets_at - reading.window_secs) as f64;
    let elapsed = now_read as f64 - start;
    if remaining <= 0.0 || used <= 0.0 || window <= 0.0 || elapsed < window * 0.05 {
        return None;
    }
    let at = now_read as f64 + remaining * elapsed / used;
    (at < reading.headroom.resets_at as f64).then_some(at.round() as i64)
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

    pub(super) fn check_installed(&self, engine: Option<&str>) -> Result<(), RpcError> {
        match engine {
            Some(id) if id != models::AUTO && !installed(id) => Err(RpcError::conflict(format!(
                "{} is not installed.",
                self.engine_label(id)
            ))),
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
        history: &models::History,
    ) -> Result<(Option<EnginePick>, Option<EngineWait>), RpcError> {
        let candidates = models::auto_candidates(startable, history, limits::global());
        let order = self.engine_order()?;
        let now = limits::global().now();
        match auto_route::auto_route(auto_route::WorkClass::Fix, &order, &candidates, now) {
            Ok(routed) => {
                let Some(pick) = candidates.get(routed.index) else {
                    return Ok((None, None));
                };
                let (why, next) = pick_facts(
                    &order,
                    &candidates,
                    pick,
                    now,
                    &|engine| limits::global().failed(engine).is_some(),
                    &|engine| limits::global().signed_in(engine) == Some(false),
                    &|engine| self.engine_label(engine),
                );
                Ok((
                    Some(EnginePick {
                        engine: pick.engine.clone(),
                        label: self.engine_label(&pick.engine),
                        why,
                        next,
                    }),
                    None,
                ))
            }
            Err(_) => {
                let wait =
                    auto_route::earliest_blocker(auto_route::WorkClass::Fix, &candidates, now)
                        .filter(|(_, until)| *until != i64::MAX)
                        .and_then(|(index, until)| {
                            let candidate = candidates.get(index)?;
                            Some(EngineWait {
                                engine: candidate.engine.clone(),
                                label: self.engine_label(&candidate.engine),
                                back: until,
                            })
                        });
                Ok((None, wait))
            }
        }
    }

    pub(super) async fn engines_view(&self) -> Result<EnginesStatus, RpcError> {
        let now = self.now();
        let history = self
            .shared
            .on_state(crate::core::here!(), move |state| {
                state
                    .rail()
                    .route_history(auto_route::WorkClass::Fix.name(), now)
            })
            .await?;
        let off = self.engines_off()?;
        let global = limits::global();
        let now = global.now();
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
            let signed_out = global.signed_in(&offer.id) == Some(false);
            let due = global.check_due(&offer.id, STALE_SECS);
            let read_due = groups.is_empty()
                || failed.is_some()
                || groups.iter().any(|(_, r)| {
                    r.read_at.is_some_and(|at| now - at > STALE_SECS)
                        || r.windows.iter().any(|w| w.resets_at <= now)
                });
            if installed && global.reads(&offer.id) && (due || (!signed_out && read_due)) {
                global.refresh(&offer.id);
            }
            let mut limits: std::collections::BTreeMap<String, EngineLimit> = groups
                .iter()
                .map(|(group, reading)| {
                    let (shown, resets_at, window_secs) = reading.shown(now);
                    let left = shown.clamp(0.0, 100.0).round();
                    (
                        group.clone(),
                        EngineLimit {
                            label: limit_label(group, window_secs),
                            known: true,
                            remaining_pct: left as u8,
                            resets_at,
                            out: left <= 0.0,
                            runs_out_at: reading
                                .read_at
                                .and_then(|read_at| runs_out_at(reading, read_at)),
                        },
                    )
                })
                .collect();
            if global.reads(&offer.id) {
                let kept = global.kept_names(&offer.id);
                let names = if kept.is_empty() {
                    default_limits(&offer.id)
                } else {
                    kept
                };
                for (group, window_secs) in names {
                    limits.entry(group.clone()).or_insert_with(|| EngineLimit {
                        label: limit_label(&group, window_secs),
                        known: false,
                        remaining_pct: 0,
                        resets_at: 0,
                        out: false,
                        runs_out_at: None,
                    });
                }
            }
            let limits: Vec<EngineLimit> = limits.into_values().collect();
            let reserved = reserved_of(&limits);
            let models = offer
                .models
                .iter()
                .filter(|model| offer.id != opencode::engine().0 || opencode::is_free(&model.id))
                .map(|model| model.label.clone())
                .collect();
            let (signed_in, install_url) = (
                global.signed_in(&offer.id),
                install_url(&offer.id).to_owned(),
            );
            rows.push(EngineRow {
                plan: plan_of(&offer.id).to_owned(),
                on: !off.iter().any(|own| own == &offer.id),
                read_at: groups.iter().filter_map(|(_, r)| r.read_at).max(),
                engine: offer.id,
                label: offer.label,
                installed,
                free,
                limits,
                failed: failed.as_deref().and_then(failure_words),
                reserved,
                models,
                signed_in,
                install_url,
            });
        }
        let startable = self.startable()?;
        let (pick, wait) = self.pick_of(&startable, &history)?;
        let starts = self.shared.wiring.starts_since(self.now() - WEEK_MS).ok();
        let sessions = rows
            .iter()
            .map(|row| EngineSessions {
                engine: row.engine.clone(),
                count: starts.as_ref().map(|starts| {
                    starts
                        .iter()
                        .find(|(engine, _)| *engine == row.engine)
                        .map_or(0, |(_, count)| *count)
                }),
            })
            .collect();
        Ok(EnginesStatus {
            pick,
            wait,
            read_at: rows.iter().filter_map(|row| row.read_at).max(),
            engines: rows,
            sessions,
            counting_since: self.shared.wiring.counting_since().ok().flatten(),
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

    pub(super) async fn engines_sign_in(
        &self,
        ctx: &Ctx,
        p: EngineSignIn,
    ) -> Result<contracts::terminal::Opened, RpcError> {
        models::check_engine(Some(&p.engine))?;
        if p.engine == models::AUTO {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "Automatic is not an engine to sign in to",
            ));
        }
        let Some(argv) = sign_in_argv(&p.engine) else {
            return Err(RpcError::conflict(format!(
                "{} is not installed.",
                self.engine_label(&p.engine)
            )));
        };
        let (cols, rows) = self.default_terminal_size();
        let cwd = self.project_dir().to_string_lossy().into_owned();
        let spawned = self
            .shared
            .terminals
            .spawn_owned(
                TerminalSpawn {
                    cwd: cwd.clone(),
                    command: Some(argv),
                    env: std::collections::BTreeMap::new(),
                    unset: Vec::new(),
                    cols,
                    rows,
                    machine: None,
                },
                &cwd,
            )
            .await?;
        self.check_after_exit(&spawned.id, &p.engine);
        ctx.touch(contracts::Verb::Wrote, &format!("engines:{}", p.engine))?;
        Ok(contracts::terminal::Opened {
            terminal_id: spawned.id,
        })
    }

    fn check_after_exit(&self, terminal: &str, engine: &str) {
        let Ok(mut events) = self.shared.terminals.subscribe(terminal) else {
            limits::global().check_again(engine);
            return;
        };
        let engine = engine.to_owned();
        tokio::spawn(async move {
            loop {
                match events.recv().await {
                    Ok(event) if matches!(*event, EventData::TerminalExited(_)) => break,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => break,
                    Ok(_) => {}
                }
            }
            limits::global().check_again(&engine);
        });
    }

    pub(super) async fn engines_read(&self, _ctx: &Ctx) -> Result<EnginesStatus, RpcError> {
        let global = limits::global();
        global.refresh_all();
        let waiting = Arc::clone(global);
        let _ = crate::lane::unlaned()
            .joined(move || {
                waiting.wait_idle(limits::SLOW_BOUND + std::time::Duration::from_secs(1));
            })
            .await;
        self.engines_view().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use auto_route::{Candidate, Outcomes, QuotaHeadroom, Reading, Tier};

    fn cand(engine: &str, tier: Tier, pct: f64, resets_at: i64) -> Candidate {
        Candidate {
            engine: engine.into(),
            model: "m".into(),
            effort: "medium".into(),
            tier,
            headroom: QuotaHeadroom {
                remaining_pct: pct,
                resets_at,
                cost_weight: 1.0,
            },
            burn_ratio: 1.0,
            windows: Vec::new(),
            exhausted_until: None,
            last_resort: false,
            outcomes: Outcomes::default(),
        }
    }

    fn order() -> Vec<String> {
        ["a", "b", "c", "free"].map(str::to_owned).to_vec()
    }

    fn facts(candidates: &[Candidate], failed: &[&str]) -> (EngineWhy, Option<String>) {
        facts_signed_out(candidates, failed, &[])
    }

    fn facts_signed_out(
        candidates: &[Candidate],
        failed: &[&str],
        signed_out: &[&str],
    ) -> (EngineWhy, Option<String>) {
        let routed = auto_route::auto_route(auto_route::WorkClass::Fix, &order(), candidates, 0)
            .expect("a pick");
        let pick = candidates.get(routed.index).expect("the picked candidate");
        pick_facts(
            &order(),
            candidates,
            pick,
            0,
            &|engine| failed.contains(&engine),
            &|engine| signed_out.contains(&engine),
            &|engine| engine.to_uppercase(),
        )
    }

    #[test]
    fn egp1_why_follows_the_table_in_order() {
        let sub = |engine, pct| cand(engine, Tier::Subscription, pct, 900);
        let first = [sub("a", 91.4), sub("b", 80.0)];
        assert_eq!(facts(&first, &[]).0, EngineWhy::First { remaining_pct: 91 });
        let unread = [cand("a", Tier::Unread, 100.0, i64::MAX)];
        assert_eq!(facts(&unread, &[]).0, EngineWhy::Unread);
        assert_eq!(facts(&unread, &["a"]).0, EngineWhy::Failed);
        assert_eq!(facts(&first, &["a"]).0, EngineWhy::Failed);
        let free = [sub("a", 0.0), cand("free", Tier::Free, 100.0, i64::MAX)];
        assert_eq!(facts(&free, &["free"]).0, EngineWhy::Free);
        let skipped = [sub("a", 0.0), cand("b", Tier::Unread, 100.0, i64::MAX)];
        assert!(matches!(
            facts(&skipped, &["b"]).0,
            EngineWhy::Skipped { .. }
        ));
    }

    #[test]
    fn egp1_skipped_names_the_first_engine_passed_over() {
        let pool = [
            cand("a", Tier::Subscription, 0.0, 700),
            cand("b", Tier::Subscription, 4.0, 800),
            cand("c", Tier::Subscription, 60.0, 900),
        ];
        assert_eq!(
            facts(&pool, &[]).0,
            EngineWhy::Skipped {
                label: "A".into(),
                reserved: false,
                until: 700
            }
        );
        let reserved = [pool[1].clone(), pool[2].clone()];
        assert_eq!(
            facts(&reserved, &[]).0,
            EngineWhy::Skipped {
                label: "B".into(),
                reserved: true,
                until: 800
            }
        );
    }

    #[test]
    fn egp1_an_engine_that_is_off_or_missing_is_not_skipped() {
        let pool = [cand("c", Tier::Subscription, 60.0, 900)];
        assert_eq!(facts(&pool, &[]).0, EngineWhy::First { remaining_pct: 60 });
    }

    #[test]
    fn egp2_next_is_the_engine_picked_without_the_pick() {
        let pool = [
            cand("a", Tier::Subscription, 90.0, 900),
            cand("b", Tier::Subscription, 90.0, 900),
            cand("free", Tier::Free, 100.0, i64::MAX),
        ];
        assert_eq!(facts(&pool, &[]).1.as_deref(), Some("B"));
        assert_eq!(facts(&pool[1..], &[]).1.as_deref(), Some("FREE"));
    }

    #[test]
    fn egp2_next_is_null_when_nothing_else_can_start() {
        let pool = [
            cand("a", Tier::Subscription, 90.0, 900),
            cand("b", Tier::Subscription, 0.0, 900),
        ];
        assert_eq!(facts(&pool, &[]).1, None);
    }

    #[test]
    fn egp3_each_failed_read_says_its_cause_in_words() {
        let said = |reason| failure_words(reason);
        assert_eq!(
            said("no answer within 30s").as_deref(),
            Some("no answer in time")
        );
        assert_eq!(
            said("no weekly line").as_deref(),
            Some("no limit in its answer")
        );
        assert_eq!(
            said("unreadable").as_deref(),
            Some("an answer roundup can't read")
        );
        assert_eq!(
            said("non-zero exit").as_deref(),
            Some("it stopped with an error")
        );
        assert_eq!(said("command missing"), None);
    }

    fn reading(remaining: f64, resets_at: i64, window: i64) -> Reading {
        let mut reading = Reading::unknown(1.0);
        reading.headroom.remaining_pct = remaining;
        reading.headroom.resets_at = resets_at;
        reading.window_secs = window;
        reading
    }

    #[test]
    fn egp4_runs_out_at_follows_the_sum() {
        let r = reading(20.0, 10_000, 10_000);
        assert_eq!(runs_out_at(&r, 4_000), Some(5_000));
        let slow = reading(95.0, 10_000, 10_000);
        assert_eq!(runs_out_at(&slow, 4_000), None);
    }

    #[test]
    fn egp4_runs_out_at_is_null_in_every_listed_case() {
        assert_eq!(runs_out_at(&reading(0.0, 10_000, 10_000), 4_000), None);
        assert_eq!(runs_out_at(&reading(100.0, 10_000, 10_000), 4_000), None);
        assert_eq!(runs_out_at(&reading(50.0, 10_000, 10_000), 400), None);
        assert_eq!(runs_out_at(&reading(50.0, 10_000, 0), 4_000), None);
    }

    #[test]
    fn egp6_a_five_hour_window_is_named_5_hours() {
        assert_eq!(limit_label("", 5 * 3600), "5 hours");
        assert_eq!(limit_label("", 3 * 3600), "3 hours");
        assert_eq!(
            limit_label(agy::group_of("gemini"), 5 * 3600),
            "Gemini, 5 hours"
        );
        assert_eq!(limit_label("", 7 * 86_400), "This week");
        assert_eq!(limit_label("", 86_400), "This week");
        assert_eq!(limit_label("", 30 * 86_400), "This month");
    }

    fn limit(pct: u8, out: bool) -> EngineLimit {
        EngineLimit {
            label: String::new(),
            known: true,
            remaining_pct: pct,
            resets_at: 0,
            out,
            runs_out_at: None,
        }
    }

    #[test]
    fn egp7_an_engine_at_the_reserve_is_reserved() {
        assert!(reserved_of(&[limit(5, false), limit(3, false)]));
        assert!(reserved_of(&[limit(4, false), limit(0, true)]));
        assert!(!reserved_of(&[limit(5, false), limit(40, false)]));
    }

    #[test]
    fn egp7_an_engine_that_is_out_is_not_reserved() {
        assert!(!reserved_of(&[limit(0, true)]));
        assert!(!reserved_of(&[]));
    }

    #[test]
    fn egp9_signed_out_follows_skipped_in_the_why_order() {
        let sub = |engine, pct| cand(engine, Tier::Subscription, pct, 900);
        let pool = [sub("a", 90.0), sub("b", 80.0)];
        assert_eq!(facts_signed_out(&pool, &[], &["a"]).0, EngineWhy::SignedOut);
        assert_eq!(
            facts_signed_out(&pool, &["a"], &["a"]).0,
            EngineWhy::SignedOut
        );
        let passed = [sub("a", 0.0), sub("b", 80.0)];
        assert!(matches!(
            facts_signed_out(&passed, &[], &["b"]).0,
            EngineWhy::Skipped { .. }
        ));
        let free = [sub("a", 0.0), cand("free", Tier::Free, 100.0, i64::MAX)];
        assert_eq!(facts_signed_out(&free, &[], &["free"]).0, EngineWhy::Free);
    }

    fn checked(answer: Option<bool>) -> Arc<limits::Limits> {
        let checker: limits::Checker = Arc::new(move || answer);
        let reader: limits::Reader = Arc::new(|_| {
            Ok(vec![(
                String::new(),
                Reading::from_windows(
                    &[auto_route::Window {
                        used_pct: 10.0,
                        resets_at: 1000,
                        window_secs: 500,
                    }],
                    0,
                    1.0,
                ),
            )])
        });
        let limits = limits::Limits::with_checks(vec![("e", reader)], vec![("e", checker)]);
        limits.set_now(0);
        limits
    }

    fn settled(limits: &Arc<limits::Limits>) {
        limits.refresh("e");
        limits.wait_idle(std::time::Duration::from_secs(5));
    }

    #[test]
    fn egp9_signed_in_is_true_false_or_null_by_the_rules() {
        for (answer, said) in [(Some(false), Some(false)), (None, Some(true))] {
            let limits = checked(answer);
            assert_eq!(limits.signed_in("e"), None);
            settled(&limits);
            assert_eq!(limits.signed_in("e"), said);
        }
        let plain = limits::Limits::new(vec![]);
        assert_eq!(plain.signed_in("opencode"), None);
    }

    #[test]
    fn egp9_a_good_limit_read_proves_signed_in() {
        let limits = checked(Some(true));
        settled(&limits);
        assert_eq!(limits.signed_in("e"), Some(true));
        let unchecked = checked(None);
        settled(&unchecked);
        assert_eq!(unchecked.signed_in("e"), Some(true));
        assert!(!unchecked.groups("e").is_empty());
    }

    #[test]
    fn egp9_a_failed_check_is_null_never_false() {
        let checker: limits::Checker = Arc::new(|| None);
        let reader: limits::Reader = Arc::new(|_| Err("unreadable".to_owned()));
        let limits = limits::Limits::with_checks(vec![("e", reader)], vec![("e", checker)]);
        settled(&limits);
        assert_eq!(limits.signed_in("e"), None);
        let missing = limits::run(
            std::ffi::OsStr::new("/nonexistent/roundup-bin"),
            &[],
            "",
            limits::never,
            std::time::Duration::from_secs(1),
        );
        assert_eq!(missing, Err("command missing".to_owned()));
    }

    #[test]
    fn egp9_a_signed_out_engine_is_not_read_and_keeps_its_limits() {
        let limits = checked(Some(false));
        let good = Reading::from_windows(
            &[auto_route::Window {
                used_pct: 40.0,
                resets_at: 1000,
                window_secs: 500,
            }],
            0,
            1.0,
        );
        limits.settle("e", Ok(vec![(String::new(), good)]), 7);
        limits.settle("e", Err("hung".into()), 8);
        assert!(limits.failed("e").is_some());
        settled(&limits);
        assert_eq!(limits.signed_in("e"), Some(false));
        assert_eq!(limits.failed("e"), None);
        let kept = limits.groups("e");
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].1.read_at, Some(7));
        assert!(!limits.check_due("e", 300));
    }

    #[test]
    fn egp9_automatic_picks_the_same_engine_signed_in_or_out() {
        let order = order();
        let pool = [
            cand("a", Tier::Subscription, 90.0, 900),
            cand("b", Tier::Subscription, 95.0, 900),
        ];
        let route = || {
            auto_route::auto_route(auto_route::WorkClass::Fix, &order, &pool, 0)
                .unwrap()
                .index
        };
        let signed_in = route();
        let limits = checked(Some(false));
        settled(&limits);
        assert_eq!(limits.signed_in("e"), Some(false));
        assert_eq!(route(), signed_in);
        assert_eq!(pool[signed_in].engine, "a");
    }

    #[test]
    fn egp10_each_engine_runs_its_own_sign_in_command() {
        assert_eq!(sign_in_args("claude-code"), ["auth", "login"]);
        assert_eq!(sign_in_args("codex"), ["login"]);
        assert_eq!(sign_in_args("agy"), ["login"]);
        assert_eq!(sign_in_args("opencode"), ["auth", "login"]);
    }

    #[test]
    fn egp10_the_terminal_ending_makes_the_next_status_check_again() {
        let limits = checked(Some(false));
        settled(&limits);
        assert!(!limits.check_due("e", 300));
        limits.check_again("e");
        assert!(limits.check_due("e", 300));
    }

    #[test]
    fn egp11_every_row_has_its_makers_install_page() {
        assert_eq!(
            install_url("claude-code"),
            "https://code.claude.com/docs/en/setup"
        );
        assert_eq!(
            install_url("codex"),
            "https://developers.openai.com/codex/cli"
        );
        assert_eq!(install_url("agy"), "https://antigravity.google/download");
        assert_eq!(install_url("opencode"), "https://opencode.ai/docs");
    }

    #[test]
    fn egp1_pick_why_uses_picked_group_and_burst_reset_and_opus_label() {
        assert_eq!(
            limit_label(claude_code::OPUS, 7 * 86_400),
            "Opus, this week"
        );
        assert_eq!(STALE_SECS, 300);
        assert_eq!(WEEK_MS, 7 * 24 * 60 * 60 * 1000);
        let week = 7 * 24 * 60 * 60;
        let burst_gated = Candidate {
            windows: vec![
                auto_route::Window {
                    used_pct: 20.0,
                    resets_at: 9_000,
                    window_secs: week,
                },
                auto_route::Window {
                    used_pct: 98.0,
                    resets_at: 500,
                    window_secs: 5 * 3600,
                },
            ],
            ..cand("a", Tier::Subscription, 80.0, 9_000)
        };
        let pool = [
            burst_gated,
            Candidate {
                windows: vec![auto_route::Window {
                    used_pct: 85.0,
                    resets_at: week / 2,
                    window_secs: week,
                }],
                ..cand("b", Tier::Subscription, 15.0, week / 2)
            },
            Candidate {
                windows: vec![auto_route::Window {
                    used_pct: 15.0,
                    resets_at: week / 2,
                    window_secs: week,
                }],
                ..cand("b", Tier::Subscription, 85.0, week / 2)
            },
        ];
        assert_eq!(
            facts(&pool, &[]).0,
            EngineWhy::Skipped {
                label: "A".into(),
                reserved: true,
                until: 500,
            }
        );
        assert_eq!(
            facts(&pool[1..], &[]).0,
            EngineWhy::First { remaining_pct: 85 }
        );
    }
}
