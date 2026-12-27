//! Looks for a newer krampus and newer modules while the menu is open.
//!
//! The menu never waits for this. It runs once a day at most, first for krampus and then for
//! one module after another, and what it finds is saved for the next start.

mod krampus;
pub mod status;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use semver::Version;
use serde::{Deserialize, Serialize};

use crate::modules::{self, Lists};
use crate::store::Store;
use krampus::{Releases, current};

const SETTINGS: &str = "settings.json";
const FOUND: &str = "updates.json";
const DAY: u64 = 24 * 60 * 60;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Look for updates at all.
    pub check: bool,
    /// Update krampus without asking.
    pub auto_update: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            check: true,
            auto_update: false,
        }
    }
}

/// What the last check found.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Found {
    /// In seconds since 1970.
    at: u64,
    krampus: Option<Version>,
    /// The newest version of every module that is behind.
    modules: BTreeMap<String, Version>,
    /// Modules whose program is gone or was changed.
    changed: BTreeSet<String>,
    /// Why the last check could not ask everyone.
    #[serde(default)]
    problem: Option<String>,
}

/// The version that was put in place while this krampus was running.
static READY: OnceLock<Version> = OnceLock::new();
static CHECKING: AtomicBool = AtomicBool::new(false);

/// Starts the check in the background, when it is time for one.
pub fn start() {
    let Ok(store) = Store::open() else { return };
    let turned_off = std::env::var_os("KRAMPUS_NO_CHECK").is_some_and(|value| !value.is_empty());
    let found: Found = store.load(FOUND).unwrap_or_default();
    let wanted = settings(&store).is_ok_and(|settings| settings.check);
    if turned_off || !wanted || !is_due(found.at, now()) {
        return;
    }
    CHECKING.store(true, Ordering::SeqCst);
    thread::spawn(move || {
        // The menu stays quiet about problems. Manage modules shows them.
        let _ = check(&store, &Releases::default(), &current(), status::set);
        CHECKING.store(false, Ordering::SeqCst);
        refresh();
    });
}

/// Writes what is known now to the line above the menu, unless a check is doing that.
pub fn refresh() {
    if !CHECKING.load(Ordering::SeqCst) {
        let text = Store::open().and_then(|store| known(&store, &current()));
        status::set(text.map_or(String::new(), |found| summary(&found, READY.get())));
    }
}

/// The newer krampus that can be installed, if the last check found one.
pub fn newer_krampus() -> Option<Version> {
    if READY.get().is_some() {
        return None;
    }
    known(&Store::open().ok()?, &current()).ok()?.krampus
}

/// How many modules are behind, as far as the last check knows.
pub fn modules_behind() -> usize {
    let found = Store::open().and_then(|store| known(&store, &current()));
    found.map_or(0, |found| found.modules.len())
}

/// Why the last check did not work.
pub fn problem() -> Option<String> {
    let found: Found = Store::open().ok()?.load(FOUND).ok()?;
    found.problem
}

/// `krampus update`: looks for a newer krampus now, and installs it.
pub fn update_krampus() -> Result<(), String> {
    let releases = Releases::default();
    let old = READY.get().cloned().unwrap_or_else(current);
    let newest = releases.newest()?;
    if newest <= old {
        println!("krampus {old} is the newest version.");
        return Ok(());
    }
    println!("Downloading krampus {newest}");
    replace(&releases, &newest)?;
    println!("Updated krampus {old} to {newest}. You get it the next time you start krampus.");
    Ok(())
}

fn replace(releases: &Releases, version: &Version) -> Result<(), String> {
    let path = std::env::current_exe()
        // The program itself, when it is started through a link.
        .and_then(|path| path.canonicalize())
        .map_err(|error| format!("Cannot find where krampus is: {error}"))?;
    releases.install(version, &path)?;
    let _ = READY.set(version.clone());
    Ok(())
}

pub fn settings(store: &Store) -> Result<Settings, String> {
    store.load(SETTINGS)
}

/// Saves a setting. The next start checks again, so that it does something right away.
pub fn change_settings(store: &Store, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
    store.change(SETTINGS, |settings| {
        change(settings);
        Ok(())
    })?;
    check_again(store)
}

pub fn check_again(store: &Store) -> Result<(), String> {
    store.change(FOUND, |found: &mut Found| {
        found.at = 0;
        Ok(())
    })
}

fn check(
    store: &Store,
    releases: &Releases,
    current: &Version,
    mut say: impl FnMut(String),
) -> Result<(), String> {
    let settings = settings(store)?;
    let installed = modules::installed_in(store)?;
    let mut found: Found = store.load(FOUND).unwrap_or_default();
    let mut reached = false;
    found.problem = None;

    say("Checking for a newer krampus...".into());
    match releases.newest() {
        Err(problem) => found.problem = Some(problem),
        Ok(newest) => {
            reached = true;
            found.krampus = (newest > *current).then_some(newest);
            if settings.auto_update
                && let Some(newest) = &found.krampus
                && let Err(problem) = replace(releases, newest)
            {
                // The menu still says that there is one.
                found.problem = Some(problem);
            }
        }
    }

    let mut lists = Lists::default();
    for (i, module) in installed.iter().enumerate() {
        let name = &module.module.name;
        let mut text = format!("Checking modules, {} of {}", i + 1, installed.len());
        if !found.modules.is_empty() {
            text += &format!(", {} behind", found.modules.len());
        }
        say(text);
        if store.is_intact(module) {
            found.changed.remove(name);
        } else {
            found.changed.insert(name.clone());
        }
        let newer = match modules::newer(store, module, &mut lists) {
            Ok(newer) => newer,
            Err(problem) => {
                found.problem = Some(problem);
                continue;
            }
        };
        reached = true;
        match newer {
            Some(newer) if newer.auto_update && newer.install(store).is_ok() => {
                found.modules.remove(name);
                found.changed.remove(name);
            }
            Some(newer) => {
                found.modules.insert(name.clone(), newer.module.version);
            }
            None => {
                found.modules.remove(name);
            }
        }
    }
    if reached {
        found.at = now();
    }
    store.change(FOUND, |saved| {
        *saved = found;
        Ok(())
    })
}

/// What the last check found, without what was updated, pinned or removed since.
fn known(store: &Store, current: &Version) -> Result<Found, String> {
    let mut found: Found = store.load(FOUND)?;
    found.krampus = found.krampus.filter(|newest| newest > current);
    if found.modules.is_empty() && found.changed.is_empty() {
        return Ok(found);
    }
    let installed = modules::installed_in(store)?;
    let by_name: BTreeMap<_, _> = installed
        .iter()
        .map(|module| (module.module.name.as_str(), module))
        .collect();
    found.modules.retain(|name, newest| {
        let module = by_name.get(name.as_str());
        module.is_some_and(|module| !module.pinned && module.module.version < *newest)
    });
    found.changed.retain(|name| {
        let module = by_name.get(name.as_str());
        module.is_some_and(|module| !store.is_intact(module))
    });
    Ok(found)
}

fn summary(found: &Found, ready: Option<&Version>) -> String {
    let mut parts = Vec::new();
    if let Some(ready) = ready {
        parts.push(format!("krampus {ready} is ready for the next start."));
    } else if let Some(newest) = &found.krampus {
        parts.push(format!("krampus {newest} is available."));
    }
    match found.modules.len() {
        0 => {}
        1 => parts.push("1 module is behind.".into()),
        count => parts.push(format!("{count} modules are behind.")),
    }
    match found.changed.len() {
        0 => {}
        1 => parts.push("1 module has to be installed again.".into()),
        count => parts.push(format!("{count} modules have to be installed again.")),
    }
    parts.join(" ")
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

/// Also when the last check seems to be in the future, because the clock was wrong.
fn is_due(last: u64, now: u64) -> bool {
    now < last || now - last >= DAY
}

#[cfg(test)]
#[path = "../../tests/server/mod.rs"]
mod server;

#[cfg(test)]
mod tests {
    use super::server::Server;
    use super::*;
    use serde_json::json;
    use sha2::{Digest, Sha256};

    struct Test {
        store: Store,
        server: Server,
    }

    impl Test {
        /// Modules `a` and `b` of one source, installed at 1.0.0.
        fn new(name: &str) -> Self {
            let test = Self {
                store: Store::for_test(name),
                server: Server::new(),
            };
            test.server.serve("/program", "new");
            test.publish("9.9.9", "1.0.0");
            let source = format!("{}/krampus.json", test.server.address);
            let installed =
                |name| json!({ "source": "test", "module": test.module(name, "1.0.0", "old") });
            let state = json!({
                "sources": [{ "name": "test", "url": source }],
                "installed": [installed("a"), installed("b")]
            });
            std::fs::create_dir_all(test.store.0.join("modules")).unwrap();
            std::fs::write(test.store.0.join("modules.json"), state.to_string()).unwrap();
            for name in ["a", "b"] {
                std::fs::write(test.program(name), "old").unwrap();
            }
            test
        }

        fn program(&self, name: &str) -> std::path::PathBuf {
            let file = format!("krampus-{name}{}", std::env::consts::EXE_SUFFIX);
            self.store.0.join("modules").join(file)
        }

        fn module(&self, name: &str, version: &str, program: &str) -> serde_json::Value {
            let system = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
            let sum: String = Sha256::digest(program)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            let url = format!("{}/program", self.server.address);
            json!({
                "name": name, "category": "test", "about": "Test", "version": version,
                "binaries": { system: { "url": url, "sha256": sum } }
            })
        }

        fn publish(&self, krampus: &str, modules: &str) {
            let latest = json!({ "tag_name": format!("v{krampus}") });
            self.server.serve("/latest", latest.to_string());
            let modules = ["a", "b"].map(|name| self.module(name, modules, "new"));
            let list = json!({ "modules": modules });
            self.server.serve("/krampus.json", list.to_string());
        }

        /// Checks as krampus 1.0.0, and gives everything the menu would say.
        fn check(&self) -> Vec<String> {
            let mut said = Vec::new();
            let releases = Releases::at(&self.server.address);
            check(&self.store, &releases, &version("1.0.0"), |text| {
                said.push(text)
            })
            .unwrap();
            said
        }

        fn known(&self) -> String {
            summary(&known(&self.store, &version("1.0.0")).unwrap(), None)
        }
    }

    impl Drop for Test {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.store.0);
        }
    }

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn checks_krampus_first_and_then_one_module_after_another() {
        let test = Test::new("check-order");
        test.publish("1.1.0", "2.0.0");
        assert_eq!(
            test.check(),
            [
                "Checking for a newer krampus...",
                "Checking modules, 1 of 2",
                "Checking modules, 2 of 2, 1 behind",
            ]
        );
        assert_eq!(test.server.asked(), ["/latest", "/krampus.json"]);
        assert_eq!(
            test.known(),
            "krampus 1.1.0 is available. 2 modules are behind."
        );
        assert_eq!(std::fs::read(test.program("a")).unwrap(), b"old");
        let at = test.store.load::<Found>(FOUND).unwrap().at;
        assert!(!is_due(at, now()));
    }

    #[test]
    fn says_nothing_when_everything_is_new() {
        let test = Test::new("check-new");
        test.publish("1.0.0", "1.0.0");
        test.check();
        assert_eq!(test.known(), "");
    }

    #[test]
    fn auto_update_is_off_until_it_is_turned_on() {
        let test = Test::new("check-auto");
        test.publish("1.0.0", "2.0.0");
        modules::auto_update(&test.store, "test", true).unwrap();
        // Pinned modules stay, also with auto-update.
        let state = std::fs::read_to_string(test.store.0.join("modules.json")).unwrap();
        let mut state: serde_json::Value = serde_json::from_str(&state).unwrap();
        state["installed"][1]["pinned"] = json!(true);
        std::fs::write(test.store.0.join("modules.json"), state.to_string()).unwrap();
        test.check();
        assert_eq!(std::fs::read(test.program("a")).unwrap(), b"new");
        assert_eq!(std::fs::read(test.program("b")).unwrap(), b"old");
        assert_eq!(test.known(), "");
    }

    #[test]
    fn an_auto_update_that_fails_is_shown_as_behind() {
        let test = Test::new("check-auto-fails");
        test.publish("1.1.0", "2.0.0");
        test.server.serve("/program", "something else");
        modules::auto_update(&test.store, "test", true).unwrap();
        change_settings(&test.store, |settings| settings.auto_update = true).unwrap();
        test.check();
        assert_eq!(std::fs::read(test.program("a")).unwrap(), b"old");
        assert_eq!(
            test.known(),
            "krampus 1.1.0 is available. 2 modules are behind."
        );
    }

    #[test]
    fn without_a_connection_it_keeps_what_it_knew_and_tries_again() {
        let test = Test::new("check-offline");
        test.publish("1.1.0", "2.0.0");
        test.check();
        check_again(&test.store).unwrap();
        test.server.clear();
        test.check();
        assert_eq!(
            test.known(),
            "krampus 1.1.0 is available. 2 modules are behind."
        );
        let found: Found = test.store.load(FOUND).unwrap();
        assert_eq!(found.at, 0);
        assert!(found.problem.is_some());
    }

    #[test]
    fn notices_a_changed_program() {
        let test = Test::new("check-changed");
        test.publish("1.0.0", "1.0.0");
        std::fs::write(test.program("b"), "changed").unwrap();
        test.check();
        assert_eq!(test.known(), "1 module has to be installed again.");
        std::fs::write(test.program("b"), "old").unwrap();
        assert_eq!(test.known(), "");
    }

    #[test]
    fn is_due_after_a_day_or_a_wrong_clock() {
        assert!(is_due(0, DAY));
        assert!(!is_due(100, 100 + DAY - 1));
        assert!(is_due(100, 100 + DAY));
        assert!(is_due(100, 99));
    }

    #[test]
    fn a_new_krampus_that_is_in_place_is_not_offered_again() {
        let found = Found {
            krampus: Some(version("1.1.0")),
            ..Found::default()
        };
        assert_eq!(summary(&found, None), "krampus 1.1.0 is available.");
        assert_eq!(
            summary(&found, Some(&version("1.1.0"))),
            "krampus 1.1.0 is ready for the next start."
        );
    }

    #[test]
    fn settings_are_safe_by_default() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(settings.check && !settings.auto_update);
    }
}
