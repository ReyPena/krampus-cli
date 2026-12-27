//! Runs the real program against a small server on this computer.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

struct Server {
    port: u16,
    /// Everything it was asked for, headers included.
    requests: Arc<Mutex<Vec<String>>>,
}

/// Answers each path with the headers `answer` gives for it.
fn serve(answer: fn(&str) -> String) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let request: Vec<String> = BufReader::new(&stream)
                .lines()
                .map_while(Result::ok)
                .take_while(|line| !line.is_empty())
                .collect();
            let path = request
                .first()
                .and_then(|line| line.split(' ').nth(1))
                .unwrap_or_default()
                .to_string();
            seen.lock().unwrap().push(request.join("\n"));
            // The body never comes, so a program that waits for it fails.
            let _ = write!(
                stream,
                "HTTP/1.1 {}\r\nContent-Length: 1000000\r\n\r\n",
                answer(&path)
            );
        }
    });
    Server { port, requests }
}

fn check(site: &str) -> Output {
    let mut program = Command::new(env!("CARGO_BIN_EXE_krampus-headers"))
        .env("NO_PROXY", "127.0.0.1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let answers = serde_json::json!({ "answers": { "site": site } });
    let mut stdin = program.stdin.take().unwrap();
    stdin.write_all(answers.to_string().as_bytes()).unwrap();
    drop(stdin);
    program.wait_with_output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[test]
fn reports_good_weak_and_missing_headers() {
    let server = serve(|_| {
        "200 OK\r\n\
         Content-Security-Policy: script-src 'unsafe-inline'; frame-ancestors 'none'\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: no-referrer\r\n\
         Server: nginx/1.24.0"
            .into()
    });
    let output = check(&format!("http://127.0.0.1:{}/page", server.port));
    let expected = format!(
        "\
http://127.0.0.1:{}/page answered 200

strict-transport-security  skipped  needs https, and this page came without it
content-security-policy    weak     'unsafe-inline' lets injected scripts run
x-content-type-options     ok       browsers do not guess file types
x-frame-options            ok       covered by frame-ancestors in the policy
referrer-policy            ok       other sites do not see full addresses
permissions-policy         missing  does not limit camera, location and so on

These tell attackers which version to look up, so hide them:
server                     nginx/1.24.0

3 ok, 1 weak, 1 missing, 1 skipped, 1 header gives away a version
",
        server.port
    );
    assert_eq!(text(&output.stdout), expected);
    assert!(output.status.success());

    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].starts_with("GET /page HTTP/1.1"));
    let mut lines = requests[0].lines();
    assert!(lines.any(|line| line.eq_ignore_ascii_case("user-agent: krampus")));
}

#[test]
fn an_error_page_is_still_checked() {
    let server = serve(|_| "404 Not Found".into());
    let output = check(&format!("http://127.0.0.1:{}", server.port));
    assert!(output.status.success());
    let shown = text(&output.stdout);
    assert!(shown.contains("answered 404\nThis is an error page."));
    assert!(shown.contains("0 ok, 0 weak, 5 missing, 1 skipped\n"));
}

#[test]
fn prints_strange_values_safely() {
    let server = serve(|_| {
        format!(
            "200 OK\r\nServer: a/1.0 \u{9b}31m\u{202e}{}",
            "x".repeat(500)
        )
    });
    let output = check(&format!("http://127.0.0.1:{}", server.port));
    assert!(output.status.success());
    let shown = text(&output.stdout);
    assert!(shown.contains("a/1.0 ?"));
    assert!(
        shown
            .chars()
            .all(|c| c == '\n' || c == ' ' || c.is_ascii_graphic())
    );
    assert!(shown.lines().all(|line| line.len() <= 80));
}

#[test]
fn follows_redirects_on_the_same_site() {
    let server = serve(|path| match path {
        "/" => "302 Found\r\nLocation: /end".into(),
        _ => "200 OK\r\nX-Frame-Options: DENY".into(),
    });
    let output = check(&format!("http://127.0.0.1:{}", server.port));
    assert!(output.status.success());
    let shown = text(&output.stdout);
    assert!(shown.contains("/end answered 200"));
    assert!(shown.contains("other sites cannot frame it"));
}

#[test]
fn stops_before_another_site() {
    let server = serve(|_| "301 Moved\r\nLocation: https://other.invalid/secret".into());
    let output = check(&format!("http://127.0.0.1:{}", server.port));
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let problem = text(&output.stderr);
    assert!(problem.contains("127.0.0.1 leads to another site, other.invalid."));
    assert!(problem.contains("run this again with https://other.invalid\n"));
}

#[test]
fn gives_up_on_endless_redirects() {
    let server = serve(|_| "302 Found\r\nLocation: /".into());
    let output = check(&format!("http://127.0.0.1:{}", server.port));
    assert!(!output.status.success());
    assert!(text(&output.stderr).contains("redirects more than 5 times"));
    assert_eq!(server.requests.lock().unwrap().len(), 6);
}

#[test]
fn says_what_went_wrong() {
    // The listener is gone at the end of the line, which closes its port.
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let output = check(&format!("127.0.0.1:{port}"));
    assert!(!output.status.success());
    let problem = text(&output.stderr);
    assert!(problem.contains(&format!("Cannot read https://127.0.0.1:{port}: ")));
    assert!(problem.contains("start the address with http://"));

    let output = check("ftp://127.0.0.1");
    assert!(!output.status.success());
    assert!(text(&output.stderr).contains("is not a site"));
}
