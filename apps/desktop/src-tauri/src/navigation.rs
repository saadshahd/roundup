use tauri::{Runtime, Url, plugin::TauriPlugin};

use crate::open;

#[derive(Debug, PartialEq)]
pub(crate) enum Verdict {
    Allow,
    Refuse,
    Open(String),
}

fn own_page(url: &Url, dev_port: u16) -> bool {
    match url.scheme() {
        "tauri" | "about" => true,
        "http" | "https" => match url.host_str() {
            Some("tauri.localhost") => true,
            Some("localhost" | "127.0.0.1") => url.port() == Some(dev_port),
            _ => false,
        },
        _ => false,
    }
}

pub(crate) const DEFAULT_DEV_PORT: u16 = 5173;

pub(crate) fn check(url: &Url, dev_port: u16) -> Verdict {
    if own_page(url, dev_port) {
        return Verdict::Allow;
    }
    match url.scheme() {
        "http" | "https" | "mailto" => Verdict::Open(url.to_string()),
        _ => Verdict::Refuse,
    }
}

#[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
pub(crate) fn plugin<R: Runtime>(dev_port: u16) -> TauriPlugin<R> {
    tauri::plugin::Builder::new("navigation-guard")
        .on_navigation(move |_, url| {
            match check(url, dev_port) {
                Verdict::Allow => return true,
                Verdict::Refuse => {}
                Verdict::Open(address) => {
                    std::thread::spawn(move || {
                        let opened = open::check(open::Target::Url { url: address })
                            .and_then(|launch| open::launch(&launch, None));
                        if let Err(error) = opened {
                            crate::diagnostics::report("open link in the browser", &error.message);
                        }
                    });
                }
            }
            false
        })
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn u6451a_navigation_guard_refuses_web_and_hands_it_to_the_opener() {
        for own in [
            "tauri://localhost/",
            "http://tauri.localhost/index.html",
            "http://localhost:5173/",
            "http://localhost:5173/?x=1#y",
        ] {
            assert_eq!(check(&url(own), 5173), Verdict::Allow, "{own}");
        }
        assert_eq!(check(&url("http://localhost:5180/"), 5180), Verdict::Allow);
        assert_eq!(
            check(&url("http://localhost:5173/"), 5180),
            Verdict::Open("http://localhost:5173/".into())
        );
        for web in [
            "https://example.com/a",
            "http://example.com",
            "mailto:a@b.co",
            "http://localhost:8080/",
        ] {
            assert_eq!(
                check(&url(web), 5173),
                Verdict::Open(url(web).to_string()),
                "{web}"
            );
        }
        for other in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "ftp://example.com",
            "data:text/html,x",
        ] {
            assert_eq!(check(&url(other), 5173), Verdict::Refuse, "{other}");
        }
    }
}
