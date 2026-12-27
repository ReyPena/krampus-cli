//! Makes a tool a program of its own.

use std::io::{IsTerminal, Read, stdin};
use std::process::ExitCode;

use serde_json::{Value, json};

use crate::tool::{Answers, Tool};

/// The whole `main.rs` of a module: `krampus_kit::module!(krampus_hash::TOOL);`
#[macro_export]
macro_rules! module {
    ($tool:expr) => {
        fn main() -> std::process::ExitCode {
            $crate::program::main(&$tool, env!("CARGO_PKG_VERSION"))
        }
    };
}

pub fn main(tool: &Tool, version: &str) -> ExitCode {
    // The list of official modules is made from what the programs say about themselves.
    if std::env::args().nth(1).as_deref() == Some("--describe") {
        println!("{:#}", describe(tool, version));
        return ExitCode::SUCCESS;
    }
    match read().and_then(|answers| (tool.run)(&answers)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::FAILURE
        }
    }
}

/// The module as it is in `krampus.json`, without its programs.
fn describe(tool: &Tool, version: &str) -> Value {
    let questions = tool.questions.iter().map(
        |question| json!({ "name": question.name, "ask": question.ask, "required": question.required }),
    );
    json!({
        "name": tool.name,
        "category": tool.category,
        "about": tool.about,
        "version": version,
        "questions": questions.collect::<Vec<_>>(),
    })
}

fn read() -> Result<Answers, String> {
    if stdin().is_terminal() {
        return Err("This is a module of krampus. Install krampus to use it.".into());
    }
    let mut text = String::new();
    stdin()
        .read_to_string(&mut text)
        .map_err(|error| format!("Cannot read the answers: {error}"))?;
    parse(&text)
}

/// Reads `{"answers": {"file": "a.txt"}}`.
fn parse(text: &str) -> Result<Answers, String> {
    let given: Value =
        serde_json::from_str(text).map_err(|error| format!("Cannot read the answers: {error}"))?;
    let given = given["answers"]
        .as_object()
        .ok_or("There are no answers.")?;
    let mut answers = Answers::default();
    for (name, value) in given {
        answers.set(name, value.as_str().ok_or("An answer is not text.")?);
    }
    Ok(answers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::Question;

    #[test]
    fn reads_what_krampus_sends() {
        let answers = parse(r#"{"answers":{"file":"a.txt"}}"#).unwrap();
        assert_eq!(answers.get("file"), Some("a.txt"));
        assert_eq!(answers.get("other"), None);
        for wrong in ["", "{}", "[]", r#"{"answers":{"file":1}}"#] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn describes_itself_for_the_list() {
        const TOOL: Tool = Tool {
            category: "files",
            name: "goat",
            about: "Count goats",
            questions: &[Question::required("file", "Which file?")],
            run: |_| Ok(()),
        };
        let expected = json!({
            "name": "goat", "category": "files", "about": "Count goats", "version": "1.2.3",
            "questions": [{ "name": "file", "ask": "Which file?", "required": true }]
        });
        assert_eq!(describe(&TOOL, "1.2.3"), expected);
    }
}
