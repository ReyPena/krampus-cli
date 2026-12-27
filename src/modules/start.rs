//! Runs an installed module as a program of its own.
//!
//! The module gets its answers as JSON on its standard input, and prints for the user itself:
//! `{"answers": {"file": "a.txt"}}`. Questions that were left empty are not in there.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Write};
use std::process::{Command, ExitStatus, Stdio};

use serde_json::json;

use super::Installed;
use crate::store::Store;
use krampus_kit::ask;
use krampus_kit::tool::Answers;

pub fn start(installed: &Installed, answers: &Answers) -> Result<(), String> {
    let store = Store::open()?;
    let module = &installed.module;
    if module.needs_permission && !ask::yes("Do you have permission to test this?")? {
        return Err("Nothing was tested.".into());
    }
    let mut given = BTreeMap::new();
    for question in &module.questions {
        if question.password {
            given.insert(&question.name, ask::secret(&question.ask)?);
        } else if let Some(answer) = answers.get(&question.name) {
            given.insert(&question.name, answer.to_string());
        }
    }
    if !store.is_intact(installed) {
        return Err(format!(
            "{0} is missing or was changed after it was installed, so it was not run. \
             Get it again with: krampus modules install {0}",
            module.name
        ));
    }

    let cannot_run = |error| format!("Cannot run {}: {error}", module.name);
    let mut program = Command::new(store.program(&module.name))
        .stdin(Stdio::piped())
        .spawn()
        .map_err(cannot_run)?;
    let mut input = program.stdin.take().expect("its input is piped");
    let sent = input.write_all(json!({ "answers": given }).to_string().as_bytes());
    drop(input);
    let status = program.wait().map_err(cannot_run)?;
    match sent {
        // A module without questions may never read them.
        Err(error) if error.kind() != ErrorKind::BrokenPipe => Err(cannot_run(error)),
        _ => outcome(&module.name, status),
    }
}

fn outcome(name: &str, status: ExitStatus) -> Result<(), String> {
    match status.code() {
        Some(0) => Ok(()),
        // It has said why itself, so there is nothing to add.
        Some(1) => Err(String::new()),
        // Ctrl-c leaves krampus too, as it does in a built-in tool.
        Some(130) => std::process::exit(130),
        Some(code) => Err(format!("{name} stopped with error {code}.")),
        None => Err(format!("{name} was stopped before it was done.")),
    }
}
