//! Extra tools that are separate programs, added from a repo.
//!
//! A source is a list of modules somewhere on the internet. Installing a module downloads its
//! program and checks it. Adding, listing and installing never run it.

mod fetch;
mod manifest;
mod start;

use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use clap::{Arg, ArgAction, ArgMatches, Command};
use semver::Version;
use serde::{Deserialize, Serialize};

use crate::{ask, goat, tools};
pub use manifest::Question;
use manifest::{Module, Source, this_system};
pub use start::start;

/// The command that manages modules, so no module can have this name.
pub const COMMAND: &str = "modules";
const RESERVED: [&str; 3] = [COMMAND, "update", "help"];

const NO_SOURCES: &str = "No sources yet. Add one with: krampus modules add <address>";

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
                        .help("A GitHub or GitLab repo, or the address of a krampus.json file")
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
        "remove" => remove(text("name").unwrap()),
        _ => unreachable!("clap only accepts known commands"),
    }
}

/// The installed modules, without asking any source.
pub fn installed() -> Result<Vec<Installed>, String> {
    Ok(Store::open()?.load()?.installed)
}

/// The names of the sources and of the installed modules.
pub fn names() -> Result<(Vec<String>, Vec<String>), String> {
    let state = Store::open()?.load()?;
    let sources = state.sources.into_iter().map(|source| source.name);
    let installed = state.installed.into_iter().map(|m| m.module.name);
    Ok((sources.collect(), installed.collect()))
}

/// What can be installed or updated here, and the sources that could not be read.
pub fn offers() -> Result<(Vec<Offer>, Vec<String>), String> {
    let state = Store::open()?.load()?;
    let (found, problems) = search(&state, None);
    let new = found.into_iter().filter(|(source, module)| {
        let installed = state.installed(&module.name);
        module.binary().is_some()
            && !is_reserved(&module.name)
            && installed.is_none_or(|installed| {
                installed.source == *source && installed.module.version < module.version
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
        match fetch::list(&source.url).and_then(|text| source.read(&text)) {
            Ok(modules) => {
                found.extend(modules.into_iter().map(|m| (source.name.clone(), m)));
            }
            Err(problem) => problems.push(problem),
        }
    }
    (found, problems)
}

fn is_reserved(name: &str) -> bool {
    RESERVED.contains(&name) || tools::ALL.iter().any(|tool| tool.name == name)
}

pub fn add(address: &str, trusted: bool) -> Result<(), String> {
    let store = Store::open()?;
    let mut state = store.load()?;
    let source = Source::new(address)?;
    if state.source(&source.name).is_some() {
        return Err(format!("{} is already added.", source.name));
    }
    let modules = source.read(&fetch::list(&source.url)?)?;
    anstream::eprintln!(
        "\x1b[33mModules from {} are not reviewed, and can do anything you can on this computer.\x1b[0m",
        source.name
    );
    if !trusted && !ask::yes("Do you trust this source?")? {
        return Err("Nothing was added.".into());
    }
    println!("Added {}", source.name);
    show(&modules, &state, &source.name);
    state.sources.push(source);
    store.save(&state)
}

fn list() -> Result<(), String> {
    let store = Store::open()?;
    let state = store.load()?;
    if state.sources.is_empty() {
        println!("{NO_SOURCES}");
    }
    for (i, source) in state.sources.iter().enumerate() {
        if i > 0 {
            println!();
        }
        println!("{}", source.name);
        match fetch::list(&source.url).and_then(|text| source.read(&text)) {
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
            format!("{} installed", installed.module.version)
        }
        Some(_) => "installed".into(),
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
        "  {name:<12} {:<8} {status:<20} {about}",
        version.to_string()
    )
}

pub fn install(name: &str, from: Option<&str>) -> Result<(), String> {
    let store = Store::open()?;
    let mut state = store.load()?;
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

    if is_reserved(name) {
        return Err(format!("krampus already has its own {name}."));
    }
    if let Some(old) = state.installed(name) {
        if old.source != source {
            return Err(format!(
                "{name} is already installed from {}. Remove it first.",
                old.source
            ));
        }
        if old.module.version >= module.version && store.is_intact(old) {
            println!("{name} {} is already installed.", old.module.version);
            return Ok(());
        }
    }
    let Some(binary) = module.binary() else {
        return Err(format!("{name} has no program for {}.", this_system()));
    };
    fs::create_dir_all(store.programs()).map_err(|error| store.cannot_write(error))?;
    println!("Downloading {name} {} from {source}", module.version);
    fetch::program(binary, &store.program(name))?;
    println!("Installed {name}. Its checksum matches.");
    state.installed.retain(|other| other.module.name != name);
    state.installed.push(Installed { source, module });
    store.save(&state)
}

pub fn remove(name: &str) -> Result<(), String> {
    let store = Store::open()?;
    let mut state = store.load()?;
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
    } else {
        return Err(format!("There is no module or source called {name}."));
    }
    store.save(&state)?;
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

/// The folder where krampus keeps modules. It is made when something is first saved.
struct Store(PathBuf);

impl Store {
    fn open() -> Result<Self, String> {
        std::env::var_os("KRAMPUS_HOME")
            .filter(|folder| !folder.is_empty())
            .map(PathBuf::from)
            .or_else(|| dirs::data_local_dir().map(|folder| folder.join("krampus")))
            .map(Self)
            .ok_or_else(|| "Cannot find your home folder. Set KRAMPUS_HOME to a folder.".into())
    }

    fn file(&self) -> PathBuf {
        self.0.join("modules.json")
    }

    fn programs(&self) -> PathBuf {
        self.0.join("modules")
    }

    fn program(&self, name: &str) -> PathBuf {
        let file = format!("krampus-{name}{}", std::env::consts::EXE_SUFFIX);
        self.programs().join(file)
    }

    /// Whether the program is still the one that was installed.
    fn is_intact(&self, installed: &Installed) -> bool {
        let program = self.program(&installed.module.name);
        let binary = installed.module.binary();
        binary.is_some_and(|binary| fetch::is_intact(binary, &program))
    }

    fn load(&self) -> Result<State, String> {
        let file = self.file();
        let text = match fs::read_to_string(&file) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(State::default()),
            result => result.map_err(|error| format!("Cannot read {}: {error}", file.display()))?,
        };
        serde_json::from_str(&text).map_err(|error| {
            format!(
                "{} is damaged ({error}). Fix it, or delete it to start over.",
                file.display()
            )
        })
    }

    /// Writes a new file and swaps it in, so a crash cannot leave half of one.
    fn save(&self, state: &State) -> Result<(), String> {
        let text = serde_json::to_string_pretty(state).map_err(|error| error.to_string())?;
        let new = self.file().with_extension("new");
        fs::create_dir_all(&self.0)
            .and_then(|()| fs::write(&new, text))
            .and_then(|()| fs::rename(&new, self.file()))
            .map_err(|error| self.cannot_write(error))
    }

    fn cannot_write(&self, error: std::io::Error) -> String {
        format!("Cannot write to {}: {error}", self.0.display())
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
