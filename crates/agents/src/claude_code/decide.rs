use serde::{Deserialize, de::DeserializeOwned};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use super::Launcher;

const LOG_LINES: usize = 200;

/// The typed question: the prompt, the answer's schema, the input and the time allowed.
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
}

impl Point {
    fn name(self) -> &'static str {
        match self {
            Self::StopJudge => "stopJudge",
            Self::Placement => "placement",
            Self::StartScreen => "startScreen",
        }
    }
}

/// ED3: one bool per decision point and one shadow bool per point, all off by default.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Toggles {
    pub stop_judge: bool,
    pub placement: bool,
    pub start_screen: bool,
    pub stop_judge_shadow: bool,
    pub placement_shadow: bool,
    pub start_screen_shadow: bool,
}

impl Toggles {
    fn on(self, point: Point) -> bool {
        match point {
            Point::StopJudge => self.stop_judge,
            Point::Placement => self.placement,
            Point::StartScreen => self.start_screen,
        }
    }

    fn shadow(self, point: Point) -> bool {
        match point {
            Point::StopJudge => self.stop_judge_shadow,
            Point::Placement => self.placement_shadow,
            Point::StartScreen => self.start_screen_shadow,
        }
    }
}

/// A granted `decide` Extension's side of the seam: the answer to one typed question, as JSON.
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
}

/// ED2: the one seam every typed model call asks. With no provider, or a point that is off, the
/// built-in Haiku provider (`one_shot`) answers.
#[derive(Clone, Default)]
pub struct Decider {
    toggles: Toggles,
    provider: Option<Arc<dyn Provider>>,
    log: Option<PathBuf>,
}

impl Decider {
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

    /// `point` is `None` for a typed call that is no decision point: the built-in provider answers.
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
        let (Some(point), Some(provider)) = (point, &self.provider) else {
            return typed(built_in().await?);
        };
        let on = self.toggles.on(point);
        let shadow = self.toggles.shadow(point);
        if !on && !shadow {
            return typed(built_in().await?);
        }
        let answer = provider.answer(point, system, schema, input, bound).await;
        if on {
            if let Some(value) = answer
                .ok()
                .and_then(|value| serde_json::from_value::<T>(value).ok())
            {
                return Ok(value);
            }
            return typed(built_in().await?);
        }
        let rules = built_in().await;
        if let Some(log) = &self.log {
            let rules_text = rules
                .as_ref()
                .map_or_else(|e| format!("error: {e}"), |v| v.to_string());
            let provider_text = answer.map_or_else(|e| format!("error: {e}"), |v| v.to_string());
            append(log, point, &rules_text, &provider_text);
        }
        typed(rules?)
    }
}

fn append(path: &Path, point: Point, rules: &str, provider: &str) {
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
            Ok(serde_json::json!({"text": "provider"}))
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
        for point in [Point::StopJudge, Point::Placement, Point::StartScreen] {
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
                Point::StopJudge => serde_json::json!({"question": "which?"}),
                Point::Placement => {
                    serde_json::json!({"parts": [{"kind": "new", "title": "T", "text": "x", "project": "p"}]})
                }
                Point::StartScreen => serde_json::json!({"text": "next"}),
            })
        }
    }

    #[tokio::test]
    async fn ed2_every_typed_call_goes_through_the_decider() {
        use crate::placement::{Guess, GuessRequest, Placement, Request};
        use crate::stop_judge::StopModel;
        let dir = tempfile::tempdir().unwrap();
        let on = Toggles {
            stop_judge: true,
            placement: true,
            start_screen: true,
            ..Toggles::default()
        };
        let decider =
            Decider::default().with_provider(Arc::new(Parts), on, dir.path().join("decide.log"));
        let launcher = launcher(dir.path());
        let stop = launcher.stop_judge().with_decider(decider.clone());
        assert_eq!(stop.question("m").await.unwrap().as_deref(), Some("which?"));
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

    #[test]
    fn ed5_a_settled_case_asks_no_provider() {
        use crate::stop_judge::{Verdict, rules};
        assert!(matches!(rules("Done. All tests pass."), Verdict::Reports));
        assert!(matches!(
            rules("Which database should I use?"),
            Verdict::Asks(_)
        ));
    }

    #[tokio::test]
    async fn ed9_no_decide_extension_leaves_no_trace() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = launcher(dir.path());
        let stop = launcher.stop_judge();
        let _ = crate::stop_judge::StopModel::question(&stop, "m").await;
        assert!(!dir.path().join("decide.log").exists());
    }
}
