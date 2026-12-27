//! Runs the real program the way a user does from the command line.

use std::net::TcpListener;
use std::process::{Command, Stdio};

struct Output {
    ok: bool,
    out: String,
    err: String,
}

fn krampus(arguments: &[&str]) -> Output {
    let output = Command::new(env!("CARGO_BIN_EXE_krampus"))
        .args(arguments)
        // Without the modules of whoever runs the tests.
        .env(
            "KRAMPUS_HOME",
            concat!(env!("CARGO_TARGET_TMPDIR"), "/no-modules"),
        )
        .stdin(Stdio::null())
        .output()
        .unwrap();
    Output {
        ok: output.status.success(),
        out: String::from_utf8(output.stdout).unwrap(),
        err: String::from_utf8(output.stderr).unwrap(),
    }
}

const TOOLS: [&str; 4] = ["ports", "hosts", "hash", "lock"];
const HELLO: &str = "5d41402abc4b2a76b9719d911017c592";

#[test]
fn help_lists_every_tool_and_the_warning() {
    let help = krampus(&["--help"]);
    assert!(help.ok);
    for tool in TOOLS {
        assert!(help.out.contains(&format!("\n  {tool} ")), "{tool}");
        let help = krampus(&[tool, "--help"]);
        assert!(help.ok && help.out.contains("for legal use only"), "{tool}");
    }
    assert!(help.out.contains("The author is not responsible"));
}

#[test]
fn version_matches_the_package() {
    let version = krampus(&["--version"]).out;
    assert_eq!(
        version.trim(),
        concat!("krampus ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn menu_without_a_terminal_shows_the_warning_and_explains() {
    let menu = krampus(&[]);
    assert!(!menu.ok);
    assert!(menu.out.contains("WARNING: for legal use only"));
    assert!(!menu.out.contains('\x1b'), "no color codes in a file");
    assert!(!menu.err.is_empty());
}

#[test]
fn unknown_tools_and_missing_answers_fail() {
    assert!(!krampus(&["nothing"]).ok);
    for tool in ["ports", "hash", "lock"] {
        assert!(!krampus(&[tool]).ok, "{tool}");
    }
}

#[test]
fn hash_identifies_and_searches() {
    let folder = env!("CARGO_TARGET_TMPDIR");
    let words = format!("{folder}/words.txt");
    std::fs::write(&words, "one\r\nhello\r\n").unwrap();

    assert!(krampus(&["hash", HELLO]).out.contains("MD5"));
    assert!(
        krampus(&["hash", HELLO, &words])
            .out
            .contains("Match  hello")
    );
    let none = krampus(&["hash", "900150983cd24fb0d6963f7d28e17f72", &words]);
    assert!(none.ok && none.out.contains("none in 2 words"));

    assert!(
        krampus(&["hash", "goat"])
            .err
            .contains("not look like a hash")
    );
    assert!(
        krampus(&["hash", HELLO, "missing.txt"])
            .err
            .contains("Cannot open")
    );
    let bcrypt = krampus(&["hash", "$2b$12$abcdefghijklmnopqrstuv", &words]);
    assert!(!bcrypt.ok && bcrypt.out.contains("bcrypt"));
}

#[test]
fn ports_finds_an_open_port() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let result = krampus(&["ports", "127.0.0.1", &port]);
    assert!(result.ok);
    assert!(result.out.contains(&format!("\n{port}")));
    assert!(result.out.contains("1 open, 0 closed, 0 did not answer"));

    assert!(
        krampus(&["ports", "127.0.0.1", "0"])
            .err
            .contains("not a port")
    );
}

#[test]
fn ports_tests_nothing_public_without_permission() {
    // An address reserved for documentation. Nobody can say yes here, so nothing is sent.
    let result = krampus(&["ports", "192.0.2.1", "80"]);
    assert!(!result.ok);
    assert!(!result.out.contains("Testing"));
}

#[test]
fn lock_needs_a_terminal_for_the_password() {
    let file = format!("{}/note.txt", env!("CARGO_TARGET_TMPDIR"));
    std::fs::write(&file, "hello").unwrap();
    let result = krampus(&["lock", &file]);
    assert!(!result.ok && !result.err.is_empty());
    assert!(!std::path::Path::new(&format!("{file}.age")).exists());
}

#[test]
fn stops_quietly_when_nobody_reads_on() {
    // As in `krampus hash ... | head -1`.
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let output = Command::new(env!("CARGO_BIN_EXE_krampus"))
        .args(["hash", HELLO])
        .stdin(Stdio::null())
        .stdout(writer)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
    assert!(output.status.success());
}
