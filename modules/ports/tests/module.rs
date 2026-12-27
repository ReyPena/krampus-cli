//! Runs the module the way krampus does, with the answers on its standard input.

use std::io::Write;
use std::net::TcpListener;
use std::process::{Command, Stdio};

struct Output {
    code: Option<i32>,
    out: String,
    err: String,
}

fn module() -> Command {
    Command::new(env!("CARGO_BIN_EXE_krampus-ports"))
}

fn run(mut program: Command, input: &str) -> Output {
    let mut running = program
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // This also closes the input, which is how the module knows it has everything.
    let sent = running.stdin.take().unwrap().write_all(input.as_bytes());
    sent.unwrap();
    let output = running.wait_with_output().unwrap();
    Output {
        code: output.status.code(),
        out: String::from_utf8(output.stdout).unwrap(),
        err: String::from_utf8(output.stderr).unwrap(),
    }
}

fn ports(address: &str, ports: &str) -> Output {
    let input = format!(r#"{{"answers":{{"address":"{address}","ports":"{ports}"}}}}"#);
    run(module(), &input)
}

#[test]
fn finds_an_open_port() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let result = ports("127.0.0.1", &port);
    assert_eq!(result.code, Some(0), "{}", result.err);
    assert!(result.out.starts_with("Testing 1 ports on 127.0.0.1\n"));
    assert!(result.out.contains(&format!("\n{port}")));
    assert!(result.out.contains("1 open, 0 closed, 0 did not answer"));
    assert_eq!(result.err, "");
}

#[test]
fn tests_the_common_ports_when_none_are_given() {
    // krampus leaves out questions that were left empty.
    let result = run(module(), r#"{"answers":{"address":"127.0.0.1"}}"#);
    assert_eq!(result.code, Some(0), "{}", result.err);
    assert!(result.out.starts_with("Testing 40 ports on 127.0.0.1\n"));
}

#[test]
fn explains_wrong_ports() {
    for (wrong, problem) in [
        ("0", "\"0\" is not a port from 1 to 65535.\n"),
        ("http", "\"http\" is not a port from 1 to 65535.\n"),
        ("20-10", "Write the range as 10-20.\n"),
    ] {
        let result = ports("127.0.0.1", wrong);
        assert_eq!(result.code, Some(1), "{wrong}");
        assert_eq!(result.err, problem);
        assert_eq!(result.out, "");
    }
}

#[test]
fn needs_an_address() {
    for input in [r#"{"answers":{}}"#, r#"{"answers":{"address":" "}}"#] {
        let result = run(module(), input);
        assert_eq!(result.code, Some(1), "{input}");
        assert_eq!(result.err, "Enter an address.\n");
        assert_eq!(result.out, "");
    }
}

/// Only on Unix, where a program can be started without the terminal the tests run in.
#[cfg(unix)]
#[test]
fn tests_nothing_public_without_permission() {
    use std::io::{Error, ErrorKind};
    use std::os::unix::process::CommandExt;

    unsafe extern "C" {
        safe fn setsid() -> i32;
    }

    let mut program = module();
    // The question opens the terminal itself, so it would wait for whoever runs the tests.
    // A session of its own has no terminal.
    // SAFETY: setsid may be called between fork and exec, and nothing here allocates.
    unsafe {
        program.pre_exec(|| match setsid() {
            -1 => Err(Error::from(ErrorKind::PermissionDenied)),
            _ => Ok(()),
        });
    }
    // An address reserved for documentation.
    let result = run(
        program,
        r#"{"answers":{"address":"192.0.2.1","ports":"80"}}"#,
    );
    assert_eq!(result.code, Some(1));
    assert!(!result.out.contains("Testing"), "{}", result.out);
    assert!(!result.err.is_empty());
}

#[test]
fn describes_itself() {
    let result = module().arg("--describe").output().unwrap();
    assert!(result.status.success());
    // The whole text, which shows it is valid JSON without a crate to read it.
    let expected = r#"{
  "about": "Find open ports on a machine",
  "category": "network",
  "name": "ports",
  "questions": [
    {
      "ask": "Which address or name?",
      "name": "address",
      "required": true
    },
    {
      "ask": "Which ports? (like 22,80,8000-8100, empty for common ones)",
      "name": "ports",
      "required": false
    }
  ],
  "version": "VERSION"
}
"#
    .replace("VERSION", env!("CARGO_PKG_VERSION"));
    assert_eq!(String::from_utf8(result.stdout).unwrap(), expected);
}
