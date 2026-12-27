//! Extra tools that are separate programs, added from a repo.
//!
//! A source is a list of modules somewhere on the internet. Installing a module downloads its
//! program and checks it. Adding, listing and installing never run it.

mod fetch;
mod manifest;

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use clap::{Arg, ArgAction, ArgMatches, Command};
use serde::{Deserialize, Serialize};

use crate::{ask, goat, tools};
use manifest::{Module, Source, this_system};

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
struct Installed {
    /// The name of the source it came from.
    source: String,
    module: Module,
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
    let store = Store::open()?;
    let (command, given) = given.subcommand().expect("clap requires a command");
    let text = |name| given.get_one::<String>(name).map(String::as_str);
    match command {
        "add" => add(&store, text("address").unwrap(), given.get_flag("yes")),
        "list" => list(&store),
        "install" => install(&store, text("name").unwrap(), text("from")),
        "remove" => remove(&store, text("name").unwrap()),
        _ => unreachable!("clap only accepts known commands"),
    }
}

fn add(store: &Store, address: &str, trusted: bool) -> Result<(), String> {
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
    println!("\nInstall one with: krampus modules install <name>");
    state.sources.push(source);
    store.save(&state)
}

fn list(store: &Store) -> Result<(), String> {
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

fn install(store: &Store, name: &str, from: Option<&str>) -> Result<(), String> {
    let mut state = store.load()?;
    if state.sources.is_empty() {
        return Err(NO_SOURCES.into());
    }
    if let Some(from) = from
        && state.source(from).is_none()
    {
        return Err(format!("There is no source called {from}."));
    }
    let mut found = Vec::new();
    let mut problems = Vec::new();
    for source in &state.sources {
        if from.is_some_and(|from| !source.name.eq_ignore_ascii_case(from)) {
            continue;
        }
        match fetch::list(&source.url).and_then(|text| source.read(&text)) {
            Ok(modules) => {
                let module = modules.into_iter().find(|module| module.name == name);
                found.extend(module.map(|module| (source.name.clone(), module)));
            }
            Err(problem) => problems.push(problem),
        }
    }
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

    if RESERVED.contains(&name) || tools::ALL.iter().any(|tool| tool.name == name) {
        return Err(format!("krampus already has its own {name}."));
    }
    if let Some(old) = state.installed(name) {
        if old.source != source {
            return Err(format!(
                "{name} is already installed from {}. Remove it first.",
                old.source
            ));
        }
        if old.module.version >= module.version && store.program(name).exists() {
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

fn remove(store: &Store, name: &str) -> Result<(), String> {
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
