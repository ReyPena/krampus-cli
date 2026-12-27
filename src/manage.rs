//! The "Manage modules" part of the menu.

use std::fmt;

use inquire::{InquireError, Text, required};

use crate::menu::pick;
use crate::modules::{self, Offer};
use crate::store::Store;
use crate::updates;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    /// With how many are behind.
    Update(usize),
    AddOfficial,
    Install,
    Remove,
    AddSource,
    RemoveSource,
    Settings,
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Update(1) => "Update 1 module",
            Self::Update(count) => return write!(f, "Update {count} modules"),
            Self::AddOfficial => "Add official modules",
            Self::Install => "Install a module",
            Self::Remove => "Remove a module",
            Self::AddSource => "Add a source",
            Self::RemoveSource => "Remove a source",
            Self::Settings => "Update settings",
        })
    }
}

/// Only what can be done now, so there are no empty lists to walk into.
fn actions(sources: usize, official: bool, installed: usize, behind: usize) -> Vec<Action> {
    let mut actions = Vec::new();
    if behind > 0 {
        actions.push(Action::Update(behind));
    }
    if !official {
        actions.push(Action::AddOfficial);
    }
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
    actions.push(Action::Settings);
    actions
}

/// Runs until the user goes back with esc.
pub fn run() -> Result<(), InquireError> {
    if let Some(problem) = updates::problem() {
        println!("The last check for updates had a problem. {problem}");
    }
    loop {
        let (sources, installed) = match names() {
            Ok(names) => names,
            Err(problem) => {
                println!("{problem}");
                return Ok(());
            }
        };
        if sources.is_empty() {
            println!("No sources yet. The official modules are a good start.");
        }
        let official = sources.iter().any(|source| modules::is_official(source));
        let actions = actions(
            sources.len(),
            official,
            installed.len(),
            updates::modules_behind(),
        );
        let Some(action) = pick("Manage modules", actions, "back")? else {
            return Ok(());
        };
        let result = match action {
            Action::Update(_) => modules::update(None),
            // The next thing anyone wants is to pick one.
            Action::AddOfficial => match modules::add("official", true) {
                Ok(()) => {
                    println!();
                    install()?
                }
                problem => problem,
            },
            Action::Install => install()?,
            Action::Settings => settings()?,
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

fn names() -> Result<(Vec<String>, Vec<String>), String> {
    let sources = modules::sources()?.into_iter().map(|source| source.name);
    let installed = modules::installed()?.into_iter().map(|m| m.module.name);
    Ok((sources.collect(), installed.collect()))
}

/// One thing that is on or off.
struct Switch {
    on: bool,
    what: What,
}

enum What {
    Check,
    Krampus,
    Source(String),
    /// With its version. On means that it is kept there.
    Pin(String, String),
}

impl fmt::Display for Switch {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "[{}] ", if self.on { 'x' } else { ' ' })?;
        match &self.what {
            What::Check => write!(f, "Look for updates once a day"),
            What::Krampus => write!(f, "Update krampus without asking"),
            What::Source(name) => write!(f, "Update modules from {name} without asking"),
            What::Pin(name, version) => write!(f, "Keep {name} at version {version}"),
        }
    }
}

fn switches(store: &Store) -> Result<Vec<Switch>, String> {
    let settings = updates::settings(store)?;
    let switch = |on, what| Switch { on, what };
    let mut switches = vec![
        switch(settings.check, What::Check),
        switch(settings.auto_update, What::Krampus),
    ];
    let sources = modules::sources()?.into_iter();
    switches.extend(sources.map(|s| switch(s.auto_update, What::Source(s.name))));
    let installed = modules::installed()?.into_iter();
    switches.extend(installed.map(|m| {
        let version = m.module.version.to_string();
        switch(m.pinned, What::Pin(m.module.name, version))
    }));
    Ok(switches)
}

/// Enter turns a setting on or off, until esc.
fn settings() -> Result<Result<(), String>, InquireError> {
    let store = match Store::open() {
        Ok(store) => store,
        Err(problem) => return Ok(Err(problem)),
    };
    loop {
        let switches = match switches(&store) {
            Ok(switches) => switches,
            Err(problem) => return Ok(Err(problem)),
        };
        let Some(Switch { on, what }) = pick("Update settings", switches, "back")? else {
            return Ok(Ok(()));
        };
        let result = match what {
            What::Check => updates::change_settings(&store, |settings| settings.check = !on),
            What::Krampus => {
                updates::change_settings(&store, |settings| settings.auto_update = !on)
            }
            What::Source(name) => modules::auto_update(&store, &name, !on),
            What::Pin(name, _) => modules::pin(&name, !on),
        };
        if result.is_err() {
            return Ok(result);
        }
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
        assert_eq!(actions(0, false, 0, 0), [AddOfficial, AddSource, Settings]);
        let one_source = [Install, AddSource, RemoveSource, Settings];
        assert_eq!(actions(1, true, 0, 0), one_source);
        let all = [
            Update(1),
            Install,
            Remove,
            AddSource,
            RemoveSource,
            Settings,
        ];
        assert_eq!(actions(1, true, 2, 1), all);
    }
}
