//! The list of modules a source offers, and where that list is found.
//!
//! All of it is written by someone else, so nothing here is used before it is checked.

use std::collections::BTreeMap;

use semver::Version;
use serde::{Deserialize, Serialize};
use ureq::http::Uri;

use crate::fetch::is_local;

/// The file krampus looks for at the top of a repo.
const FILE: &str = "krampus.json";

/// The repo of krampus itself, which offers the official modules.
const OFFICIAL: &str = "ReyPena/krampus-cli";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub name: String,
    pub url: String,
    /// Its modules are updated without asking.
    #[serde(default)]
    pub auto_update: bool,
}

#[derive(Debug, Deserialize)]
struct Manifest {
    modules: Vec<Module>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Module {
    pub name: String,
    pub category: String,
    pub about: String,
    pub version: Version,
    #[serde(default)]
    pub questions: Vec<Question>,
    /// Asks for permission before the module is run.
    #[serde(default)]
    pub needs_permission: bool,
    /// One program for each system, such as `macos-aarch64`.
    pub binaries: BTreeMap<String, Binary>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Question {
    pub name: String,
    pub ask: String,
    #[serde(default)]
    pub required: bool,
    /// Typed without being shown, and never optional.
    #[serde(default)]
    pub password: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Binary {
    pub url: String,
    pub sha256: String,
}

/// Only an address on github.com gives a source this name.
pub fn is_official(source: &str) -> bool {
    source.eq_ignore_ascii_case(OFFICIAL)
}

impl Source {
    pub fn official() -> Self {
        let mut source = Self::new(&format!("github.com/{OFFICIAL}")).expect("it is a repo");
        // For the tests. A released krampus only ever looks at its own repo.
        if cfg!(debug_assertions)
            && let Ok(url) = std::env::var("KRAMPUS_OFFICIAL")
        {
            source.url = url;
        }
        source
    }

    /// Takes the address of a repo, or of the list itself.
    pub fn new(typed: &str) -> Result<Self, String> {
        let typed = typed.trim().trim_end_matches('/');
        let url = if typed.contains("://") {
            typed.to_string()
        } else {
            format!("https://{typed}")
        };
        check_url(&url, true)?;
        let uri: Uri = url.parse().map_err(|_| not_an_address(typed))?;
        let host = uri.host().unwrap_or_default().to_lowercase();
        let path = uri.path().trim_matches('/');
        if path.ends_with(".json") {
            let port = uri.port().map(|port| format!(":{port}"));
            return Ok(Self {
                name: format!("{host}{}/{path}", port.unwrap_or_default()),
                url,
                auto_update: false,
            });
        }

        let repo = path.strip_suffix(".git").unwrap_or(path);
        let is_repo = repo.split('/').count() == 2 && repo.split('/').all(|part| !part.is_empty());
        match host.trim_start_matches("www.") {
            "github.com" if is_repo => Ok(Self {
                name: repo.to_string(),
                url: format!("https://raw.githubusercontent.com/{repo}/HEAD/{FILE}"),
                auto_update: false,
            }),
            "gitlab.com" if is_repo => Ok(Self {
                name: format!("gitlab.com/{repo}"),
                url: format!("https://gitlab.com/{repo}/-/raw/HEAD/{FILE}"),
                auto_update: false,
            }),
            _ => Err(format!(
                "{typed} is not a GitHub or GitLab repo. For any other place, give the address of its {FILE} file."
            )),
        }
    }

    /// Reads the list this source sent.
    pub fn read(&self, text: &str) -> Result<Vec<Module>, String> {
        let manifest: Manifest = serde_json::from_str(text)
            .map_err(|error| format!("The module list of {} is broken: {error}", self.name))?;
        let modules = manifest.modules;
        for (i, module) in modules.iter().enumerate() {
            module.check(is_local(&self.url)).map_err(|problem| {
                format!("The module list of {} is broken: {problem}", self.name)
            })?;
            if modules[..i].iter().any(|other| other.name == module.name) {
                return Err(format!("{} lists {} twice.", self.name, module.name));
            }
        }
        Ok(modules)
    }
}

impl Module {
    /// The program for the computer krampus is running on.
    pub fn binary(&self) -> Option<&Binary> {
        self.binaries.get(&this_system())
    }

    fn check(&self, local: bool) -> Result<(), String> {
        // The name becomes a file name and a command.
        if !is_name(&self.name) {
            return Err(format!("{:?} is not a module name.", self.name));
        }
        let name = &self.name;
        for text in [&self.category, &self.about] {
            if !is_text(text) {
                return Err(format!("{name} has a description that cannot be shown."));
            }
        }
        for (i, question) in self.questions.iter().enumerate() {
            let repeated = self.questions[..i]
                .iter()
                .any(|other| other.name == question.name);
            // Its name is also used on the command line, which has a help of its own.
            let named = is_name(&question.name) && question.name != "help";
            let password_is_optional = question.password && !question.required;
            if !named || !is_text(&question.ask) || repeated || password_is_optional {
                return Err(format!("{name} has a question that cannot be asked."));
            }
        }
        if !self
            .questions
            .is_sorted_by_key(|question| !question.required)
        {
            return Err(format!("{name} has to ask its required questions first."));
        }
        for binary in self.binaries.values() {
            check_url(&binary.url, local)?;
            if binary.sha256.len() != 64 || !binary.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!("{name} has a program without a SHA-256 checksum."));
            }
        }
        Ok(())
    }
}

/// Such as `linux-x86_64`, `macos-aarch64` or `windows-x86_64`.
pub fn this_system() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// Only https, except for lists on this computer, so authors can try their modules.
fn check_url(url: &str, local: bool) -> Result<(), String> {
    let uri: Uri = url.parse().map_err(|_| not_an_address(url))?;
    let authority = uri.authority().ok_or_else(|| not_an_address(url))?;
    if authority.as_str().contains('@') {
        return Err("An address with a user name or password in it cannot be used.".into());
    }
    if uri.scheme_str() == Some("https") || (local && is_local(url)) {
        Ok(())
    } else {
        Err(format!(
            "{url} is not safe to use. It has to start with https://"
        ))
    }
}

fn not_an_address(typed: &str) -> String {
    format!("{typed:?} is not an address.")
}

/// Small letters, numbers and dashes, starting with a letter.
fn is_name(name: &str) -> bool {
    name.len() <= 32
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// One line without control characters, which could change what the terminal shows.
fn is_text(text: &str) -> bool {
    !text.trim().is_empty() && text.chars().count() <= 200 && !text.contains(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn source() -> Source {
        Source::new("github.com/goat/tools").unwrap()
    }

    fn module() -> Value {
        json!({
            "name": "scan",
            "category": "wifi",
            "about": "List networks",
            "version": "0.1.0",
            "questions": [{ "name": "card", "ask": "Which card?", "required": true }],
            "binaries": {
                "linux-x86_64": { "url": "https://example.com/scan", "sha256": "a".repeat(64) }
            },
            "something-new": true
        })
    }

    fn read(modules: Value) -> Result<Vec<Module>, String> {
        source().read(&json!({ "modules": modules }).to_string())
    }

    #[test]
    fn the_example_for_authors_is_valid() {
        let guide = include_str!("../../skills/krampus/creating-plugins.md");
        let (_, rest) = guide.split_once("```json\n").unwrap();
        let (example, _) = rest.split_once("```").unwrap();
        let example = example.replace("<64 hex digits>", &"a".repeat(64));
        let source = Source::new("http://127.0.0.1:8000/krampus.json").unwrap();
        assert_eq!(source.read(&example).unwrap()[0].name, "lines");
    }

    /// Changes one part of a good module.
    fn with(part: &str, value: Value) -> Result<Vec<Module>, String> {
        let mut module = module();
        *module.pointer_mut(part).unwrap() = value;
        read(json!([module]))
    }

    #[test]
    fn finds_the_list_of_a_repo() {
        let github = "https://raw.githubusercontent.com/goat/tools/HEAD/krampus.json";
        for typed in [
            "https://github.com/goat/tools",
            "https://github.com/goat/tools/",
            "https://github.com/goat/tools.git",
            "https://www.github.com/goat/tools",
            " github.com/goat/tools ",
        ] {
            let source = Source::new(typed).unwrap();
            assert_eq!(
                (source.name.as_str(), source.url.as_str()),
                ("goat/tools", github)
            );
        }
        let gitlab = Source::new("https://gitlab.com/goat/tools").unwrap();
        assert_eq!(gitlab.name, "gitlab.com/goat/tools");
        assert_eq!(
            gitlab.url,
            "https://gitlab.com/goat/tools/-/raw/HEAD/krampus.json"
        );
        let list = Source::new("https://example.com/a/list.json").unwrap();
        assert_eq!(list.name, "example.com/a/list.json");
        assert_eq!(list.url, "https://example.com/a/list.json");
    }

    #[test]
    fn refuses_other_addresses() {
        for typed in [
            "",
            "goat",
            "https://github.com/goat",
            "https://github.com/goat/tools/issues",
            "https://example.com/goat/tools",
            "http://example.com/list.json",
            "file:///etc/list.json",
            "https://me:secret@example.com/list.json",
        ] {
            assert!(Source::new(typed).is_err(), "{typed}");
        }
    }

    #[test]
    fn plain_http_is_only_for_this_computer() {
        assert!(Source::new("http://127.0.0.1:8000/krampus.json").is_ok());
        assert!(Source::new("http://127.0.0.1.example.com/krampus.json").is_err());
        // A list from the internet may not point at this computer.
        let here = json!("http://127.0.0.1/scan");
        assert!(with("/binaries/linux-x86_64/url", here).is_err());
    }

    #[test]
    fn reads_modules_and_skips_what_it_does_not_know() {
        let modules = read(json!([module()])).unwrap();
        assert_eq!(modules[0].name, "scan");
        assert_eq!(modules[0].version, Version::new(0, 1, 0));
        assert!(modules[0].questions[0].required && !modules[0].questions[0].password);
        assert!(!modules[0].needs_permission);
        assert!(read(json!([])).unwrap().is_empty());
    }

    #[test]
    fn refuses_names_that_are_not_safe_file_names() {
        for name in ["", "../scan", "a/b", "Scan", "-scan", "a b", "scan\n"] {
            assert!(with("/name", json!(name)).is_err(), "{name:?}");
        }
    }

    #[test]
    fn refuses_what_cannot_be_shown_or_trusted() {
        assert!(with("/about", json!("\u{1b}[2Jgone")).is_err());
        assert!(with("/category", json!("")).is_err());
        assert!(with("/version", json!("new")).is_err());
        assert!(with("/questions/0/ask", json!("a\nb")).is_err());
        assert!(with("/questions/0/name", json!("help")).is_err());
        assert!(with("/binaries/linux-x86_64/sha256", json!("abc")).is_err());
        assert!(
            with(
                "/binaries/linux-x86_64/url",
                json!("http://example.com/scan")
            )
            .is_err()
        );
        assert!(source().read("<html>").is_err());
    }

    #[test]
    fn refuses_repeated_modules_and_mixed_up_questions() {
        assert!(read(json!([module(), module()])).is_err());
        let question = |name, required| json!({ "name": name, "ask": "?", "required": required });
        let questions = |a, b| with("/questions", json!([a, b]));
        assert!(questions(question("a", true), question("b", false)).is_ok());
        assert!(questions(question("a", false), question("b", true)).is_err());
        assert!(questions(question("a", true), question("a", true)).is_err());
        let password =
            |required| json!([{ "name": "a", "ask": "?", "required": required, "password": true }]);
        assert!(with("/questions", password(true)).is_ok());
        assert!(with("/questions", password(false)).is_err());
    }
}
