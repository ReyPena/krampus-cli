//! The "Manage modules" part of the menu.

use std::fmt;

use inquire::{InquireError, Text, required};

use crate::menu::pick;
use crate::modules::{self, Offer};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Install,
    Remove,
    AddSource,
    RemoveSource,
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Install => "Install a module",
            Self::Remove => "Remove a module",
            Self::AddSource => "Add a source",
            Self::RemoveSource => "Remove a source",
        })
    }
}

/// Only what can be done now, so there are no empty lists to walk into.
fn actions(sources: usize, installed: usize) -> Vec<Action> {
    let mut actions = Vec::new();
    if sources > 0 {
        actions.push(Action::Install);
    }
    if installed > 0 {
        actions.push(Action::Remove);
    }
    actions.push(Action::AddSource);
    if sources > 0 {
        actions.push(Action::RemoveSource);
    }
    actions
}

/// Runs until the user goes back with esc.
pub fn run() -> Result<(), InquireError> {
    loop {
        let (sources, installed) = match modules::names() {
            Ok(names) => names,
            Err(problem) => {
                println!("{problem}\n");
                return Ok(());
            }
        };
        if sources.is_empty() {
            println!("No sources yet. Add one to get more tools.");
        }
        let actions = actions(sources.len(), installed.len());
        let Some(action) = pick("Manage modules", actions, "back")? else {
            println!();
            return Ok(());
        };
        let result = match action {
            Action::Install => install()?,
            Action::Remove => match pick("Remove which module?", installed, "back")? {
                Some(name) => modules::remove(&name),
                None => continue,
            },
            Action::AddSource => match address()? {
                Some(address) => modules::add(&address, false),
                None => continue,
            },
            Action::RemoveSource => match pick("Remove which source?", sources, "back")? {
                Some(name) => modules::remove(&name),
                None => continue,
            },
        };
        if let Err(problem) = result {
            println!("{problem}");
        }
        println!();
    }
}

fn install() -> Result<Result<(), String>, InquireError> {
    println!("Reading the sources...");
    let (offers, problems) = match modules::offers() {
        Ok(found) => found,
        Err(problem) => return Ok(Err(problem)),
    };
    for problem in problems {
        println!("{problem}");
    }
    if offers.is_empty() {
        println!("There is nothing new to install.");
        return Ok(Ok(()));
    }
    let picked = pick("Install which module?", offers, "back")?;
    Ok(picked.map_or(Ok(()), |Offer { name, source, .. }| {
        modules::install(&name, Some(&source))
    }))
}

fn address() -> Result<Option<String>, InquireError> {
    Text::new("Address of the repo?")
        .with_placeholder("https://github.com/owner/repo")
        .with_help_message("enter continue, esc back")
        .with_validator(required!("Type an address, or press esc to go back."))
        .prompt_skippable()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_only_what_can_be_done() {
        use Action::*;
        assert_eq!(actions(0, 0), [AddSource]);
        assert_eq!(actions(1, 0), [Install, AddSource, RemoveSource]);
        assert_eq!(actions(1, 2), [Install, Remove, AddSource, RemoveSource]);
    }
}
