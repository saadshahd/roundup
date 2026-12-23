#![allow(clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::panic, clippy::indexing_slicing)]

use super::*;

#[test]
fn s1_a_daemon_that_exits_is_internal_and_carries_its_stderr() {
    let fx = Fixture::new("echo 'boom: cannot open the database' >&2\nexit 3");
    let (_app, webview) = app(fx.config.clone(), None);

    let error = invoke(&webview, "open_project", path_arg(&fx.project)).unwrap_err();

    assert_eq!(error["code"], code::INTERNAL);
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("boom: cannot open the database")
    );
}

#[test]
fn s1b_setup_returns_before_a_silent_daemon_is_ready() {
    let fx = Fixture::new("exec cat");
    let mut config = fx.config.clone();
    config.ready_bound = Duration::from_secs(5);

    let started = Instant::now();
    let (_app, _webview) = app(config, Some(fx.project.clone()));

    assert!(
        started.elapsed() < Duration::from_secs(2),
        "setup waited {:?} for the Daemon",
        started.elapsed()
    );
}

#[test]
fn s1_a_daemon_silent_past_the_ready_bound_is_internal() {
    let fx = Fixture::new("exec cat");
    let mut config = fx.config.clone();
    config.ready_bound = Duration::from_millis(300);
    let (_app, webview) = app(config, None);

    let error = invoke(&webview, "open_project", path_arg(&fx.project)).unwrap_err();

    assert_eq!(error["code"], code::INTERNAL);
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("did not answer daemon.ping within 300ms")
    );
}

#[test]
fn z3799b_a_socket_without_the_complete_bound_signal_is_not_ready() {
    for signal in ["", partial_bound!(), "printf 'other-bound\\n'"] {
        let fx = Fixture::new(&format!(
            "ln -s '{{dir}}/real.sock' \"$RUPD_SOCKET\"\n{signal}\nexec 1>&-\nexec cat > /dev/null"
        ));
        fx.serve_real_daemon();
        let (_app, webview) = app(fx.config.clone(), None);

        let error = invoke(&webview, "open_project", path_arg(&fx.project)).unwrap_err();

        assert_eq!(error["code"], code::INTERNAL);
        assert!(
            error["message"]
                .as_str()
                .unwrap()
                .contains("bound notification")
        );
        assert!(!fx.config.socket.exists());
    }
}

#[test]
fn s1_a_daemon_that_accepts_connections_but_never_answers_ping_is_silent_past_the_bound() {
    let fx = Fixture::new(SERVE_AND_WAIT);
    let listener = std::os::unix::net::UnixListener::bind(fx.real_daemon_socket()).unwrap();
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for stream in listener.incoming() {
            held.push(stream);
        }
    });
    let mut config = fx.config.clone();
    config.ready_bound = Duration::from_millis(300);
    let (_app, webview) = app(config, None);

    let error = invoke(&webview, "open_project", path_arg(&fx.project)).unwrap_err();

    assert_eq!(error["code"], code::INTERNAL);
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("did not answer daemon.ping")
    );
}

#[test]
fn s1_stderr_that_is_not_utf8_does_not_stop_the_tail() {
    let fx = Fixture::new("printf 'bad \\377 line\\n' >&2\necho 'after the bad line' >&2\nexit 3");
    let (_app, webview) = app(fx.config.clone(), None);

    let error = invoke(&webview, "open_project", path_arg(&fx.project)).unwrap_err();

    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("after the bad line")
    );
}

#[test]
fn sf12202a_an_info_line_never_leads_a_failed_start() {
    let refusal = "Local data is incompatible with this build.";
    let info = "info: ended 1 helper(s) with no user";
    let name = ["ru", "pd"].concat();
    let serving = format!("{name}: serving /p on /s (open 1.00 ms, bound 2.00 ms)");
    for (script, first) in [
        (
            format!("echo '{refusal}' >&2\necho '{info}' >&2\nexit 3"),
            refusal.to_owned(),
        ),
        (
            format!(
                "echo '{refusal}' >&2\necho '{name}: {info}' >&2\necho '{serving}' >&2\nexit 3"
            ),
            refusal.to_owned(),
        ),
        (
            format!("echo '{info}' >&2\necho '{serving}' >&2\nexit 3"),
            format!("{name} "),
        ),
    ] {
        let fx = Fixture::new(&script);
        let (_app, webview) = app(fx.config.clone(), None);

        let error = invoke(&webview, "open_project", path_arg(&fx.project)).unwrap_err();

        let message = error["message"].as_str().unwrap();
        assert_eq!(error["code"], code::INTERNAL);
        assert!(
            message.lines().next().unwrap().starts_with(&first),
            "{message}"
        );
        assert!(message.contains(info), "{message}");
    }
}

#[test]
fn sf12202b_a_timeout_after_the_bound_line_names_the_step() {
    let fx = Fixture::new(SERVE_AND_WAIT);
    let listener = std::os::unix::net::UnixListener::bind(fx.real_daemon_socket()).unwrap();
    let mut config = fx.config.clone();
    config.ready_bound = Duration::from_millis(300);
    let (_app, webview) = app(config, None);

    let error = invoke(&webview, "open_project", path_arg(&fx.project)).unwrap_err();

    drop(listener);
    assert_eq!(error["code"], code::INTERNAL);
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("within 300ms (stalled at attest)"),
        "{message}"
    );
    assert!(!fx.config.socket.exists());
}

#[test]
fn sf12202b_a_daemon_that_attests_but_never_answers_ping_names_daemon_ping() {
    use std::io::{BufRead, BufReader, Write};
    let fx = Fixture::new(SERVE_AND_WAIT);
    let listener = std::os::unix::net::UnixListener::bind(fx.real_daemon_socket()).unwrap();
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut line = String::new();
            BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut line)
                .unwrap();
            let request: serde_json::Value = serde_json::from_str(&line).unwrap();
            let answer = json!({"jsonrpc":"2.0","id":request["id"],"result":null});
            writeln!(stream, "{answer}").unwrap();
            held.push(stream);
        }
    });
    let mut config = fx.config.clone();
    config.ready_bound = Duration::from_millis(300);
    let (_app, webview) = app(config, None);

    let error = invoke(&webview, "open_project", path_arg(&fx.project)).unwrap_err();

    assert_eq!(error["code"], code::INTERNAL);
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("did not answer daemon.ping within 300ms"),
        "{message}"
    );
}
