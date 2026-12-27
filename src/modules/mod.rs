//! Extra tools that are separate programs, added from a repo.
//!
//! A source is a list of modules somewhere on the internet. Installing a module downloads its
//! program and checks it. Adding, listing and installing never run it.

mod manifest;
mod start;

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use clap::{Arg, ArgAction, ArgMatches, Command};
use semver::Version;
use serde::{Deserialize, Serialize};

use crate::store::Store;
use crate::{fetch, goat, tools, updates};
use krampus_kit::ask;
use krampus_kit::tool::Tool;
pub use manifest::Question;
use manifest::{Module, this_system};
pub use manifest::{Source, is_official};
pub use start::start;

/// The command that manages modules, so no module can have this name.
pub const COMMAND: &str = "modules";
const STATE: &str = "modules.json";
const RESERVED: [&str; 3] = [COMMAND, "update", "help"];

const NO_SOURCES: &str = "\
No sources yet. Get the official modules with: krampus modules add official
Or add a repo with: krampus modules add <address>";

/// Everything krampus remembers about modules.
#[derive(Debug, Default, Serialize, Deserialize)]
struct State {
    sources: Vec<Source>,
    installed: Vec<Installed>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Installed {
    /// The name of the source it came from.
    source: String,
    pub module: Module,
    /// Stays at this version until it is unpinned.
    #[serde(default)]
    pub pinned: bool,
}

impl Installed {
    /// Only an official module may take the place of the tool that is built in, when it is
    /// newer. Anyone else could use the name to get the passwords typed into it.
    pub fn replaces(&self, tool: &Tool) -> bool {
        is_newer(&self.source, &self.module, tool)
    }
}

fn is_newer(source: &str, module: &Module, tool: &Tool) -> bool {
    let built_in = Version::parse(tool.version).expect("cargo checks the version");
    is_official(source) && module.version > built_in
}

/// A module that can be installed or updated.
pub struct Offer {
    pub name: String,
    pub source: String,
    module: Module,
    /// The version that is installed now.
    old: Option<Version>,
    /// Said only when there is more than one source.
    show_source: bool,
}

impl fmt::Display for Offer {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Module { version, about, .. } = &self.module;
        write!(f, "{:<12} {version:<8} {about}", self.name)?;
        if let Some(old) = &self.old {
            write!(f, ", you have {old}")?;
        }
        if self.show_source {
            write!(f, " ({})", self.source)?;
        }
        Ok(())
    }
}

pub fn command() -> Command {
    let name = || Arg::new("name").required(true);
    Command::new(COMMAND)
        .about("Add more tools from a repo")
        .after_help(goat::WARNING)
        .disable_help_subcommand(true)
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommands([
            Command::new("add")
                .about("Add a source of modules")
                .arg(
                    Arg::new("address")
                        .help("\"official\", a GitHub or GitLab repo, or the address of a krampus.json file")
                        .required(true),
                )
                .arg(
                    Arg::new("yes")
                        .long("yes")
                        .help("Trust this source without being asked")
                        .action(ArgAction::SetTrue),
                ),
            Command::new("list").about("Show the modules of every source"),
            Command::new("install")
                .about("Download a module and check it")
                .arg(name().help("The module to install"))
                .arg(
                    Arg::new("from")
                        .long("from")
                        .value_name("SOURCE")
                        .help("Which source, when more than one has this module"),
                ),
            Command::new("update")
                .about("Update every module, or one")
                .arg(Arg::new("name").help("The module to update")),
            Command::new("pin")
                .about("Keep a module at the version it has")
                .arg(name().help("The module to keep")),
            Command::new("unpin")
                .about("Let a module be updated again")
                .arg(name().help("The module to let go")),
            Command::new("remove")
                .about("Remove a module or a source")
                .arg(name().help("The module or source to remove")),
        ])
}

pub fn run(given: &ArgMatches) -> Result<(), String> {
    let (command, given) = given.subcommand().expect("clap requires a command");
    let text = |name| given.get_one::<String>(name).map(String::as_str);
    match command {
        "add" => {
            add(text("address").unwrap(), given.get_flag("yes"))?;
            println!("\nInstall one with: krampus modules install <name>");
            Ok(())
        }
        "list" => list(),
        "install" => install(text("name").unwrap(), text("from")),
        "update" => update(text("name")),
        "pin" => pin(text("name").unwrap(), true),
        "unpin" => pin(text("name").unwrap(), false),
        "remove" => remove(text("name").unwrap()),
        _ => unreachable!("clap only accepts known commands"),
    }
}

/// The installed modules, without asking any source.
pub fn installed() -> Result<Vec<Installed>, String> {
    installed_in(&Store::open()?)
}

pub fn installed_in(store: &Store) -> Result<Vec<Installed>, String> {
    Ok(store.state()?.installed)
}

pub fn sources() -> Result<Vec<Source>, String> {
    Ok(Store::open()?.state()?.sources)
}

/// What can be installed or updated here, and the sources that could not be read.
pub fn offers() -> Result<(Vec<Offer>, Vec<String>), String> {
    let state = Store::open()?.state()?;
    let (found, problems) = search(&state, None);
    let new = found.into_iter().filter(|(source, module)| {
        let installed = state.installed(&module.name);
        module.binary().is_some()
            && !is_taken(source, module)
            && installed.is_none_or(|installed| {
                installed.source == *source
                    && !installed.pinned
                    && installed.module.version < module.version
            })
    });
    let offers = new.map(|(source, module)| Offer {
        old: state
            .installed(&module.name)
            .map(|m| m.module.version.clone()),
        name: module.name.clone(),
        source,
        module,
        show_source: state.sources.len() > 1,
    });
    Ok((offers.collect(), problems))
}

/// Asks every source, or only `from`, for its modules.
fn search(state: &State, from: Option<&str>) -> (Vec<(String, Module)>, Vec<String>) {
    let mut found = Vec::new();
    let mut problems = Vec::new();
    for source in &state.sources {
        if from.is_some_and(|from| !source.name.eq_ignore_ascii_case(from)) {
            continue;
        }
        match fetch::text(&source.url).and_then(|text| source.read(&text)) {
            Ok(modules) => {
                found.extend(modules.into_iter().map(|m| (source.name.clone(), m)));
            }
            Err(problem) => problems.push(problem),
        }
    }
    (found, problems)
}

/// Whether krampus uses this name for something that the module cannot replace.
fn is_taken(source: &str, module: &Module) -> bool {
    RESERVED.contains(&module.name.as_str())
        || built_in(&module.name).is_some_and(|tool| !is_newer(source, module, tool))
}

fn built_in(name: &str) -> Option<&'static Tool> {
    tools::ALL.iter().find(|tool| tool.name == name)
}

pub fn add(address: &str, trusted: bool) -> Result<(), String> {
    let store = Store::open()?;
    let state = store.state()?;
    let source = if address == "official" {
        Source::official()
    } else {
        Source::new(address)?
    };
    if state.source(&source.name).is_some() {
        return Err(format!("{} is already added.", source.name));
    }
    let modules = source.read(&fetch::text(&source.url)?)?;
    if !is_official(&source.name) {
        anstream::eprintln!(
            "\x1b[33mModules from {} are not reviewed.\nThey can do anything you can on this computer.\x1b[0m",
            source.name
        );
        if !trusted && !ask::yes("Do you trust this source?")? {
            return Err("Nothing was added.".into());
        }
    }
    println!("Added {}", source.name);
    show(&modules, &state, &source.name);
    store.change(STATE, |state: &mut State| {
        if state.source(&source.name).is_none() {
            state.sources.push(source);
        }
        Ok(())
    })
}

fn list() -> Result<(), String> {
    let store = Store::open()?;
    let state = store.state()?;
    if state.sources.is_empty() {
        println!("{NO_SOURCES}");
    }
    for (i, source) in state.sources.iter().enumerate() {
        if i > 0 {
            println!();
        }
        println!("{}", source.name);
        match fetch::text(&source.url).and_then(|text| source.read(&text)) {
            Ok(modules) => show(&modules, &state, &source.name),
            Err(problem) => {
                println!("  {problem}");
                let installed = state.installed.iter().filter(|m| m.source == source.name);
                let modules: Vec<_> = installed.map(|m| m.module.clone()).collect();
                show(&modules, &state, &source.name);
            }
        }
    }
    Ok(())
}

fn show(modules: &[Module], state: &State, source: &str) {
    for module in modules {
        println!("{}", row(module, state, source));
    }
}

fn row(module: &Module, state: &State, source: &str) -> String {
    let installed = state
        .installed(&module.name)
        .filter(|installed| installed.source == source);
    let status = match installed {
        Some(installed) if module.version > installed.module.version => {
            let pinned = if installed.pinned {
                "pinned"
            } else {
                "installed"
            };
            format!("{} {pinned}", installed.module.version)
        }
        Some(installed) if installed.pinned => "pinned".into(),
        Some(_) => "installed".into(),
        None if is_official(source) && is_taken(source, module) => "built in".into(),
        None if module.binary().is_none() => format!("not for {}", this_system()),
        None => String::new(),
    };
    let Module {
        name,
        version,
        about,
        ..
    } = module;
    format!(
        "  {name:<10} {:<7} {status:<10} {about}",
        version.to_string()
    )
}

pub fn install(name: &str, from: Option<&str>) -> Result<(), String> {
    let store = Store::open()?;
    let state = store.state()?;
    if state.sources.is_empty() {
        return Err(NO_SOURCES.into());
    }
    if let Some(from) = from
        && state.source(from).is_none()
    {
        return Err(format!("There is no source called {from}."));
    }
    let (mut found, problems) = search(&state, from);
    found.retain(|(_, module)| module.name == name);
    for problem in &problems {
        eprintln!("{problem}");
    }
    if found.len() > 1 {
        let sources: Vec<_> = found.iter().map(|(source, _)| source.as_str()).collect();
        return Err(format!(
            "{name} is in more than one source. Choose one with --from: {}",
            sources.join(", ")
        ));
    }
    let Some((source, module)) = found.pop() else {
        return Err(format!("There is no module called {name}."));
    };

    if is_taken(&source, &module) {
        return Err(match built_in(name) {
            Some(tool) if is_official(&source) => {
                format!("krampus already has {name} {} built in.", tool.version)
            }
            _ => format!("krampus already has its own {name}."),
        });
    }
    if let Some(old) = state.installed(name) {
        if old.source != source {
            return Err(format!(
                "{name} is already installed from {}. Remove it first.",
                old.source
            ));
        }
        if old.pinned && old.module.version != module.version {
            return Err(is_pinned(name, old));
        }
        if old.module.version >= module.version && store.is_intact(old) {
            println!("{name} {} is already installed.", old.module.version);
            return Ok(());
        }
    }
    println!("Downloading {name} {} from {source}", module.version);
    put(&store, &source, &module, false)?;
    println!("Installed {name}. Its checksum matches.");
    Ok(())
}

/// Downloads a module and puts it in place. An update only replaces what is still wanted.
fn put(store: &Store, source: &str, module: &Module, is_update: bool) -> Result<(), String> {
    let name = &module.name;
    let Some(binary) = module.binary() else {
        return Err(format!("{name} has no program for {}.", this_system()));
    };
    let program = fetch::checked(&binary.url, &binary.sha256)?;
    store.change(STATE, |state: &mut State| {
        let old = state.installed(name);
        // It may have been removed, pinned or replaced during the download.
        let wanted = match old {
            Some(old) => old.source == source && (!is_update || !old.pinned),
            None => !is_update,
        };
        if !wanted {
            return Err(format!("{name} was changed in the meantime. Try again."));
        }
        let pinned = old.is_some_and(|old| old.pinned);
        fs::create_dir_all(store.programs()).map_err(|error| store.cannot_write(error))?;
        fetch::put_program(&store.program(name), &program, |_| Ok(()))?;
        let new = Installed {
            source: source.to_string(),
            module: module.clone(),
            pinned,
        };
        match state.installed.iter_mut().find(|m| m.module.name == *name) {
            Some(old) => *old = new,
            None => state.installed.push(new),
        }
        Ok(())
    })
}

/// The lists that were read already, so a source is asked once for all of its modules.
#[derive(Default)]
pub struct Lists(HashMap<String, Result<Vec<Module>, String>>);

/// A newer version of an installed module.
pub struct Newer {
    pub module: Module,
    source: String,
    /// The user wants modules of this source to be updated without asking.
    pub auto_update: bool,
}

impl Newer {
    pub fn install(&self, store: &Store) -> Result<(), String> {
        put(store, &self.source, &self.module, true)
    }
}

/// Asks the source of a module for a newer version. A pinned module has none.
pub fn newer(
    store: &Store,
    installed: &Installed,
    lists: &mut Lists,
) -> Result<Option<Newer>, String> {
    if installed.pinned {
        return Ok(None);
    }
    let name = &installed.module.name;
    let state = store.state()?;
    let source = state
        .source(&installed.source)
        .ok_or_else(|| format!("{name} has no source any more."))?;
    let list = lists
        .0
        .entry(source.name.clone())
        .or_insert_with(|| fetch::text(&source.url).and_then(|text| source.read(&text)));
    let modules = list.as_ref().map_err(String::clone)?;
    let newer = modules.iter().find(|module| {
        module.name == *name
            && module.version > installed.module.version
            && module.binary().is_some()
    });
    Ok(newer.map(|module| Newer {
        module: module.clone(),
        source: source.name.clone(),
        auto_update: source.auto_update,
    }))
}

/// Updates one module, or all of them. One that fails does not stop the others.
pub fn update(name: Option<&str>) -> Result<(), String> {
    let store = Store::open()?;
    let state = store.state()?;
    if let Some(name) = name {
        match state.installed(name) {
            None => return Err(format!("{name} is not installed.")),
            Some(module) if module.pinned => return Err(is_pinned(name, module)),
            Some(_) => {}
        }
    }
    let mut lists = Lists::default();
    let mut problems = Vec::new();
    let mut updated = 0;
    for old in &state.installed {
        let this = &old.module.name;
        if name.is_some_and(|name| name != this) {
            continue;
        }
        let result = newer(&store, old, &mut lists).and_then(|newer| {
            let Some(newer) = newer else { return Ok(()) };
            println!("Downloading {this} {}", newer.module.version);
            newer.install(&store)?;
            println!(
                "Updated {this} {} to {}",
                old.module.version, newer.module.version
            );
            updated += 1;
            Ok(())
        });
        if let Err(problem) = result {
            problems.push(format!("{this} was not updated. {problem}"));
        }
    }
    if !problems.is_empty() {
        return Err(problems.join("\n"));
    }
    if updated == 0 {
        println!("There is nothing to update.");
    }
    Ok(())
}

pub fn pin(name: &str, pinned: bool) -> Result<(), String> {
    let store = Store::open()?;
    let not_installed = || format!("{name} is not installed.");
    store.state()?.installed(name).ok_or_else(not_installed)?;
    let version = store.change(STATE, |state: &mut State| {
        let mut installed = state.installed.iter_mut();
        let module = installed
            .find(|m| m.module.name == name)
            .ok_or_else(not_installed)?;
        module.pinned = pinned;
        Ok(module.module.version.clone())
    })?;
    if pinned {
        println!("{name} stays at {version}");
    } else {
        println!("{name} can be updated again");
        updates::check_again(&store)?;
    }
    Ok(())
}

fn is_pinned(name: &str, module: &Installed) -> String {
    format!(
        "{name} is pinned at {}. Let it go with: krampus modules unpin {name}",
        module.module.version
    )
}

/// Turns updating without asking on or off for the modules of one source.
pub fn auto_update(store: &Store, source: &str, on: bool) -> Result<(), String> {
    store.change(STATE, |state: &mut State| {
        for other in &mut state.sources {
            if other.name == source {
                other.auto_update = on;
            }
        }
        Ok(())
    })?;
    updates::check_again(store)
}

pub fn remove(name: &str) -> Result<(), String> {
    let store = Store::open()?;
    let state = store.state()?;
    if state.installed(name).is_none() && state.source(name).is_none() {
        return Err(format!("There is no module or source called {name}."));
    }
    store.change(STATE, |state: &mut State| {
        if state.installed(name).is_some() {
            match fs::remove_file(store.program(name)) {
                Err(error) if error.kind() != ErrorKind::NotFound => {
                    return Err(format!("Cannot remove {name}: {error}"));
                }
                _ => state.installed.retain(|other| other.module.name != name),
            }
        } else if let Some(source) = state.source(name).map(|source| source.name.clone()) {
            let used = state.installed.iter().filter(|m| m.source == source);
            let used: Vec<_> = used.map(|m| m.module.name.as_str()).collect();
            if !used.is_empty() {
                return Err(format!(
                    "Remove the modules from {source} first: {}",
                    used.join(", ")
                ));
            }
            state.sources.retain(|other| other.name != source);
        }
        Ok(())
    })?;
    println!("Removed {name}");
    Ok(())
}

impl State {
    fn installed(&self, name: &str) -> Option<&Installed> {
        self.installed.iter().find(|m| m.module.name == name)
    }

    /// Repo names are the same in small and capital letters.
    fn source(&self, name: &str) -> Option<&Source> {
        self.sources
            .iter()
            .find(|source| source.name.eq_ignore_ascii_case(name))
    }
}

impl Store {
    fn state(&self) -> Result<State, String> {
        self.load(STATE)
    }

    fn programs(&self) -> PathBuf {
        self.0.join("modules")
    }

    fn program(&self, name: &str) -> PathBuf {
        let file = format!("krampus-{name}{}", std::env::consts::EXE_SUFFIX);
        self.programs().join(file)
    }

    /// Whether the program is still the one that was installed.
    pub fn is_intact(&self, installed: &Installed) -> bool {
        let program = self.program(&installed.module.name);
        let binary = installed.module.binary();
        binary.is_some_and(|binary| fetch::is_intact(&program, &binary.sha256))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_offer_says_only_what_helps_to_choose() {
        let module = serde_json::json!({
            "name": "scan", "category": "wifi", "about": "List networks", "version": "0.2.0",
            "binaries": {}
        });
        let mut offer = Offer {
            name: "scan".into(),
            source: "goat/tools".into(),
            module: serde_json::from_value(module).unwrap(),
            old: None,
            show_source: false,
        };
        assert_eq!(offer.to_string(), "scan         0.2.0    List networks");
        offer.old = Some(Version::new(0, 1, 0));
        offer.show_source = true;
        assert_eq!(
            offer.to_string(),
            "scan         0.2.0    List networks, you have 0.1.0 (goat/tools)"
        );
    }
}
