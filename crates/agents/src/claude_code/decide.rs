use serde::{Deserialize, de::DeserializeOwned};

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use contracts::decide::Answer;
use contracts::extension::DecideVerdict;

pub(crate) const MIDDLE_CAUSE: &str = "between 0.2 and 0.8";

use super::Launcher;

const LOG_LINES: usize = 200;

pub(super) struct Ask<'a> {
    pub system: &'a str,
    pub schema: &'a str,
    pub input: &'a [u8],
    pub bound: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Point {
    StopJudge,
    Placement,
    StartScreen,
    ScreenAsk,
    PermissionAdvice,
}

impl Point {
    pub fn verdict(self, answers: &[Answer]) -> Result<DecideVerdict, String> {
        match (self, answers) {
            (Self::StopJudge, _) => crate::stop_judge::leaning(answers).map(|(verdict, _)| verdict),
            (Self::PermissionAdvice, _) => crate::permission_advice::advice(answers),
            (
                Self::ScreenAsk,
                [
                    Answer::YesNo {
                        yes, confidence, ..
                    },
                ],
            ) => Ok(screen_verdict(*yes >= 0.5, *confidence)),
            _ => Err("the answer does not fit the question".into()),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::StopJudge => "stopJudge",
            Self::Placement => "placement",
            Self::StartScreen => "startScreen",
            Self::ScreenAsk => "screenAsk",
            Self::PermissionAdvice => "permissionAdvice",
        }
    }
}

fn screen_verdict(asks: bool, confidence: f64) -> DecideVerdict {
    if confidence >= 0.8 && asks {
        DecideVerdict::Asks
    } else if confidence >= 0.8 || confidence <= 0.2 {
        DecideVerdict::Reports
    } else {
        DecideVerdict::Unsure
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Toggles {
    pub stop_judge: bool,
    pub placement: bool,
    pub start_screen: bool,
    pub stop_judge_shadow: bool,
    pub placement_shadow: bool,
    pub start_screen_shadow: bool,
    pub screen_ask: bool,
    pub screen_ask_shadow: bool,
    pub permission_advice: bool,
}

impl Toggles {
    pub fn on_or_shadow(self, point: Point) -> bool {
        self.on(point) || self.shadow(point)
    }

    pub fn on(self, point: Point) -> bool {
        match point {
            Point::StopJudge => self.stop_judge,
            Point::Placement => self.placement,
            Point::StartScreen => self.start_screen,
            Point::ScreenAsk => self.screen_ask,
            Point::PermissionAdvice => self.permission_advice,
        }
    }

    fn shadow(self, point: Point) -> bool {
        match point {
            Point::StopJudge => self.stop_judge_shadow,
            Point::Placement => self.placement_shadow,
            Point::StartScreen => self.start_screen_shadow,
            Point::ScreenAsk => self.screen_ask_shadow,
            Point::PermissionAdvice => false,
        }
    }
}

#[async_trait::async_trait]
pub trait Provider: Send + Sync {
    async fn answer(
        &self,
        point: Point,
        system: &str,
        schema: &str,
        input: &[u8],
        bound: Duration,
    ) -> Result<serde_json::Value, String>;

    async fn decide(
        &self,
        _point: Point,
        _state: String,
        _questions: Vec<contracts::decide::Question>,
        _bound: Duration,
    ) -> Result<Vec<contracts::decide::Answer>, String> {
        Err("typed decide is not implemented by this provider".into())
    }

    fn log(&self) -> Option<PathBuf> {
        None
    }
}

#[derive(Clone, Default)]
pub struct DecideSlot {
    provider: Arc<std::sync::OnceLock<Arc<dyn Provider>>>,
    toggles: Arc<std::sync::RwLock<Toggles>>,
}

const SCREEN_ASK: &str = "Does the screen's last lines ask the user something the user must answer or decide before the work can go on?";

impl DecideSlot {
    pub fn bind(&self, provider: Arc<dyn Provider>) {
        let _ = self.provider.set(provider);
    }

    pub fn publish(&self, toggles: Toggles) {
        *self
            .toggles
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = toggles;
    }

    fn toggles(&self) -> Toggles {
        *self
            .toggles
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[cfg(test)]
    pub(crate) fn hold_toggles(&self) -> std::sync::RwLockWriteGuard<'_, Toggles> {
        self.toggles
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn screen_ask_wanted(&self) -> bool {
        self.provider.get().is_some() && self.toggles().on_or_shadow(Point::ScreenAsk)
    }

    pub(crate) async fn screen_ask(
        &self,
        program_kind: &str,
        input: &[u8],
        bound: Duration,
    ) -> Result<bool, String> {
        let provider = self.provider.get().ok_or("no provider")?;
        let toggles = self.toggles();
        let answer = tokio::time::timeout(
            bound,
            provider.answer(Point::ScreenAsk, SCREEN_ASK, "", input, bound),
        )
        .await
        .unwrap_or_else(|_| Err(format!("no answer in {} seconds", bound.as_secs())));
        if !toggles.screen_ask {
            if let Some(log) = provider.log() {
                let text = answer.map_or_else(|e| format!("error: {e}"), |v| v.to_string());
                append(&log, Point::ScreenAsk, program_kind, &text);
            }
            return Ok(false);
        }
        let answer = answer?;
        let asks = answer.get("asks").and_then(serde_json::Value::as_bool);
        let confidence = answer.get("confidence").and_then(serde_json::Value::as_f64);
        match (asks, confidence) {
            (Some(asks), Some(c)) => match screen_verdict(asks, c) {
                DecideVerdict::Unsure => Err(format!("confidence {c} is {MIDDLE_CAUSE}")),
                verdict => Ok(verdict == DecideVerdict::Asks),
            },
            _ => Err("malformed answer".into()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    On,
    Shadow,
}

#[derive(Clone, Default)]
pub struct Decider {
    toggles: Toggles,
    provider: Option<Arc<dyn Provider>>,
    log: Option<PathBuf>,
    slot: DecideSlot,
}

impl Decider {
    #[must_use]
    pub(crate) fn slotted(slot: DecideSlot) -> Self {
        Self {
            slot,
            ..Self::default()
        }
    }

    fn toggles(&self) -> Toggles {
        if self.provider.is_some() {
            self.toggles
        } else {
            self.slot.toggles()
        }
    }

    pub(crate) fn mode(&self, point: Point) -> Option<Mode> {
        if self.provider.is_none() && self.slot.provider.get().is_none() {
            return None;
        }
        let toggles = self.toggles();
        if toggles.on(point) {
            Some(Mode::On)
        } else if toggles.shadow(point) {
            Some(Mode::Shadow)
        } else {
            None
        }
    }

    pub(crate) fn log_path(&self) -> Option<PathBuf> {
        let provider = self
            .provider
            .clone()
            .or_else(|| self.slot.provider.get().cloned());
        provider
            .and_then(|provider| provider.log())
            .or_else(|| self.log.clone())
    }

    pub(crate) async fn decide_typed(
        &self,
        point: Point,
        state: String,
        questions: Vec<contracts::decide::Question>,
        bound: Duration,
    ) -> Result<Vec<contracts::decide::Answer>, String> {
        let provider = self
            .provider
            .clone()
            .or_else(|| self.slot.provider.get().cloned())
            .ok_or_else(|| "no decide provider".to_owned())?;
        tokio::time::timeout(bound, provider.decide(point, state, questions, bound))
            .await
            .unwrap_or_else(|_| Err(format!("no answer in {} seconds", bound.as_secs())))
    }

    #[must_use]
    pub fn with_provider(
        mut self,
        provider: Arc<dyn Provider>,
        toggles: Toggles,
        log: PathBuf,
    ) -> Self {
        self.provider = Some(provider);
        self.toggles = toggles;
        self.log = Some(log);
        self
    }

    pub(super) fn routed(&self, point: Point) -> Option<(Arc<dyn Provider>, Mode)> {
        let provider = self
            .provider
            .clone()
            .or_else(|| self.slot.provider.get().cloned())?;
        let toggles = self.toggles();
        let mode = if toggles.on(point) {
            Mode::On
        } else if toggles.shadow(point) {
            Mode::Shadow
        } else {
            return None;
        };
        Some((provider, mode))
    }

    pub(super) fn record(
        &self,
        provider: &Arc<dyn Provider>,
        point: Point,
        rules: &str,
        answer: &str,
    ) {
        if let Some(log) = provider.log().or_else(|| self.log.clone()) {
            append(&log, point, rules, answer);
        }
    }

    pub(super) async fn run<T: DeserializeOwned>(
        &self,
        point: Option<Point>,
        launcher: &Launcher,
        project: Option<&Path>,
        ask: Ask<'_>,
    ) -> Result<T, String> {
        let Ask {
            system,
            schema,
            input,
            bound,
        } = ask;
        let built_in = || {
            super::one_shot::run::<serde_json::Value>(
                launcher, project, system, schema, input, bound,
            )
        };
        let typed = |value: serde_json::Value| {
            serde_json::from_value::<T>(value)
                .map_err(|e| format!("invalid structured output: {e}"))
        };
        let provider = self
            .provider
            .clone()
            .or_else(|| self.slot.provider.get().cloned());
        let (Some(point), Some(provider)) = (point, provider) else {
            return typed(built_in().await?);
        };
        let toggles = self.toggles();
        let on = toggles.on(point);
        let shadow = toggles.shadow(point);
        if !on && !shadow {
            return typed(built_in().await?);
        }
        let answer =
            tokio::time::timeout(bound, provider.answer(point, system, schema, input, bound))
                .await
                .unwrap_or_else(|_| Err(format!("no answer in {} seconds", bound.as_secs())));
        if on {
            return confident(answer?).and_then(typed);
        }
        let built_in = built_in().await;
        if let Some(log) = provider.log().or_else(|| self.log.clone()) {
            let verdict = built_in
                .as_ref()
                .map_or_else(|e| format!("error: {e}"), |v| v.to_string());
            let provider_text = answer.map_or_else(|e| format!("error: {e}"), |v| v.to_string());
            append(&log, point, &verdict, &provider_text);
        }
        typed(built_in?)
    }
}

fn confident(mut answer: serde_json::Value) -> Result<serde_json::Value, String> {
    let confidence = answer
        .as_object_mut()
        .and_then(|object| object.remove("confidence"))
        .and_then(|value| value.as_f64());
    match confidence {
        Some(c) if c >= 0.8 || c <= 0.2 => Ok(answer),
        Some(c) => Err(format!("confidence {c} is {MIDDLE_CAUSE}")),
        None => Err("answer holds no confidence".into()),
    }
}

static LOG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn log_beside(path: &Path, point: Point, rules: &str, provider: &str) {
    append(path, point, rules, provider);
}

fn append(path: &Path, point: Point, rules: &str, provider: &str) {
    let _guard = LOG_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    let now = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default();
    let line = format!(
        "{now} {} rules={} provider={}",
        point.name(),
        rules.replace('\n', " "),
        provider.replace('\n', " ")
    );
    let old = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = old.lines().collect();
    let kept = lines.split_at(lines.len().saturating_sub(LOG_LINES - 1)).1;
    let mut text = kept.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    let _ = std::fs::write(path, format!("{text}{line}\n"));
}

#[cfg(all(test, unix))]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Deserialize)]
    struct Answer {
        text: String,
    }

    struct Fake(AtomicUsize);

    #[async_trait::async_trait]
    impl Provider for Fake {
        async fn answer(
            &self,
            _: Point,
            _: &str,
            _: &str,
            _: &[u8],
            _: Duration,
        ) -> Result<serde_json::Value, String> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(serde_json::json!({"text": "provider", "confidence": 0.9}))
        }
    }

    fn launcher(dir: &Path) -> Launcher {
        let bin = dir.join("claude");
        std::fs::write(
            &bin,
            "#!/bin/sh\nprintf '{\"structured_output\":{\"text\":\"haiku\"}}'\n",
        )
        .unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        Launcher::new(
            bin.to_str().unwrap(),
            dir.join("config.json"),
            "rup".into(),
            None,
        )
    }

    async fn ask(decider: &Decider, dir: &Path) -> String {
        decider
            .run::<Answer>(
                Some(Point::StopJudge),
                &launcher(dir),
                None,
                Ask {
                    system: "s",
                    schema: "{}",
                    input: b"in",
                    bound: Duration::from_secs(10),
                },
            )
            .await
            .unwrap()
            .text
    }

    fn with(fake: &Arc<Fake>, toggles: Toggles, dir: &Path) -> Decider {
        Decider::default().with_provider(fake.clone(), toggles, dir.join("decide.log"))
    }

    #[test]
    fn ed3_every_toggle_is_off_by_default() {
        let toggles: Toggles = serde_json::from_str("{}").unwrap();
        for point in [
            Point::StopJudge,
            Point::Placement,
            Point::StartScreen,
            Point::ScreenAsk,
            Point::PermissionAdvice,
        ] {
            assert!(!toggles.on(point) && !toggles.shadow(point));
        }
    }

    #[tokio::test]
    async fn ed2_the_default_provider_is_built_in_haiku() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(ask(&Decider::default(), dir.path()).await, "haiku");
        assert!(!dir.path().join("decide.log").exists());
    }

    #[tokio::test]
    async fn ed3_an_off_point_asks_no_provider() {
        let dir = tempfile::tempdir().unwrap();
        let fake = Arc::new(Fake(AtomicUsize::new(0)));
        let decider = with(&fake, Toggles::default(), dir.path());
        assert_eq!(ask(&decider, dir.path()).await, "haiku");
        assert_eq!(fake.0.load(Ordering::SeqCst), 0);
        assert!(!dir.path().join("decide.log").exists());
    }

    #[tokio::test]
    async fn ed3_shadow_mode_logs_and_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let fake = Arc::new(Fake(AtomicUsize::new(0)));
        let toggles = Toggles {
            stop_judge_shadow: true,
            ..Toggles::default()
        };
        let decider = with(&fake, toggles, dir.path());
        assert_eq!(ask(&decider, dir.path()).await, "haiku");
        assert_eq!(fake.0.load(Ordering::SeqCst), 1);
        let log = std::fs::read_to_string(dir.path().join("decide.log")).unwrap();
        assert_eq!(log.lines().count(), 1);
        assert!(log.contains("stopJudge") && log.contains("haiku") && log.contains("provider"));
    }

    #[tokio::test]
    async fn ed3_turning_the_extension_off_restores_the_built_in_provider() {
        let dir = tempfile::tempdir().unwrap();
        let fake = Arc::new(Fake(AtomicUsize::new(0)));
        let on = Toggles {
            stop_judge: true,
            ..Toggles::default()
        };
        assert_eq!(
            ask(&with(&fake, on, dir.path()), dir.path()).await,
            "provider"
        );
        assert_eq!(ask(&Decider::default(), dir.path()).await, "haiku");
    }

    struct Parts;

    #[async_trait::async_trait]
    impl Provider for Parts {
        async fn answer(
            &self,
            point: Point,
            _: &str,
            _: &str,
            _: &[u8],
            _: Duration,
        ) -> Result<serde_json::Value, String> {
            Ok(match point {
                Point::Placement => {
                    serde_json::json!({"answers": [{"id": "span0", "confidence": 0.1, "probabilities": []}]})
                }
                _ => {
                    serde_json::json!({"text": "next", "confidence": 0.9})
                }
            })
        }
    }

    #[tokio::test]
    async fn ed2_every_typed_call_goes_through_the_decider() {
        use crate::placement::{Guess, GuessRequest, Placement, Request};
        let dir = tempfile::tempdir().unwrap();
        let on = Toggles {
            placement: true,
            start_screen: true,
            ..Toggles::default()
        };
        let decider =
            Decider::default().with_provider(Arc::new(Parts), on, dir.path().join("decide.log"));
        let launcher = launcher(dir.path());
        let guess = launcher.guess().with_decider(decider.clone());
        let request = GuessRequest::new(vec![], vec![]);
        assert_eq!(guess.call(&request).await.unwrap(), "next");
        let placement = launcher.placement().with_decider(decider);
        let parts = placement
            .call("id", &Request::new("x".into(), vec![], vec![]))
            .await
            .unwrap();
        assert_eq!(parts.len(), 1);
    }

    struct Hang(PathBuf);

    #[async_trait::async_trait]
    impl Provider for Hang {
        async fn answer(
            &self,
            _: Point,
            _: &str,
            _: &str,
            _: &[u8],
            _: Duration,
        ) -> Result<serde_json::Value, String> {
            std::future::pending().await
        }

        fn log(&self) -> Option<PathBuf> {
            Some(self.0.clone())
        }
    }

    #[tokio::test(start_paused = true)]
    async fn xm32_a_timed_out_placement_in_shadow_mode_leaves_one_line() {
        use crate::placement::{Placement, Request};
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("decide.log");
        let shadow = Toggles {
            placement_shadow: true,
            ..Toggles::default()
        };
        let decider =
            Decider::default().with_provider(Arc::new(Hang(log.clone())), shadow, log.clone());
        let placement = launcher(dir.path()).placement().with_decider(decider);
        let request = Request::new("x".into(), vec![], vec![]);
        let _ = placement.call("id", &request).await;
        let text = std::fs::read_to_string(&log).unwrap();
        assert_eq!(text.lines().count(), 1, "{text}");
        assert!(
            text.contains("placement") && text.contains("provider=error: no answer in"),
            "{text}"
        );
    }

    #[tokio::test]
    async fn xm32_a_timed_out_screen_ask_in_shadow_mode_leaves_one_line() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("decide.log");
        let shadow = Toggles {
            screen_ask_shadow: true,
            ..Toggles::default()
        };
        let slot = DecideSlot::default();
        slot.publish(shadow);
        slot.bind(Arc::new(Hang(log.clone())));
        let asked = slot
            .screen_ask("working", b"screen", Duration::from_millis(50))
            .await;
        assert_eq!(asked, Ok(false));
        let text = std::fs::read_to_string(&log).unwrap();
        assert_eq!(text.lines().count(), 1, "{text}");
        assert!(
            text.contains("screenAsk") && text.contains("provider=error: no answer in"),
            "{text}"
        );
    }

    struct Scripted(Result<serde_json::Value, String>, AtomicUsize);

    #[async_trait::async_trait]
    impl Provider for Scripted {
        async fn answer(
            &self,
            _: Point,
            _: &str,
            _: &str,
            _: &[u8],
            _: Duration,
        ) -> Result<serde_json::Value, String> {
            self.1.fetch_add(1, Ordering::SeqCst);
            self.0.clone()
        }
    }

    async fn scripted(
        answer: Result<serde_json::Value, String>,
    ) -> (Result<String, String>, usize) {
        let dir = tempfile::tempdir().unwrap();
        let fake = Arc::new(Scripted(answer, AtomicUsize::new(0)));
        let toggles = Toggles {
            stop_judge: true,
            ..Toggles::default()
        };
        let decider =
            Decider::default().with_provider(fake.clone(), toggles, dir.path().join("decide.log"));
        let got = decider
            .run::<Answer>(
                Some(Point::StopJudge),
                &launcher(dir.path()),
                None,
                Ask {
                    system: "s",
                    schema: "{}",
                    input: b"in",
                    bound: Duration::from_secs(10),
                },
            )
            .await
            .map(|a| a.text);
        (got, fake.1.load(Ordering::SeqCst))
    }

    #[tokio::test]
    async fn ed5_a_settled_case_asks_no_provider() {
        use crate::stop_judge::StopModel;
        let dir = tempfile::tempdir().unwrap();
        let fake = Arc::new(Fake(AtomicUsize::new(0)));
        let toggles = Toggles {
            stop_judge: true,
            ..Toggles::default()
        };
        let stop = launcher(dir.path())
            .stop_judge()
            .with_decider(with(&fake, toggles, dir.path()));
        assert_eq!(stop.question("Done. All tests pass.").await.unwrap(), None);
        assert!(
            stop.question("Which database should I use?")
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(fake.0.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn ed11b_the_built_in_stop_judge_never_asks_the_provider_again() {
        use crate::stop_judge::StopModel;
        let dir = tempfile::tempdir().unwrap();
        let fake = Arc::new(Fake(AtomicUsize::new(0)));
        for (stop_judge, stop_judge_shadow) in [(true, false), (false, true)] {
            let toggles = Toggles {
                stop_judge,
                stop_judge_shadow,
                ..Toggles::default()
            };
            let launcher = launcher(dir.path());
            std::fs::write(
                dir.path().join("claude"),
                "#!/bin/sh\nprintf '{\"structured_output\":{\"question\":\"Which one?\"}}'\n",
            )
            .unwrap();
            let stop = launcher
                .stop_judge()
                .with_decider(with(&fake, toggles, dir.path()));
            assert_eq!(
                stop.question("Let me know if anything else breaks.")
                    .await
                    .unwrap()
                    .as_deref(),
                Some("Which one?")
            );
        }
        assert_eq!(fake.0.load(Ordering::SeqCst), 0);
        assert!(!dir.path().join("decide.log").exists());
    }

    #[tokio::test]
    async fn ed5_a_confident_answer_is_acted_on_by_the_daemon() {
        for confidence in [0.8, 0.95, 0.2, 0.0] {
            let (got, _) = scripted(Ok(
                serde_json::json!({"text": "p", "confidence": confidence}),
            ))
            .await;
            assert_eq!(got.unwrap(), "p", "{confidence}");
        }
    }

    #[tokio::test]
    async fn ed5_a_middle_band_answer_keeps_the_rules_verdict() {
        let (got, calls) = scripted(Ok(serde_json::json!({"text": "p", "confidence": 0.5}))).await;
        assert!(got.is_err());
        assert_eq!(calls, 1);
    }

    #[tokio::test]
    async fn ed5_an_error_or_a_timeout_keeps_the_rules_verdict() {
        let (got, calls) = scripted(Err("down".into())).await;
        assert_eq!(got.unwrap_err(), "down");
        assert_eq!(calls, 1);
    }

    #[tokio::test]
    async fn ed9_no_decide_extension_leaves_no_trace() {
        let dir = tempfile::tempdir().unwrap();
        let decider = Decider::default();
        assert_eq!(ask(&decider, dir.path()).await, "haiku");
        assert!(
            std::fs::read_dir(dir.path())
                .unwrap()
                .all(|e| e.unwrap().file_name() != "decide.log")
        );
    }

    #[test]
    fn xm24_a_verdict_reads_as_the_daemon_acts_on_it() {
        let read = |point: Point, id: &str, yes: f64, confidence: f64| {
            let answer = serde_json::json!(
                {"kind": "yesNo", "id": id, "yes": yes, "confidence": confidence}
            );
            point.verdict(&[serde_json::from_value(answer).unwrap()])
        };
        for (point, id, yes, confidence, verdict) in [
            (Point::StopJudge, "asks", 0.9, 0.9, DecideVerdict::Asks),
            (Point::StopJudge, "asks", 0.1, 0.1, DecideVerdict::Reports),
            (Point::StopJudge, "asks", 0.5, 0.5, DecideVerdict::Unsure),
            (Point::ScreenAsk, "asks", 0.9, 0.9, DecideVerdict::Asks),
            (Point::ScreenAsk, "asks", 0.1, 0.9, DecideVerdict::Reports),
            (
                Point::PermissionAdvice,
                "allow",
                0.9,
                0.9,
                DecideVerdict::Approve,
            ),
            (
                Point::PermissionAdvice,
                "allow",
                0.1,
                0.9,
                DecideVerdict::Hold,
            ),
            (
                Point::PermissionAdvice,
                "allow",
                0.9,
                0.5,
                DecideVerdict::Unsure,
            ),
        ] {
            assert_eq!(read(point, id, yes, confidence), Ok(verdict));
        }
        assert!(read(Point::StopJudge, "asks", 0.1, 0.9).is_err());
        assert!(Point::PermissionAdvice.verdict(&[]).is_err());
    }
}
