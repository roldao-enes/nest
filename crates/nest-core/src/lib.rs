// SPDX-License-Identifier: GPL-3.0-or-later
//! Application logic with no UI and no platform code, so it is trivially testable and shared by
//! the desktop, Android, iOS and web builds. Put your domain here; keep Slint out of this crate.

pub mod clock;
pub mod field;
pub mod model;
pub mod recurrence;
pub mod settings;

pub use model::Household;
pub use settings::{ReminderOffset, Settings};

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("cannot access {path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("{path} is not valid app data: {source}")]
    Corrupt {
        path: PathBuf,
        source: serde_json::Error,
    },
}

/// Where the bytes of the saved state live. The app ships a file backend (desktop, Android, iOS)
/// and the web build supplies one on the browser's `localStorage`; implement it for anything else
/// (a database, a cloud API).
pub trait Persist {
    /// The stored bytes, or `None` when nothing has been saved yet.
    fn read(&self) -> io::Result<Option<Vec<u8>>>;
    /// Replaces the stored bytes. Must be all-or-nothing: a crash never leaves half a state.
    fn write(&self, bytes: &[u8]) -> io::Result<()>;
}

/// One JSON file, written atomically.
#[derive(Debug, Clone)]
pub struct FileBackend {
    path: PathBuf,
}

impl Persist for FileBackend {
    fn read(&self) -> io::Result<Option<Vec<u8>>> {
        match fs::read(&self.path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn write(&self, bytes: &[u8]) -> io::Result<()> {
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, &self.path)
    }
}

/// Keeps the state in memory only: for tests and for platforms with nothing to persist to.
#[derive(Debug, Default)]
pub struct MemoryBackend(std::cell::RefCell<Option<Vec<u8>>>);

impl Persist for MemoryBackend {
    fn read(&self) -> io::Result<Option<Vec<u8>>> {
        Ok(self.0.borrow().clone())
    }

    fn write(&self, bytes: &[u8]) -> io::Result<()> {
        *self.0.borrow_mut() = Some(bytes.to_vec());
        Ok(())
    }
}

/// One persisted document: a backend plus the name used in error messages.
#[derive(Clone)]
struct Slot {
    backend: Rc<dyn Persist>,
    label: PathBuf,
}

impl Slot {
    fn new(backend: impl Persist + 'static, label: impl Into<PathBuf>) -> Self {
        Self {
            backend: Rc::new(backend),
            label: label.into(),
        }
    }

    /// The stored document, or `None` when nothing has been saved. A corrupt file is an error
    /// and is never replaced.
    fn load<T: serde::de::DeserializeOwned>(&self) -> Result<Option<T>, StoreError> {
        let bytes = self.backend.read().map_err(|source| StoreError::Io {
            path: self.label.clone(),
            source,
        })?;
        bytes
            .map(|bytes| {
                serde_json::from_slice(&bytes).map_err(|source| StoreError::Corrupt {
                    path: self.label.clone(),
                    source,
                })
            })
            .transpose()
    }

    fn save<T: serde::Serialize>(&self, value: &T) -> Result<(), StoreError> {
        let json = serde_json::to_vec_pretty(value).expect("documents always serialize");
        self.backend.write(&json).map_err(|source| StoreError::Io {
            path: self.label.clone(),
            source,
        })
    }
}

/// The app's saved state (the household and this device's settings), each on its own
/// [`Persist`] backend.
#[derive(Clone)]
pub struct Store {
    household: Slot,
    settings: Slot,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store")
            .field("household", &self.household.label)
            .field("settings", &self.settings.label)
            .finish()
    }
}

impl Store {
    const HOUSEHOLD_FILE: &'static str = "household.json";
    const SETTINGS_FILE: &'static str = "settings.json";

    /// Two JSON files in `dir`, creating the directory when missing.
    pub fn open(dir: impl AsRef<Path>) -> Result<Self, StoreError> {
        let dir = dir.as_ref();
        fs::create_dir_all(dir).map_err(|source| StoreError::Io {
            path: dir.into(),
            source,
        })?;
        let household = dir.join(Self::HOUSEHOLD_FILE);
        let settings = dir.join(Self::SETTINGS_FILE);
        Ok(Self::with_backend(
            FileBackend {
                path: household.clone(),
            },
            household,
            FileBackend {
                path: settings.clone(),
            },
            settings,
        ))
    }

    /// Any storage. The labels only name each backend in error messages.
    pub fn with_backend(
        household: impl Persist + 'static,
        household_label: impl Into<PathBuf>,
        settings: impl Persist + 'static,
        settings_label: impl Into<PathBuf>,
    ) -> Self {
        Self {
            household: Slot::new(household, household_label),
            settings: Slot::new(settings, settings_label),
        }
    }

    /// Where the household lives (a file path for the file backend).
    pub fn path(&self) -> &Path {
        &self.household.label
    }

    /// Where the settings live (a file path for the file backend).
    pub fn settings_path(&self) -> &Path {
        &self.settings.label
    }

    /// The saved household, or an empty one on first run.
    pub fn load_household(&self) -> Result<Household, StoreError> {
        Ok(self.household.load()?.unwrap_or_default())
    }

    pub fn save_household(&self, household: &Household) -> Result<(), StoreError> {
        self.household.save(household)
    }

    /// The saved settings. On first run: a fresh random device id, saved straight away so it
    /// stays stable.
    pub fn load_settings(&self) -> Result<Settings, StoreError> {
        if let Some(settings) = self.settings.load()? {
            return Ok(settings);
        }
        let settings = Settings::first_run();
        self.save_settings(&settings)?;
        Ok(settings)
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<(), StoreError> {
        self.settings.save(settings)
    }
}

/// Proves the build works end to end without opening a window: opens the store, writes, reads back.
/// Release scripts run this on the packaged executable (`<bin> --self-check <dir>`).
pub fn self_check(dir: impl AsRef<Path>) -> Result<(Household, Settings), StoreError> {
    let store = Store::open(dir)?;
    let household = store.load_household()?;
    store.save_household(&household)?;
    assert_eq!(
        store.load_household()?,
        household,
        "household did not round-trip"
    );
    let settings = store.load_settings()?;
    store.save_settings(&settings)?;
    assert_eq!(
        store.load_settings()?,
        settings,
        "settings did not round-trip"
    );
    Ok((household, settings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::{Clock, DeviceId};
    use crate::model::Person;
    use crate::model::{EventDraft, RecordId};

    fn mem() -> Store {
        Store::with_backend(
            MemoryBackend::default(),
            "household",
            MemoryBackend::default(),
            "settings",
        )
    }

    #[test]
    fn first_run_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            Store::open(dir.path()).unwrap().load_household().unwrap(),
            Household::default()
        );
    }

    #[test]
    fn household_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let mut clock = Clock::new(DeviceId(1), None);
        let mut h = Household::default();
        h.upsert_event(
            &mut clock,
            10,
            RecordId(1),
            EventDraft {
                title: "olá".into(),
                start_ms: 0,
                end_ms: 1,
                all_day: false,
                zone: "UTC".into(),
                notes: String::new(),
                location: String::new(),
                recurrence: None,
            },
        )
        .unwrap();
        store.save_household(&h).unwrap();
        assert_eq!(store.load_household().unwrap(), h);
        assert_eq!(store.load_household().unwrap().live_events().len(), 1);
    }

    #[test]
    fn corrupt_file_is_reported_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        fs::write(store.path(), "{nope").unwrap();
        assert!(matches!(
            store.load_household(),
            Err(StoreError::Corrupt { .. })
        ));
        assert_eq!(fs::read(store.path()).unwrap(), b"{nope");
        fs::write(store.settings_path(), "{nope").unwrap();
        assert!(matches!(
            store.load_settings(),
            Err(StoreError::Corrupt { .. })
        ));
        assert_eq!(fs::read(store.settings_path()).unwrap(), b"{nope");
    }

    #[test]
    fn settings_first_run_creates_a_device_id_that_persists() {
        let dir = tempfile::tempdir().unwrap();
        let first = Store::open(dir.path()).unwrap().load_settings().unwrap();
        assert_eq!(first.me, Person::A);
        assert!(first.hub_addr.is_empty() && first.key_hex.is_empty());
        assert_eq!(first.last_sync_ms, None);
        let again = Store::open(dir.path()).unwrap().load_settings().unwrap();
        assert_eq!(again.device, first.device);
        let mut changed = again.clone();
        changed.hub_addr = "hub:1".into();
        let store = Store::open(dir.path()).unwrap();
        store.save_settings(&changed).unwrap();
        assert_eq!(store.load_settings().unwrap(), changed);
    }

    #[test]
    fn memory_backend_round_trips() {
        let store = mem();
        let s = store.load_settings().unwrap();
        store.save_settings(&s).unwrap();
        assert_eq!(store.load_settings().unwrap(), s);
        store.save_household(&Household::default()).unwrap();
        assert_eq!(store.load_household().unwrap(), Household::default());
    }

    #[test]
    fn self_check_passes() {
        let dir = tempfile::tempdir().unwrap();
        self_check(dir.path()).unwrap();
    }

    #[test]
    fn documents_are_send() {
        fn assert_send<T: Send>() {}
        assert_send::<Household>();
        assert_send::<Settings>();
    }
}
