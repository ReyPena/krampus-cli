//! The folder where krampus keeps what it has to remember. It is made when something is saved.

use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::PathBuf;

use serde::Serialize;
use serde::de::DeserializeOwned;

#[derive(Clone)]
pub struct Store(pub PathBuf);

impl Store {
    pub fn open() -> Result<Self, String> {
        std::env::var_os("KRAMPUS_HOME")
            .filter(|folder| !folder.is_empty())
            .map(PathBuf::from)
            .or_else(|| dirs::data_local_dir().map(|folder| folder.join("krampus")))
            .map(Self)
            .ok_or_else(|| "Cannot find your home folder. Set KRAMPUS_HOME to a folder.".into())
    }

    /// What was saved, or the default when nothing was.
    pub fn load<T: Default + DeserializeOwned>(&self, name: &str) -> Result<T, String> {
        let file = self.0.join(name);
        let text = match fs::read_to_string(&file) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(T::default()),
            result => result.map_err(|error| format!("Cannot read {}: {error}", file.display()))?,
        };
        serde_json::from_str(&text).map_err(|error| {
            format!(
                "{} is damaged ({error}). Fix it, or delete it to start over.",
                file.display()
            )
        })
    }

    /// Loads, changes and saves. Another krampus, or the update check, waits for its turn, so
    /// no change is lost. Nothing is saved when `change` fails.
    pub fn change<T, R>(
        &self,
        name: &str,
        change: impl FnOnce(&mut T) -> Result<R, String>,
    ) -> Result<R, String>
    where
        T: Default + Serialize + DeserializeOwned,
    {
        fs::create_dir_all(&self.0).map_err(|error| self.cannot_write(error))?;
        let lock = File::create(self.0.join("lock")).map_err(|error| self.cannot_write(error))?;
        lock.lock().map_err(|error| self.cannot_write(error))?;

        let mut value = self.load(name)?;
        let result = change(&mut value)?;
        let text = serde_json::to_string_pretty(&value).map_err(|error| error.to_string())?;
        // A new file is swapped in, so a crash cannot leave half of one.
        let new = self.0.join(format!("{name}.new"));
        fs::write(&new, text)
            .and_then(|()| fs::rename(&new, self.0.join(name)))
            .map_err(|error| self.cannot_write(error))?;
        Ok(result)
    }

    pub fn cannot_write(&self, error: std::io::Error) -> String {
        format!("Cannot write to {}: {error}", self.0.display())
    }
}

#[cfg(test)]
impl Store {
    /// An empty folder for one test.
    pub fn for_test(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("krampus-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        Self(folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_at_the_same_time_are_all_kept() {
        let store = Store::for_test("store-lock");
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..20 {
                        let add = |count: &mut u32| {
                            *count += 1;
                            Ok(())
                        };
                        store.change("count.json", add).unwrap();
                    }
                });
            }
        });
        assert_eq!(store.load::<u32>("count.json"), Ok(160));
        fs::remove_dir_all(&store.0).unwrap();
    }

    #[test]
    fn a_failed_change_saves_nothing() {
        let store = Store::for_test("store-fail");
        store
            .change("n.json", |n: &mut u32| {
                *n = 1;
                Ok(())
            })
            .unwrap();
        let failed: Result<(), _> = store.change("n.json", |n: &mut u32| {
            *n = 2;
            Err("no".into())
        });
        assert!(failed.is_err());
        assert_eq!(store.load::<u32>("n.json"), Ok(1));
        fs::write(store.0.join("n.json"), "{").unwrap();
        assert!(
            store
                .load::<u32>("n.json")
                .unwrap_err()
                .contains("is damaged")
        );
        fs::remove_dir_all(&store.0).unwrap();
    }
}
