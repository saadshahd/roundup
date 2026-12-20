use super::*;

const LISTED: [&str; 5] = [
    "0.1.1",
    "0.1.0-alpha.3",
    "0.1.0",
    "0.1.0-alpha.1",
    "0.1.0-alpha.2",
];

fn serve_versions(
    schema: impl Fn(&str) -> usize,
    offer: Option<&'static str>,
) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let list: Vec<Value> = LISTED
        .iter()
        .map(|version| {
            json!({
                "version": version,
                "date": "2026-01-01T00:00:00Z",
                "url": format!("{origin}/{version}"),
                "feed": format!("{origin}/feed/{version}.json"),
                "schema": schema(version),
            })
        })
        .collect();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&asked);
    let served = origin.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = [0; 1024];
            let read = stream.read(&mut request).unwrap_or(0);
            let request = String::from_utf8_lossy(&request[..read]).into_owned();
            let path = request.split_whitespace().nth(1).unwrap_or_default();
            kept.lock().unwrap().push(path.to_owned());
            let (status, body) = match path {
                "/versions.json" => ("200 OK", json!(list).to_string().into_bytes()),
                "/latest.json" => match offer {
                    Some(version) => (
                        "200 OK",
                        json!({
                            "version": version,
                            "url": format!("{served}/{version}"),
                            "signature": "not a signature",
                        })
                        .to_string()
                        .into_bytes(),
                    ),
                    None => ("204 No Content", Vec::new()),
                },
                _ => match path
                    .strip_prefix("/feed/")
                    .and_then(|name| name.strip_suffix(".json"))
                {
                    Some(version) => (
                        "200 OK",
                        json!({
                            "version": version,
                            "url": format!("{served}/{version}"),
                            "signature": "not a signature",
                        })
                        .to_string()
                        .into_bytes(),
                    ),
                    None => ("200 OK", vec![0; PACKAGE]),
                },
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(&body);
        }
    });
    (format!("{origin}/latest.json"), asked)
}

fn listed(schema: impl Fn(&str) -> usize) -> (Stable, Arc<Mutex<Vec<String>>>) {
    let mut fx = Fixture::new(SERVE_AND_WAIT);
    let (url, asked) = serve_versions(schema, None);
    (stable_app(&mut fx, &url), asked)
}

#[test]
fn u10408a_the_list_command_reads_versions_json_and_drops_installed_and_newer() {
    let data = storage::migrations().len();
    let (stable, asked) = listed(|version| {
        if version.ends_with("alpha.1") {
            data - 1
        } else {
            data
        }
    });

    let list = invoke(&stable.webview, "earlier_versions", json!({})).unwrap();

    assert_eq!(list["channel"], "Stable");
    let list = &list["versions"];
    let shown: Vec<(&str, bool)> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["version"].as_str().unwrap(),
                row["dataNewer"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("0.1.0-alpha.3", false),
            ("0.1.0-alpha.2", false),
            ("0.1.0-alpha.1", true)
        ]
    );
    assert_eq!(list[0]["date"], "2026-01-01T00:00:00Z");
    assert!(asked.lock().unwrap().contains(&"/versions.json".to_owned()));
}

#[test]
fn u10408d_the_pick_fetches_that_exact_older_versions_feed_and_bundle() {
    let data = storage::migrations().len();
    let (stable, asked) = listed(|_| data);
    asked.lock().unwrap().clear();

    let error = invoke(
        &stable.webview,
        "install_earlier_version",
        json!({"version": "0.1.0-alpha.2"}),
    )
    .unwrap_err();

    assert_eq!(
        asked.lock().unwrap().clone(),
        [
            "/versions.json",
            "/feed/0.1.0-alpha.2.json",
            "/0.1.0-alpha.2"
        ]
    );
    assert_eq!(error["message"], SIGNATURE);
}

#[test]
fn u10408d_an_unsigned_or_altered_bundle_installs_nothing() {
    let data = storage::migrations().len();
    let (stable, _asked) = listed(|_| data);

    let error = invoke(
        &stable.webview,
        "install_earlier_version",
        json!({"version": "0.1.0-alpha.3"}),
    )
    .unwrap_err();

    assert_eq!(error["message"], SIGNATURE);
    assert_eq!(
        invoke(&stable.webview, "updates", json!({})).unwrap()["roundup"],
        json!({"version": "0.1.0", "ready": null})
    );
}

#[test]
fn u10408d_the_hourly_look_and_update_roundup_never_offer_an_older_version() {
    let mut fx = Fixture::new(SERVE_AND_WAIT);
    let feed = Arc::new(Mutex::new(Feed {
        offer: Some("0.1.0-alpha.3"),
        ..Feed::default()
    }));
    let stable = stable_app(&mut fx, &serve_roundup(&feed));

    assert_eq!(stable.launch["roundup"]["ready"], Value::Null);
    let error = invoke(&stable.webview, "install_update", json!({})).unwrap_err();
    assert_eq!(error["message"], "no update is ready");
}

#[test]
fn u10408f_the_install_command_refuses_a_version_below_the_data_schema() {
    let data = storage::migrations().len();
    let (stable, asked) = listed(|version| {
        if version.ends_with("alpha.1") {
            data - 1
        } else {
            data
        }
    });
    asked.lock().unwrap().clear();

    let error = invoke(
        &stable.webview,
        "install_earlier_version",
        json!({"version": "0.1.0-alpha.1"}),
    )
    .unwrap_err();

    assert_eq!(error["code"], code::INTERNAL);
    assert_eq!(asked.lock().unwrap().clone(), ["/versions.json"]);
}

#[test]
fn u10408a_a_version_not_in_the_list_installs_nothing() {
    let data = storage::migrations().len();
    let (stable, asked) = listed(|_| data);
    asked.lock().unwrap().clear();

    let error = invoke(
        &stable.webview,
        "install_earlier_version",
        json!({"version": "0.1.1"}),
    )
    .unwrap_err();

    assert_eq!(error["code"], code::INTERNAL);
    assert_eq!(asked.lock().unwrap().clone(), ["/versions.json"]);
}

#[test]
fn u10408g_after_going_back_update_roundup_offers_the_newest_and_installs_nothing_alone() {
    let data = storage::migrations().len();
    let mut fx = Fixture::new(SERVE_AND_WAIT);
    let (url, asked) = serve_versions(|_| data, Some("99.0.0"));
    let stable = stable_app(&mut fx, &url);
    assert_eq!(stable.launch["roundup"]["ready"], "99.0.0");

    let error = invoke(
        &stable.webview,
        "install_earlier_version",
        json!({"version": "0.1.0-alpha.2"}),
    )
    .unwrap_err();
    assert_eq!(error["message"], SIGNATURE);

    let facts = invoke(&stable.webview, "updates", json!({})).unwrap();
    assert_eq!(
        facts["roundup"]["ready"], "99.0.0",
        "going back leaves the newest version offered"
    );
    assert!(
        !asked.lock().unwrap().contains(&"/99.0.0".to_owned()),
        "nothing fetched the newest bundle alone"
    );

    asked.lock().unwrap().clear();
    let error = invoke(&stable.webview, "install_update", json!({})).unwrap_err();
    assert_eq!(error["message"], SIGNATURE);
    assert_eq!(asked.lock().unwrap().clone(), ["/latest.json", "/99.0.0"]);
}
