//! The pult driven two ways: the pure `route` (every refusal and route) and a real socket (the bytes a phone sees).
//! Python's `pult/test_server.py` is the reference; these checks use std only, so they add no dependency.

use super::*;
use std::net::Shutdown;
use std::time::{Duration, Instant};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gk-pult-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn pult_in(dir: &Path) -> Pult {
    Pult::new(dir, &dir.join("no-session.json"))
}

fn get(path: &str, header: Option<&str>, query: Option<&str>) -> Request {
    Request {
        method: "GET".into(),
        path: path.into(),
        query_token: query.map(str::to_string),
        header_token: header.map(str::to_string),
        body: Vec::new(),
    }
}

fn body_text(resp: &Response) -> String {
    match &resp.body {
        Body::Bytes(b) => String::from_utf8_lossy(b).into_owned(),
        Body::File(p) => format!("<file {}>", p.display()),
    }
}

#[test]
fn safe_join_resolves_inside_and_refuses_escapes() {
    let root = scratch("jail");
    fs::create_dir_all(root.join("recordings")).unwrap();
    fs::write(root.join("recordings/take.wav"), b"x").unwrap();
    let outside = scratch("jail-outside");
    fs::write(outside.join("secret.wav"), b"s").unwrap();

    assert!(safe_join(&root, "recordings/take.wav").is_some());
    assert!(
        safe_join(&root, "../jail-outside/secret.wav").is_none(),
        "dot-dot escape"
    );
    assert!(safe_join(&root, "").is_none(), "the root itself");
    assert!(safe_join(&root, "missing.wav").is_none(), "absent target");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(outside.join("secret.wav"), root.join("link.wav")).unwrap();
        assert!(
            safe_join(&root, "link.wav").is_none(),
            "symlink pointing out of the tree"
        );
    }
}

#[test]
fn token_compare_is_exact() {
    assert!(token_matches("abc-123_x", "abc-123_x"));
    assert!(!token_matches("abc-123_y", "abc-123_x"));
    assert!(
        !token_matches("abc", "abc-123_x"),
        "a prefix is not the token"
    );
    assert!(!token_matches("", "abc-123_x"));
}

#[test]
fn addresses_rank_for_a_phone() {
    let sorted = sort_for_phone(vec![
        "100.81.222.19".into(),
        "169.254.3.3".into(),
        "10.0.0.5".into(),
        "192.168.8.20".into(),
        "172.20.1.1".into(),
        "8.8.8.8".into(),
    ]);
    assert_eq!(sorted[0], "192.168.8.20");
    assert_eq!(sorted[1], "10.0.0.5");
    assert_eq!(sorted[2], "172.20.1.1");
    assert_eq!(sorted[3], "8.8.8.8");
    assert_eq!(
        sorted[4], "100.81.222.19",
        "Tailscale CGNAT is offered after public"
    );
    assert_eq!(sorted[5], "169.254.3.3", "link-local last");
}

#[test]
fn page_is_open_and_state_needs_the_token() {
    let dir = scratch("route-page");
    let mut pult = pult_in(&dir);
    let page = route(&mut pult, "tok", &get("/", None, None));
    assert_eq!(page.status, 200);
    assert_eq!(page.content_type, "text/html; charset=utf-8");

    let denied = route(&mut pult, "tok", &get("/api/state", None, None));
    assert_eq!(denied.status, 403);
    let wrong = route(&mut pult, "tok", &get("/api/state", Some("nope"), None));
    assert_eq!(
        wrong.status, 403,
        "a wrong header is refused, not read as anonymous"
    );
}

#[test]
fn state_read_model_has_the_python_keys() {
    let dir = scratch("route-state");
    fs::write(dir.join("render-1.mp3"), b"id3").unwrap();
    fs::write(dir.join("notes.txt"), b"no").unwrap();
    let mut pult = pult_in(&dir);
    for resp in [
        route(&mut pult, "tok", &get("/api/state", Some("tok"), None)),
        route(&mut pult, "tok", &get("/api/state", None, Some("tok"))),
    ] {
        assert_eq!(resp.status, 200);
        let v: Value = serde_json::from_str(&body_text(&resp)).unwrap();
        assert_eq!(v["outputs"][0]["name"], "render-1.mp3");
        assert_eq!(
            v["outputs"].as_array().unwrap().len(),
            1,
            "txt is not an output"
        );
        assert_eq!(v["source_loaded"], false);
        assert!(
            v.get("not_ported").is_none(),
            "the golden has no not_ported key"
        );
        assert!(v["amc"].is_string(), "amc is the Python snapshot key");
    }
}

#[test]
fn posts_are_gated_then_refused_with_501_never_silent() {
    let dir = scratch("route-post");
    let mut pult = pult_in(&dir);
    let post = |path: &str, token: Option<&str>, body: &[u8]| Request {
        method: "POST".into(),
        path: path.into(),
        query_token: None,
        header_token: token.map(str::to_string),
        body: body.to_vec(),
    };
    assert_eq!(
        route(&mut pult, "tok", &post("/api/run", None, b"{}")).status,
        403
    );
    assert_eq!(
        route(&mut pult, "tok", &post("/api/nope", Some("tok"), b"{}")).status,
        404
    );
    assert_eq!(
        route(
            &mut pult,
            "tok",
            &post("/api/run", Some("tok"), b"{not json")
        )
        .status,
        400
    );
    // No recorder on PATH: the start is refused with the Python CaptureError text, never a silent no-op.
    pult.which = |_| None;
    let refused = route(
        &mut pult,
        "tok",
        &post("/api/record/start", Some("tok"), b"{}"),
    );
    assert_eq!(refused.status, 400);
    assert!(body_text(&refused).contains("CaptureError: no capture backend found"));
    pult.which = super::record::which_on_path;

    // The Python refusals a phone can read: stop and cancel while idle, and a run with no source.
    for path in ["/api/record/stop", "/api/record/cancel"] {
        let idle = route(&mut pult, "tok", &post(path, Some("tok"), b"{}"));
        assert_eq!(idle.status, 409, "{path}");
        assert!(body_text(&idle).contains("\"not recording\""), "{path}");
    }
    let no_source = route(&mut pult, "tok", &post("/api/run", Some("tok"), b"{}"));
    assert_eq!(no_source.status, 409);
    assert!(body_text(&no_source).contains("No source loaded"));
}

#[test]
fn audio_is_jailed_and_streamed_from_the_output_dir() {
    let dir = scratch("route-audio");
    fs::write(dir.join("a.mp3"), b"id3").unwrap();
    let mut pult = pult_in(&dir);
    let ok = route(&mut pult, "tok", &get("/audio/a.mp3", Some("tok"), None));
    assert_eq!(ok.status, 200);
    assert_eq!(ok.content_type, "audio/mpeg");
    assert!(matches!(ok.body, Body::File(_)));
    assert_eq!(
        route(&mut pult, "tok", &get("/audio/../x.mp3", Some("tok"), None)).status,
        404
    );
}

#[test]
fn a_real_socket_gets_the_same_answer_a_phone_would() {
    let dir = scratch("socket");
    fs::write(dir.join("take.wav"), b"RIFF").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let pult = pult_in(&dir);
    thread::spawn(move || serve_listener(listener, pult, "s3cret".into()));

    let exchange = |raw: &str| -> String {
        let mut s = TcpStream::connect(addr).unwrap();
        s.write_all(raw.as_bytes()).unwrap();
        s.shutdown(Shutdown::Write).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    };

    let state = exchange("GET /api/state?t=s3cret HTTP/1.1\r\nHost: x\r\n\r\n");
    assert!(state.starts_with("HTTP/1.1 200 OK"), "{state}");
    assert!(state.contains("\"amc\""), "{state}");

    let denied = exchange("GET /api/state HTTP/1.1\r\nHost: x\r\n\r\n");
    assert!(denied.starts_with("HTTP/1.1 403 Forbidden"), "{denied}");

    let audio = exchange("GET /audio/take.wav HTTP/1.1\r\nX-Pult-Token: s3cret\r\n\r\n");
    assert!(audio.starts_with("HTTP/1.1 200 OK"), "{audio}");
    assert!(audio.contains("Content-Type: audio/wav"), "{audio}");
    assert!(audio.ends_with("RIFF"), "{audio}");

    let big = format!(
        "POST /api/source HTTP/1.1\r\nX-Pult-Token: s3cret\r\nContent-Length: {}\r\n\r\n",
        MAX_BODY + 1
    );
    let too_big = exchange(&big);
    assert!(too_big.starts_with("HTTP/1.1 413"), "{too_big}");
}

#[test]
fn amc_post_applies_the_line_saves_the_checkpoint_and_reports_errors() {
    let dir = scratch("route-amc");
    let mut pult = pult_in(&dir);
    let body = br#"{"line": "amc w 3 s 99 zzz 1 snap"}"#;
    let resp = route(
        &mut pult,
        "tok",
        &Request {
            method: "POST".into(),
            path: "/api/amc".into(),
            query_token: None,
            header_token: Some("tok".into()),
            body: body.to_vec(),
        },
    );
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let v: Value = serde_json::from_str(&body_text(&resp)).expect("json");
    assert_eq!(v["ok"], json!(true));
    assert_eq!(
        v["result"]["errors"].as_array().map(Vec::len),
        Some(2),
        "{v}"
    );
    assert!(
        v["result"]["amc"]
            .as_str()
            .unwrap()
            .starts_with("amc m rw l 0 w 3"),
        "{v}"
    );
    assert_eq!(pult.state.window_divider, 3, "the good half is applied");
    assert!(pult.state.snap);
    assert!(
        pult.error.as_deref().unwrap_or("").contains("s: 99"),
        "{:?}",
        pult.error
    );
    let saved = SessionState::load(&dir.join("no-session.json")).expect("checkpoint written");
    assert_eq!(saved.window_divider, 3);
}

#[test]
fn fib_trie_yields_each_global_host_address_once_in_order() {
    let text = "Main:\n\
  +-- 0.0.0.0/0 3 0 5\n\
     |-- 0.0.0.0\n\
        /0 universe UNICAST\n\
     +-- 127.0.0.0/8 2 0 2\n\
        |-- 127.0.0.0\n\
           /8 host LOCAL\n\
        |-- 127.0.0.1\n\
           /32 host LOCAL\n\
     +-- 192.168.8.0/24 2 0 2\n\
        |-- 192.168.8.5\n\
           /32 host LOCAL\n\
        |-- 192.168.8.255\n\
           /32 link BROADCAST\n\
     |-- 169.254.1.1\n\
        /32 host LOCAL\n\
     |-- 100.81.222.19\n\
        /32 host LOCAL\n\
     |-- 192.168.8.5\n\
        /32 host LOCAL\n";
    assert_eq!(parse_fib_trie(text), vec!["192.168.8.5", "100.81.222.19"]);
    assert!(parse_fib_trie("").is_empty());
}

#[test]
fn phone_addresses_put_the_lan_first_and_the_overlay_last() {
    let ordered = sort_for_phone(vec![
        "100.81.222.19".into(),
        "169.254.3.3".into(),
        "10.0.0.7".into(),
        "192.168.8.5".into(),
        "172.20.1.1".into(),
    ]);
    assert_eq!(
        ordered,
        vec![
            "192.168.8.5",
            "10.0.0.7",
            "172.20.1.1",
            "100.81.222.19",
            "169.254.3.3"
        ]
    );
}

#[test]
fn banner_names_every_address_and_says_when_it_could_not_read_them() {
    let token = "T0K";
    let lines = banner(
        "/out",
        "0.0.0.0",
        8731,
        token,
        &["192.168.8.5".to_string(), "100.81.222.19".to_string()],
    );
    assert_eq!(lines[0], "grainneukeln pult");
    assert_eq!(lines[1], "  output   /out");
    assert_eq!(lines[2], "  open     http://192.168.8.5:8731/?t=T0K");
    assert_eq!(lines[3], "  or       http://100.81.222.19:8731/?t=T0K");
    assert!(lines
        .last()
        .unwrap()
        .starts_with("  LAN only. The token is in the URL;"));
    let none = banner("/out", "0.0.0.0", 9000, token, &[]);
    assert_eq!(none[2], "  open     http://0.0.0.0:9000/?t=T0K");
    assert!(none[3].contains("could not read this host's addresses"));
}

#[test]
fn this_host_gets_a_usable_or_no_address_never_a_fabricated_one() {
    // Every address the discovery returns is a real IPv4 literal (the connect trick answers the routing table).
    for ip in lan_addresses() {
        assert!(ip.parse::<std::net::Ipv4Addr>().is_ok(), "{ip}");
    }
}

#[test]
fn token_is_python_token_urlsafe_nine() {
    // 0xfb 0xff 0xbf is the 24-bit group that encodes to "-_-_" in base64url (sextets 62, 63, 62, 63).
    assert_eq!(base64url(&[0xfb, 0xff, 0xbf]), "-_-_");
    // Python token_urlsafe(9) is 12 characters with no padding; every token is fresh and in the alphabet.
    let a = random_token().expect("OS randomness");
    let b = random_token().expect("OS randomness");
    assert_eq!(a.len(), 12);
    assert!(a
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    assert_ne!(a, b);
}

fn post_req(path: &str, token: &str, body: &[u8]) -> Request {
    Request {
        method: "POST".into(),
        path: path.into(),
        query_token: None,
        header_token: Some(token.into()),
        body: body.to_vec(),
    }
}

#[test]
fn source_load_runs_off_the_lock_and_lands_the_python_state() {
    let dir = scratch("route-source");
    let wav = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/seam2_click_120bpm_22050.wav"
    );
    let pult = Arc::new(Mutex::new(pult_in(&dir)));
    let body = json!({"value": wav}).to_string();
    let resp = source_route(
        &pult,
        "tok",
        &post_req("/api/source", "tok", body.as_bytes()),
    )
    .expect("a source post is routed here");
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    assert!(body_text(&resp).contains("\"loading\""));
    assert_eq!(
        pult.lock().unwrap().busy.as_deref(),
        Some("loading"),
        "busy until the decode finishes"
    );

    let deadline = Instant::now() + Duration::from_secs(120);
    while pult.lock().unwrap().busy.is_some() {
        assert!(Instant::now() < deadline, "the load did not finish");
        thread::sleep(Duration::from_millis(50));
    }
    let p = pult.lock().unwrap();
    assert!(p.state.loaded);
    assert_eq!(p.state.source_path, wav);
    assert_eq!(
        p.state.sample_length_ms, 510,
        "the beat period, as Python sets it"
    );
    assert_eq!(
        p.message,
        "✓ loaded seam2_click_120bpm_22050.wav · 23 beats"
    );
    assert!(p.error.is_none());
}

#[test]
fn a_second_load_while_busy_is_refused_and_a_bad_file_is_a_status() {
    let dir = scratch("route-source-busy");
    let mut p = pult_in(&dir);
    let first = p.begin_load("/no/such/first.wav").unwrap();
    assert_eq!(
        p.begin_load("/no/such/second.wav").unwrap_err(),
        "busy: loading"
    );
    p.finish_load(&first, Err("no such file".into()));
    assert!(!p.state.loaded);
    assert_eq!(p.error.as_deref(), Some("load failed: no such file"));
    assert!(p.busy.is_none(), "busy clears on failure too");
    assert_eq!(p.begin_load("   ").unwrap_err(), "nothing to load");
}

#[test]
fn a_relative_source_resolves_inside_the_output_dir_and_a_url_is_not_faked() {
    let dir = scratch("route-source-rel");
    fs::write(dir.join("take.wav"), b"RIFF").unwrap();
    let p = pult_in(&dir);
    let resolved = p.resolve_source("take.wav").unwrap();
    assert_eq!(
        PathBuf::from(&resolved),
        fs::canonicalize(dir.join("take.wav")).unwrap()
    );
    assert_eq!(
        p.resolve_source("artist - track").unwrap(),
        "artist - track"
    );

    let pult = Arc::new(Mutex::new(pult_in(&dir)));
    // A pult with no fetcher refuses the URL by name, never as a bad file.
    pult.lock().unwrap().fetch_url = None;
    let url = json!({"value": "https://example.invalid/x"}).to_string();
    let refused = source_route(
        &pult,
        "tok",
        &post_req("/api/source", "tok", url.as_bytes()),
    )
    .unwrap();
    assert_eq!(refused.status, 501);
    assert!(
        pult.lock().unwrap().busy.is_none(),
        "a refused URL never marks busy"
    );
}

#[test]
fn a_url_source_is_fetched_then_loaded_and_a_failed_fetch_is_a_status() {
    let dir = scratch("route-source-url");
    let wav = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/seam2_click_120bpm_22050.wav"
    );
    let copy = dir.join("fetched.wav");
    fs::copy(wav, &copy).unwrap();
    let pult = Arc::new(Mutex::new(pult_in(&dir)));
    let asked: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    {
        let asked = Arc::clone(&asked);
        let copy = copy.clone();
        pult.lock().unwrap().fetch_url = Some(Arc::new(move |url: &str, _dir: &Path| {
            asked.lock().unwrap().push(url.to_string());
            Ok(copy.clone())
        }));
    }
    let body = json!({"value": "https://example.invalid/v"}).to_string();
    let resp = source_route(
        &pult,
        "tok",
        &post_req("/api/source", "tok", body.as_bytes()),
    )
    .unwrap();
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    // The fetch runs on the load worker after the route returns, so wait for the load before reading what it
    // asked: the record is written by that thread, and asserting first races it on a fast machine.
    let deadline = Instant::now() + Duration::from_secs(120);
    while pult.lock().unwrap().busy.is_some() {
        assert!(Instant::now() < deadline, "the fetched load did not finish");
        thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        asked.lock().unwrap().as_slice(),
        ["https://example.invalid/v"]
    );
    let p = pult.lock().unwrap();
    assert!(p.state.loaded);
    assert_eq!(p.state.source_path, copy.to_string_lossy());
    assert!(p.error.is_none(), "{:?}", p.error);
    drop(p);

    // A fetch error is the status line, with busy cleared, and the URL is the named source.
    pult.lock().unwrap().state.loaded = false;
    pult.lock().unwrap().fetch_url =
        Some(Arc::new(|_: &str, _: &Path| Err("no network".to_string())));
    let resp = source_route(
        &pult,
        "tok",
        &post_req("/api/source", "tok", body.as_bytes()),
    )
    .unwrap();
    assert_eq!(resp.status, 200);
    let deadline = Instant::now() + Duration::from_secs(120);
    while pult.lock().unwrap().busy.is_some() {
        assert!(Instant::now() < deadline, "the failed fetch did not finish");
        thread::sleep(Duration::from_millis(50));
    }
    let p = pult.lock().unwrap();
    assert_eq!(
        p.error.as_deref(),
        Some("load failed: download failed: no network")
    );
    assert!(!p.state.loaded, "a failed fetch loads nothing");
}

#[test]
fn a_two_axis_series_is_four_labelled_steps_and_a_bad_token_refuses() {
    let base: Vec<String> = ["amc", "m", "rw", "seed", "3"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let steps = series_steps(&base, "l [120,250] w [4,8]").unwrap();
    assert_eq!(steps.len(), 4, "two axes of two values are four renders");
    let mut labels: Vec<String> = steps.iter().map(|s| s.label.clone().unwrap()).collect();
    labels.sort();
    labels.dedup();
    assert_eq!(
        labels.len(),
        4,
        "each combination is named apart: {labels:?}"
    );
    for step in &steps {
        assert_eq!(
            &step.tokens[..5],
            &base[..],
            "the base line leads every render"
        );
        assert!(
            step.tokens.len() > base.len(),
            "the combination's own tokens follow"
        );
    }
    assert!(
        series_steps(&base, "c [100,200]").is_err(),
        "an unsweepable key still refuses"
    );
}
