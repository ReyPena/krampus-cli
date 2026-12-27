//! Runs the real program, but only in ways that stop before the scan. Valid answers would send
//! packets to every device on the network, so no test here may use them.

use std::io::Write;
use std::process::{Command, Output, Stdio};

fn module(arguments: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_krampus-hosts"))
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // `--describe` may end before it is given anything.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

#[test]
fn describes_itself() {
    let output = module(&["--describe"], "");
    assert!(output.status.success());
    // The whole text, so it is also known to be valid JSON.
    let expected = r#"{
  "about": "Find devices on your network",
  "category": "network",
  "name": "hosts",
  "questions": [],
  "version": "VERSION"
}
"#
    .replace("VERSION", env!("CARGO_PKG_VERSION"));
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
}

#[test]
fn stops_before_the_scan_without_proper_answers() {
    for (input, message) in [
        ("", "Cannot read the answers: "),
        ("goat", "Cannot read the answers: "),
        (r#"{"answers":{}"#, "Cannot read the answers: "),
        ("{}", "There are no answers."),
        (r#"{"answers":[]}"#, "There are no answers."),
        (r#"{"answers":{"file":1}}"#, "An answer is not text."),
    ] {
        let output = module(&[], input);
        assert_eq!(output.status.code(), Some(1), "{input}");
        // The scan starts by printing where it looks.
        assert!(output.stdout.is_empty(), "{input}");
        let problem = String::from_utf8_lossy(&output.stderr);
        assert!(problem.starts_with(message), "{input}: {problem}");
    }
}
