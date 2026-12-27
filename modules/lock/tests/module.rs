//! Runs the real program, the way krampus does. What needs a password is tested in `lib.rs`.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Runs the module in a folder. Fails instead of waiting when it asks for a password.
fn module(folder: &Path, args: &[&str], input: &str) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_krampus-lock"));
    command
        .current_dir(folder)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // In the background, so it cannot take over the terminal the tests are run from.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);

    let mut program = command.spawn().unwrap();
    // `--describe` may be done before it is sent anything.
    let _ = program.stdin.take().unwrap().write_all(input.as_bytes());

    let start = Instant::now();
    while program.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(20) {
            program.kill().unwrap();
            program.wait().unwrap();
            panic!("the module is still waiting, maybe for a password");
        }
        sleep(Duration::from_millis(10));
    }
    program.wait_with_output().unwrap()
}

/// Checks that the module refuses a file, and returns what it says about it.
fn refused(folder: &Path, answers: &str) -> String {
    let output = module(folder, &[], &format!(r#"{{"answers":{answers}}}"#));
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    String::from_utf8(output.stderr).unwrap()
}

/// An empty folder for one test.
fn folder(test: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("lock-{test}"));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn needs_a_file() {
    let folder = folder("answer");
    for answers in ["{}", r#"{"file":" "}"#] {
        assert_eq!(refused(&folder, answers), "Enter a file.\n");
    }
}

#[test]
fn refuses_missing_files_and_folders() {
    let folder = folder("refuse");
    let missing = refused(&folder, r#"{"file":"missing.txt"}"#);
    assert!(
        missing.starts_with("Cannot read missing.txt: "),
        "{missing}"
    );
    assert_eq!(
        refused(&folder, r#"{"file":"."}"#),
        "This is a folder. Krampus locks one file at a time.\n"
    );
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
}

#[test]
fn never_overwrites() {
    let folder = folder("overwrite");
    // Only the start of a locked file matters here.
    for (file, text, output) in [
        ("note.txt", "hello", "note.txt.age"),
        ("list.txt.age", "age-encryption.org/v1\n", "list.txt"),
    ] {
        fs::write(folder.join(file), text).unwrap();
        fs::write(folder.join(output), "mine").unwrap();
        assert_eq!(
            refused(&folder, &format!(r#"{{"file":"{file}"}}"#)),
            format!("{output} already exists. Move or rename it first.\n")
        );
        assert_eq!(fs::read_to_string(folder.join(file)).unwrap(), text);
        assert_eq!(fs::read_to_string(folder.join(output)).unwrap(), "mine");
    }
}

#[test]
fn describes_itself() {
    let output = module(&folder("describe"), &["--describe"], "");
    assert!(output.status.success());
    // The whole text, so there is no need for something that reads JSON.
    let expected = r#"{
  "about": "Encrypt or decrypt a file with a password",
  "category": "encryption",
  "name": "lock",
  "questions": [
    {
      "ask": "Which file? (a locked one is unlocked)",
      "name": "file",
      "required": true
    }
  ],
  "version": "VERSION"
}
"#;
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        expected.replace("VERSION", env!("CARGO_PKG_VERSION"))
    );
}
