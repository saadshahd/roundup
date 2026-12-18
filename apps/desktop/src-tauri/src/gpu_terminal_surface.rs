use std::collections::HashMap;

use gpu_terminal_engine::SurfaceRect;
use native::{Focus, Layout, Responder};

#[derive(Default)]
struct WebviewSurface {
    terminals: Vec<String>,
    active: Option<String>,
    layout: Option<Layout>,
    focus: Focus,
}

#[derive(Default)]
pub(crate) struct Surfaces {
    webviews: HashMap<String, WebviewSurface>,
    owners: HashMap<String, String>,
}

impl Surfaces {
    pub(crate) fn attach(&mut self, webview: &str, terminal: &str) -> bool {
        if let Some(previous) = self.owners.insert(terminal.to_owned(), webview.to_owned())
            && previous != webview
        {
            self.forget(&previous, terminal);
        }
        let surface = self.webviews.entry(webview.to_owned()).or_default();
        let first = surface.terminals.is_empty();
        if !surface.terminals.iter().any(|id| id == terminal) {
            surface.terminals.push(terminal.to_owned());
        }
        surface.active = Some(terminal.to_owned());
        first
    }

    fn forget(&mut self, webview: &str, terminal: &str) -> bool {
        let Some(surface) = self.webviews.get_mut(webview) else {
            return false;
        };
        surface.terminals.retain(|id| id != terminal);
        if surface.active.as_deref() == Some(terminal) {
            surface.active = surface.terminals.last().cloned();
            surface.focus.hide();
        }
        if surface.terminals.is_empty() {
            self.webviews.remove(webview);
            return true;
        }
        false
    }

    pub(crate) fn detach(&mut self, terminal: &str) -> Option<(String, bool)> {
        let webview = self.owners.remove(terminal)?;
        let last = self.forget(&webview, terminal);
        Some((webview, last))
    }

    pub(crate) fn webview_of(&self, terminal: &str) -> Option<&str> {
        self.owners.get(terminal).map(String::as_str)
    }

    pub(crate) fn active(&self, webview: &str) -> Option<&str> {
        self.webviews.get(webview)?.active.as_deref()
    }

    pub(crate) fn set_rect(&mut self, terminal: &str, rect: SurfaceRect, visible: bool) {
        let Some(surface) = self
            .owners
            .get(terminal)
            .and_then(|webview| self.webviews.get_mut(webview))
        else {
            return;
        };
        if surface.active.as_deref() != Some(terminal) && !visible {
            return;
        }
        if visible {
            surface.active = Some(terminal.to_owned());
            surface.layout = Some(Layout {
                pane: rect,
                controls: Vec::new(),
            });
        } else {
            surface.focus.hide();
        }
    }

    pub(crate) fn pointer_down(&mut self, terminal: &str, x: f64, y: f64) -> Option<Responder> {
        let surface = self
            .owners
            .get(terminal)
            .and_then(|webview| self.webviews.get_mut(webview))?;
        let layout = surface.layout.clone()?;
        surface.active = Some(terminal.to_owned());
        let (x, y) = (x + layout.pane.x, y + layout.pane.y);
        Some(surface.focus.pointer_down(&layout, x, y))
    }

    #[cfg(test)]
    pub(crate) fn focus_of(&self, terminal: &str) -> Option<Responder> {
        let webview = self.owners.get(terminal)?;
        Some(self.webviews.get(webview)?.focus.current())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANE: SurfaceRect = SurfaceRect {
        x: 240.0,
        y: 80.0,
        width: 960.0,
        height: 640.0,
    };

    #[test]
    fn gt3_a_a_click_in_the_terminal_region_hands_the_surface_the_responder() {
        let mut surfaces = Surfaces::default();
        assert!(surfaces.attach("main", "t1"));
        surfaces.set_rect("t1", PANE, true);
        assert_eq!(surfaces.focus_of("t1"), Some(Responder::WebView));
        assert_eq!(
            surfaces.pointer_down("t1", 10.0, 10.0),
            Some(Responder::Surface)
        );
        assert_eq!(surfaces.focus_of("t1"), Some(Responder::Surface));
        assert_eq!(
            surfaces.pointer_down("t1", -500.0, 10.0),
            Some(Responder::WebView)
        );
    }

    #[test]
    fn gt3_b_hiding_or_detaching_a_focused_surface_returns_focus_to_the_webview() {
        let mut surfaces = Surfaces::default();
        surfaces.attach("main", "t1");
        surfaces.set_rect("t1", PANE, true);
        surfaces.pointer_down("t1", 10.0, 10.0);
        surfaces.set_rect("t1", PANE, false);
        assert_eq!(surfaces.focus_of("t1"), Some(Responder::WebView));
        surfaces.pointer_down("t1", 10.0, 10.0);
        assert_eq!(surfaces.detach("t1"), Some(("main".to_owned(), true)));
        assert_eq!(surfaces.focus_of("t1"), None);
    }

    #[test]
    fn gt3_c_one_surface_serves_many_terminals_and_follows_the_visible_one() {
        let mut surfaces = Surfaces::default();
        assert!(surfaces.attach("main", "t1"));
        assert!(!surfaces.attach("main", "t2"));
        assert_eq!(surfaces.active("main"), Some("t2"));
        surfaces.set_rect("t1", PANE, true);
        assert_eq!(surfaces.active("main"), Some("t1"));
        surfaces.set_rect("t2", PANE, false);
        assert_eq!(surfaces.active("main"), Some("t1"));
        assert_eq!(surfaces.detach("t1"), Some(("main".to_owned(), false)));
        assert_eq!(surfaces.active("main"), Some("t2"));
        assert_eq!(surfaces.detach("t2"), Some(("main".to_owned(), true)));
        assert_eq!(surfaces.webview_of("t2"), None);
    }
}
