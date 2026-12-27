//! Adds, installs and removes modules with the real program, from a server on this computer.

mod server;

use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use server::Server;
use sha2::{Digest, Sha256};

const PROGRAM: &[u8] = b"#!/bin/sh\ntouch it-ran\n";

/// A user with an empty krampus folder, and a server with the files of a source.
struct Test {
    home: PathBuf,
    server: Server,
}

impl Test {
    fn new(name: &str) -> Self {
        let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("modules-{name}"));
        let _ = std::fs::remove_dir_all(&home);
        let server = Server::new();
        Self { home, server }
    }

    fn serve(&self, path: &str, body: impl Into<Vec<u8>>) {
        self.server.serve(path, body);
    }

    fn module(&self, name: &str, version: &str) -> Value {
        self.module_with(PROGRAM, name, version)
    }

    fn module_with(&self, program: &[u8], name: &str, version: &str) -> Value {
        let system = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        let sha256: String = Sha256::digest(program)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        json!({
            "name": name, "category": "test", "about": "Does a test", "version": version,
            "binaries": { system: { "url": format!("{}/program", self.server.address), "sha256": sha256 } }
        })
    }

    /// Offers these modules at `path` and adds it as a source.
    fn add(&self, path: &str, modules: Value) {
        self.serve("/program", PROGRAM);
        self.serve(path, json!({ "modules": modules }).to_string());
        let added = self.run(&["add", &format!("{}{path}", self.server.address), "--yes"]);
        assert!(added.0, "{}", added.1);
    }

    /// Installs a module that is this shell script.
    #[cfg(unix)]
    fn install(&self, script: &str, change: impl Fn(&mut Value)) {
        let mut module = self.module_with(script.as_bytes(), "scan", "0.1.0");
        change(&mut module);
        self.add("/krampus.json", json!([module]));
        self.serve("/program", script);
        self.works(&["install", "scan"], "Installed");
    }

    /// Runs `krampus modules`. Gives whether it worked, and everything it printed.
    fn run(&self, arguments: &[&str]) -> (bool, String) {
        self.krampus(&[&["modules"], arguments].concat())
    }

    fn krampus(&self, arguments: &[&str]) -> (bool, String) {
        let output = Command::new(env!("CARGO_BIN_EXE_krampus"))
            .args(arguments)
            .env("KRAMPUS_HOME", &self.home)
            .env("NO_PROXY", "127.0.0.1")
            .env(
                "KRAMPUS_OFFICIAL",
                format!("{}/official.json", self.server.address),
            )
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let text = [output.stdout, output.stderr].concat();
        (output.status.success(), String::from_utf8(text).unwrap())
    }

    fn fails(&self, arguments: &[&str], why: &str) {
        let (ok, text) = self.run(arguments);
        assert!(!ok && text.contains(why), "{text}");
    }

    fn works(&self, arguments: &[&str], shows: &str) {
        let (ok, text) = self.run(arguments);
        assert!(ok && text.contains(shows), "{text}");
    }

    fn program(&self, name: &str) -> PathBuf {
        let file = format!("krampus-{name}{}", std::env::consts::EXE_SUFFIX);
        self.home.join("modules").join(file)
    }

    fn source(&self, path: &str) -> String {
        format!(
            "{}{path}",
            self.server.address.trim_start_matches("http://")
        )
    }
}

#[test]
fn looking_changes_nothing() {
    let test = Test::new("looking");
    test.works(&["list"], "No sources yet");
    test.fails(&["install", "scan"], "No sources yet");
    test.fails(&["remove", "scan"], "no module or source");
    assert!(!test.home.exists());
}

#[test]
fn adds_installs_and_removes() {
    let test = Test::new("whole");
    test.add("/krampus.json", json!([test.module("scan", "0.1.0")]));
    test.works(&["list"], "Does a test");
    assert!(!test.program("scan").exists(), "adding downloads nothing");

    test.works(&["install", "scan"], "Its checksum matches");
    assert_eq!(std::fs::read(test.program("scan")).unwrap(), PROGRAM);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(test.program("scan"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o755);
    }
    test.works(&["list"], "installed");
    test.works(&["install", "scan"], "already installed");

    let source = test.source("/krampus.json");
    test.fails(&["remove", &source], "Remove the modules");
    test.works(&["remove", "scan"], "Removed scan");
    assert!(!test.program("scan").exists());
    test.works(&["remove", &source], "Removed");
    test.works(&["list"], "No sources yet");
}

#[test]
fn a_source_needs_a_yes() {
    let test = Test::new("trust");
    test.serve("/krampus.json", json!({ "modules": [] }).to_string());
    let address = format!("{}/krampus.json", test.server.address);
    // Nobody can say yes here.
    test.fails(&["add", &address], "not reviewed");
    assert!(!test.home.exists());
    test.works(&["add", &address, "--yes"], "Added");
    test.fails(&["add", &address, "--yes"], "already added");
}

#[test]
fn a_wrong_checksum_installs_nothing_and_keeps_the_old_one() {
    let test = Test::new("checksum");
    test.add("/krampus.json", json!([test.module("scan", "0.1.0")]));
    test.serve("/program", "something else");
    test.fails(&["install", "scan"], "does not match its checksum");
    assert!(!test.home.join("modules").exists());

    test.serve("/program", PROGRAM);
    test.works(&["install", "scan"], "Installed");
    let newer = json!({ "modules": [test.module("scan", "0.2.0")] });
    test.serve("/krampus.json", newer.to_string());
    test.works(&["list"], "0.1.0 installed");
    test.serve("/program", "something else");
    test.fails(&["install", "scan"], "does not match its checksum");
    assert_eq!(std::fs::read(test.program("scan")).unwrap(), PROGRAM);
    test.works(&["list"], "0.1.0 installed");

    test.serve("/program", PROGRAM);
    test.works(&["install", "scan"], "Installed");
    let (_, list) = test.run(&["list"]);
    assert!(
        list.contains("installed") && !list.contains("0.1.0"),
        "{list}"
    );
}

#[test]
fn installing_never_runs_the_program() {
    let test = Test::new("no-run");
    test.add("/krampus.json", json!([test.module("scan", "0.1.0")]));
    test.works(&["install", "scan"], "Installed");
    test.works(&["list"], "scan");
    for folder in [test.home.join("modules"), test.home.clone(), ".".into()] {
        assert!(!folder.join("it-ran").exists());
    }
}

#[test]
fn two_sources_with_the_same_module_need_a_choice() {
    let test = Test::new("two");
    test.add("/a.json", json!([test.module("scan", "0.1.0")]));
    test.add("/b.json", json!([test.module("scan", "9.0.0")]));
    let (a, b) = (test.source("/a.json"), test.source("/b.json"));
    test.fails(&["install", "scan"], "more than one source");
    test.fails(
        &["install", "scan", "--from", "nowhere"],
        "no source called",
    );
    test.works(&["install", "scan", "--from", &a], "Installed");
    test.fails(&["install", "scan", "--from", &b], "already installed from");
}

#[test]
fn refuses_what_cannot_be_installed() {
    let test = Test::new("refuse");
    let mut other = test.module("other", "0.1.0");
    other["binaries"] = json!({});
    let modules = json!([
        test.module("ports", "1.0.0"),
        test.module("modules", "1.0.0"),
        other
    ]);
    test.add("/krampus.json", modules);
    test.fails(&["install", "ports"], "already has its own");
    test.fails(&["install", "modules"], "already has its own");
    test.fails(&["install", "other"], "has no program for");
    test.fails(&["install", "nothing"], "no module called");
}

#[test]
fn explains_broken_and_missing_lists() {
    let test = Test::new("broken");
    let address = format!("{}/krampus.json", test.server.address);
    test.fails(&["add", &address, "--yes"], "There is nothing at");
    test.serve("/krampus.json", "<html>");
    test.fails(&["add", &address, "--yes"], "is broken");
    test.serve("/krampus.json", " ".repeat(1024 * 1024 + 1));
    test.fails(&["add", &address, "--yes"], "Cannot read");
    assert!(!test.home.exists());
}

#[test]
fn a_source_that_is_gone_still_shows_what_is_installed() {
    let test = Test::new("gone");
    test.add("/krampus.json", json!([test.module("scan", "0.1.0")]));
    test.works(&["install", "scan"], "Installed");
    test.server.clear();
    test.works(&["list"], "There is nothing at");
    test.works(&["list"], "Does a test");
    test.works(&["remove", "scan"], "Removed");
}

#[test]
fn a_damaged_file_is_reported_and_kept() {
    let test = Test::new("damaged");
    std::fs::create_dir_all(&test.home).unwrap();
    let file = test.home.join("modules.json");
    std::fs::write(&file, "{").unwrap();
    test.fails(&["list"], "is damaged");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{");
}

/// Modules are shell scripts here, so these do not run on Windows.
#[cfg(unix)]
mod running {
    use super::*;

    const SHOW: &str = "#!/bin/sh\ncat\n";

    fn questions(module: &mut Value) {
        module["questions"] = json!([
            { "name": "file", "ask": "Which file?", "required": true },
            { "name": "word", "ask": "Which word?" }
        ]);
    }

    #[test]
    fn a_module_gets_its_answers_and_shows_its_output() {
        let test = Test::new("answers");
        test.install(SHOW, questions);
        let (ok, text) = test.krampus(&["scan", "a \"b\".txt", "$(x)"]);
        assert!(ok);
        let sent: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            sent,
            json!({ "answers": { "file": "a \"b\".txt", "word": "$(x)" } })
        );

        let (_, text) = test.krampus(&["scan", "a.txt"]);
        let sent: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(sent, json!({ "answers": { "file": "a.txt" } }));
        assert!(!test.krampus(&["scan"]).0, "a required answer is missing");
    }

    #[test]
    fn help_lists_an_installed_module() {
        let test = Test::new("help");
        assert!(!test.krampus(&["--help"]).1.contains("Does a test"));
        assert!(!test.krampus(&["scan", "a"]).0);
        test.install(SHOW, questions);
        assert!(test.krampus(&["--help"]).1.contains("Does a test"));
        let help = test.krampus(&["scan", "--help"]).1;
        assert!(help.contains("Which file?") && help.contains("for legal use only"));
        test.works(&["remove", "scan"], "Removed");
        assert!(!test.krampus(&["scan", "a"]).0);
    }

    #[test]
    fn a_module_that_fails_makes_krampus_fail() {
        let test = Test::new("fails");
        test.install("#!/bin/sh\necho what went wrong\nexit 3\n", |_| ());
        let (ok, text) = test.krampus(&["scan"]);
        assert!(!ok && text.contains("what went wrong"));
        assert!(text.contains("scan stopped with error 3."), "{text}");
    }

    #[test]
    fn a_module_that_explains_its_problem_has_the_last_word() {
        let test = Test::new("explains");
        test.install("#!/bin/sh\necho what went wrong >&2\nexit 1\n", |_| ());
        assert_eq!(test.krampus(&["scan"]), (false, "what went wrong\n".into()));
    }

    #[test]
    fn a_module_may_ignore_its_answers() {
        let test = Test::new("ignores");
        test.install("#!/bin/sh\nexec <&-\necho done\n", |_| ());
        assert_eq!(test.krampus(&["scan"]), (true, "done\n".into()));
    }

    #[test]
    fn a_changed_program_is_not_run_until_it_is_installed_again() {
        let test = Test::new("changed");
        test.install("#!/bin/sh\necho good\n", |_| ());
        std::fs::write(test.program("scan"), "#!/bin/sh\necho bad\n").unwrap();
        let (ok, text) = test.krampus(&["scan"]);
        assert!(!ok && text.contains("was changed") && !text.contains("bad"));
        std::fs::remove_file(test.program("scan")).unwrap();
        assert!(!test.krampus(&["scan"]).0);
        test.works(&["install", "scan"], "Installed");
        assert_eq!(test.krampus(&["scan"]), (true, "good\n".into()));
    }

    #[test]
    fn permission_and_passwords_need_a_person() {
        let test = Test::new("permission");
        test.install(SHOW, |module| module["needs_permission"] = json!(true));
        let (ok, text) = test.krampus(&["scan"]);
        assert!(!ok && !text.contains("answers"), "{text}");

        let test = Test::new("password");
        test.install(SHOW, |module| {
            module["questions"] =
                json!([{ "name": "key", "ask": "Key?", "required": true, "password": true }]);
        });
        let (ok, text) = test.krampus(&["scan"]);
        assert!(!ok && !text.contains("answers"), "{text}");
        let (ok, text) = test.krampus(&["scan", "secret"]);
        assert!(!ok && text.contains("unexpected argument"), "{text}");
    }
}

#[test]
fn a_damaged_file_does_not_stop_the_built_in_tools() {
    let test = Test::new("damaged-tools");
    std::fs::create_dir_all(&test.home).unwrap();
    std::fs::write(test.home.join("modules.json"), "{").unwrap();
    assert!(
        test.krampus(&["hash", "5d41402abc4b2a76b9719d911017c592"])
            .0
    );
    let (ok, text) = test.krampus(&["scan"]);
    assert!(!ok && text.contains("is damaged"), "{text}");
}

/// Offers other versions of the modules that are already added.
fn publish(test: &Test, modules: Value) {
    test.serve("/krampus.json", json!({ "modules": modules }).to_string());
}

#[test]
fn updates_one_module_or_all_of_them() {
    let test = Test::new("update");
    let modules = |version| {
        let names = ["one", "two", "three"];
        json!(names.map(|name| test.module(name, version)))
    };
    test.add("/krampus.json", modules("0.1.0"));
    test.works(&["install", "one"], "Installed");
    test.works(&["install", "two"], "Installed");
    test.works(&["update"], "nothing to update");
    test.fails(&["update", "three"], "not installed");

    publish(&test, modules("0.2.0"));
    test.works(&["update", "one"], "Updated one 0.1.0 to 0.2.0");
    let (ok, text) = test.run(&["update"]);
    assert!(
        ok && text.contains("Updated two") && !text.contains("three"),
        "{text}"
    );
    test.works(&["update"], "nothing to update");

    publish(&test, modules("0.1.0"));
    test.works(&["update"], "nothing to update");
}

#[test]
fn a_pinned_module_stays() {
    let test = Test::new("pin");
    test.add("/krampus.json", json!([test.module("scan", "0.1.0")]));
    test.fails(&["pin", "scan"], "not installed");
    test.works(&["install", "scan"], "Installed");
    test.works(&["pin", "scan"], "stays at 0.1.0");
    publish(&test, json!([test.module("scan", "0.2.0")]));
    test.works(&["update"], "nothing to update");
    test.fails(&["update", "scan"], "is pinned at 0.1.0");
    test.fails(&["install", "scan"], "is pinned at 0.1.0");
    test.works(&["list"], "0.1.0 pinned");
    test.works(&["unpin", "scan"], "can be updated");
    test.works(&["update"], "Updated scan 0.1.0 to 0.2.0");
}

#[test]
fn a_failed_update_keeps_the_old_one_and_does_the_others() {
    let test = Test::new("update-fails");
    let modules = |version| json!([test.module("bad", version), test.module("good", version)]);
    test.add("/krampus.json", modules("0.1.0"));
    test.works(&["install", "bad"], "Installed");
    test.works(&["install", "good"], "Installed");
    let mut newer = modules("0.2.0");
    let system = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    newer[0]["binaries"][system]["sha256"] = json!("a".repeat(64));
    publish(&test, newer);
    let (ok, text) = test.run(&["update"]);
    assert!(!ok && text.contains("Updated good"), "{text}");
    assert!(
        text.contains("bad was not updated") && text.contains("checksum"),
        "{text}"
    );
    assert_eq!(std::fs::read(test.program("bad")).unwrap(), PROGRAM);
    test.works(&["list"], "0.1.0 installed");
}

/// A release build only gets official modules from GitHub, so these need a debug build.
#[cfg(debug_assertions)]
mod official {
    use super::*;

    fn offer(test: &Test, modules: Value) {
        test.serve("/program", PROGRAM);
        test.serve("/official.json", json!({ "modules": modules }).to_string());
    }

    #[test]
    fn are_added_by_name_and_trusted() {
        let test = Test::new("official");
        offer(&test, json!([test.module("headers", "0.1.0")]));
        // Nobody can say yes here, so this also shows that nothing is asked.
        test.works(&["add", "official"], "Added ReyPena/krampus-cli");
        test.fails(&["add", "official"], "already added");
        test.works(&["install", "headers"], "Installed headers");
    }

    #[test]
    fn a_built_in_tool_is_only_replaced_by_a_newer_one() {
        let test = Test::new("official-newer");
        offer(&test, json!([test.module("hash", "0.0.1")]));
        test.works(&["add", "official"], "built in");
        test.fails(&["install", "hash"], "built in");

        offer(&test, json!([test.module("hash", "99.0.0")]));
        test.works(&["install", "hash"], "Installed hash");
        let (_, help) = test.krampus(&["hash", "--help"]);
        assert!(help.contains("Does a test"), "{help}");

        test.works(&["remove", "hash"], "Removed hash");
        let (_, help) = test.krampus(&["hash", "--help"]);
        assert!(
            help.contains("word list"),
            "the built-in one is back: {help}"
        );
    }

    #[test]
    fn nobody_else_can_replace_a_built_in_tool() {
        let test = Test::new("official-only");
        test.add("/krampus.json", json!([test.module("lock", "99.0.0")]));
        test.fails(&["install", "lock"], "its own lock");
    }
}
