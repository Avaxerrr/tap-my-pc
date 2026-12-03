use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tapmypc_core::identity::{Binding, IdentityStore};
use tapmypc_core::pairing::{PairingError, PairingState, PairingStore};

const MARKER: &str = "TapMyPC Rust isolated storage v1\n";
const CANDIDATE_MARKER: &str = "TapMyPC Rust candidate storage v1\n";
const LIMIT: u64 = 131072;
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Document {
    #[serde(default)]
    certificate_thumbprint: Option<String>,
    version: u32,
    identity_key_pin: String,
    pairing: PairingState,
}

/// One atomic snapshot rather than separately publishing authorization/protection.
/// This fixture format does not automatically import or write production files.
pub struct FileStore {
    certificate_thumbprint: Option<String>,
    directory: PathBuf,
    identity: String,
    _lock: File,
}

impl FileStore {
    /// Explicit bound-identity test state; still requires the isolated marker.
    pub fn identity_fixture(
        directory: &Path,
        binding: &Binding,
        initialize: bool,
    ) -> Result<Self, PairingError> {
        validate_binding(binding)?;
        let mut store = if initialize {
            Self::initialize(directory, &binding.key_pin)?
        } else {
            Self::open(directory, &binding.key_pin)?
        };
        store.certificate_thumbprint = Some(binding.certificate_ref.to_uppercase());
        if initialize {
            store.save(&PairingState::default())?;
        }
        store.load()?;
        Ok(store)
    }
    pub fn initialize(directory: &Path, identity: &str) -> Result<Self, PairingError> {
        std::fs::create_dir(directory).map_err(|_| PairingError::Storage)?;
        #[cfg(windows)]
        crate::platform::local_security::restrict_directory(directory)
            .map_err(|_| PairingError::Storage)?;
        let marker = directory.join("isolated-storage.marker");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(marker)
            .map_err(|_| PairingError::Storage)?;
        file.write_all(MARKER.as_bytes())
            .map_err(|_| PairingError::Storage)?;
        file.sync_all().map_err(|_| PairingError::Storage)?;
        let mut store = Self::open(directory, identity)?;
        store.save(&PairingState::default())?;
        Ok(store)
    }
    pub fn open(directory: &Path, identity: &str) -> Result<Self, PairingError> {
        if identity.len() != 64 || !identity.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(PairingError::InvalidState);
        }
        let marker = read_bounded(&directory.join("isolated-storage.marker"), 128)?;
        if marker != MARKER.as_bytes() {
            return Err(PairingError::InvalidState);
        }
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join("state.lock"))
            .map_err(|_| PairingError::Storage)?;
        lock.try_lock().map_err(|_| PairingError::Storage)?;
        Ok(Self {
            certificate_thumbprint: None,
            directory: directory.to_owned(),
            identity: identity.to_uppercase(),
            _lock: lock,
        })
    }
    pub fn initialize_candidate(
        directory: &Path,
        binding: &Binding,
        state: &PairingState,
    ) -> Result<Self, PairingError> {
        validate_binding(binding)?;
        state.validate()?;
        std::fs::create_dir(directory).map_err(|_| PairingError::Storage)?;
        #[cfg(windows)]
        crate::platform::local_security::restrict_directory(directory)
            .map_err(|_| PairingError::Storage)?;
        let mut marker = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(directory.join("candidate-storage.marker"))
            .map_err(|_| PairingError::Storage)?;
        marker
            .write_all(CANDIDATE_MARKER.as_bytes())
            .and_then(|()| marker.sync_all())
            .map_err(|_| PairingError::Storage)?;
        let lock = lock(directory)?;
        let mut store = Self {
            directory: directory.into(),
            identity: binding.key_pin.to_uppercase(),
            certificate_thumbprint: Some(binding.certificate_ref.to_uppercase()),
            _lock: lock,
        };
        store.save(state)?;
        Ok(store)
    }
    pub fn open_candidate(directory: &Path) -> Result<Self, PairingError> {
        if read_bounded(&directory.join("candidate-storage.marker"), 128)?
            != CANDIDATE_MARKER.as_bytes()
        {
            return Err(PairingError::InvalidState);
        }
        let lock = lock(directory)?;
        let doc: Document =
            serde_json::from_slice(&read_bounded(&directory.join("pairing-state.json"), LIMIT)?)
                .map_err(|_| PairingError::InvalidState)?;
        let binding = Binding {
            key_pin: doc.identity_key_pin,
            certificate_ref: doc
                .certificate_thumbprint
                .ok_or(PairingError::InvalidState)?,
        };
        validate_binding(&binding)?;
        if doc.version != 1 {
            return Err(PairingError::InvalidState);
        }
        doc.pairing.validate()?;
        Ok(Self {
            directory: directory.into(),
            identity: binding.key_pin.to_uppercase(),
            certificate_thumbprint: Some(binding.certificate_ref.to_uppercase()),
            _lock: lock,
        })
    }
    fn publish(
        &self,
        identity: &str,
        certificate: Option<String>,
        pairing: &PairingState,
    ) -> Result<(), PairingError> {
        pairing.validate()?;
        let bytes = serde_json::to_vec_pretty(&Document {
            version: 1,
            identity_key_pin: identity.into(),
            certificate_thumbprint: certificate,
            pairing: pairing.clone(),
        })
        .map_err(|_| PairingError::Storage)?;
        if bytes.len() as u64 > LIMIT {
            return Err(PairingError::InvalidState);
        }
        let mut temporary =
            tempfile::NamedTempFile::new_in(&self.directory).map_err(|_| PairingError::Storage)?;
        temporary
            .write_all(&bytes)
            .and_then(|()| temporary.as_file().sync_all())
            .map_err(|_| PairingError::Storage)?;
        temporary
            .persist(self.directory.join("pairing-state.json"))
            .map_err(|_| PairingError::Storage)?;
        Ok(())
    }
}
fn validate_binding(binding: &Binding) -> Result<(), PairingError> {
    if !binding.valid()
        || binding.certificate_ref.len() != 40
        || !binding
            .certificate_ref
            .bytes()
            .all(|b| b.is_ascii_hexdigit())
    {
        return Err(PairingError::InvalidState);
    }
    Ok(())
}
fn lock(directory: &Path) -> Result<File, PairingError> {
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join("state.lock"))
        .map_err(|_| PairingError::Storage)?;
    lock.try_lock().map_err(|_| PairingError::Storage)?;
    Ok(lock)
}
fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>, PairingError> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| PairingError::Storage)?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| PairingError::Storage)?;
    if bytes.len() as u64 > limit {
        return Err(PairingError::InvalidState);
    }
    Ok(bytes)
}
impl PairingStore for FileStore {
    fn load(&self) -> Result<PairingState, PairingError> {
        let bytes = read_bounded(&self.directory.join("pairing-state.json"), LIMIT)?;
        let doc: Document =
            serde_json::from_slice(&bytes).map_err(|_| PairingError::InvalidState)?;
        if doc.version != 1
            || !doc.identity_key_pin.eq_ignore_ascii_case(&self.identity)
            || doc.certificate_thumbprint != self.certificate_thumbprint
        {
            return Err(PairingError::InvalidState);
        }
        doc.pairing.validate()?;
        Ok(doc.pairing)
    }
    fn save(&mut self, pairing: &PairingState) -> Result<(), PairingError> {
        self.publish(&self.identity, self.certificate_thumbprint.clone(), pairing)
    }
}
impl IdentityStore for FileStore {
    fn identity(&self) -> Result<Binding, PairingError> {
        Ok(Binding {
            key_pin: self.identity.clone(),
            certificate_ref: self
                .certificate_thumbprint
                .clone()
                .ok_or(PairingError::InvalidState)?,
        })
    }
    fn publish_identity(
        &mut self,
        binding: &Binding,
        pairing: &PairingState,
    ) -> Result<(), PairingError> {
        if self.certificate_thumbprint.is_none() {
            return Err(PairingError::InvalidState);
        }
        validate_binding(binding)?;
        self.publish(
            &binding.key_pin.to_uppercase(),
            Some(binding.certificate_ref.to_uppercase()),
            pairing,
        )?;
        self.identity = binding.key_pin.to_uppercase();
        self.certificate_thumbprint = Some(binding.certificate_ref.to_uppercase());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "1111111111111111111111111111111111111111111111111111111111111111";
    #[test]
    fn bound_identity_fixture_requires_its_explicit_mode_and_matching_locator() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("identity-fixture");
        let mut binding = Binding {
            key_pin: ID.into(),
            certificate_ref: "A".repeat(40),
        };
        let mut store = FileStore::identity_fixture(&directory, &binding, true).unwrap();
        let state = store.load().unwrap();
        binding.certificate_ref = "B".repeat(40);
        store.publish_identity(&binding, &state).unwrap();
        drop(store);
        let plain = FileStore::open(&directory, ID).unwrap();
        assert!(plain.load().is_err());
        drop(plain);
        assert!(FileStore::open_candidate(&directory).is_err());
        assert!(
            FileStore::identity_fixture(
                &directory,
                &Binding {
                    key_pin: ID.into(),
                    certificate_ref: "A".repeat(40)
                },
                false
            )
            .is_err()
        );
        assert_eq!(
            FileStore::identity_fixture(&directory, &binding, false)
                .unwrap()
                .identity()
                .unwrap()
                .certificate_ref,
            binding.certificate_ref
        );
    }
    #[test]
    fn exclusive_atomic_reload_identity_binding_and_corruption_fail_closed() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("fixture");
        let mut store = FileStore::initialize(&directory, ID).unwrap();
        assert!(FileStore::open(&directory, ID).is_err());
        let mut state = store.load().unwrap();
        state.protection.automatic_enrollment_used = true;
        store.save(&state).unwrap();
        drop(store);
        let store = FileStore::open(&directory, ID).unwrap();
        assert!(store.load().unwrap().protection.automatic_enrollment_used);
        drop(store);
        let other = FileStore::open(&directory, &"2".repeat(64)).unwrap();
        assert!(other.load().is_err());
        drop(other);
        std::fs::write(directory.join("pairing-state.json"), b"broken").unwrap();
        let store = FileStore::open(&directory, ID).unwrap();
        assert!(store.load().is_err());
        assert_eq!(
            std::fs::read(directory.join("pairing-state.json")).unwrap(),
            b"broken"
        );
    }
    #[test]
    fn candidate_identity_and_authorization_publish_together_and_fixture_mode_refuses_it() {
        use tapmypc_core::{identity::Binding, pairing::Pairing, streaming::Cancellation};
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("candidate");
        let binding = Binding {
            key_pin: "A".repeat(64),
            certificate_ref: "B".repeat(40),
        };
        let store = FileStore::initialize_candidate(&directory, &binding, &PairingState::default())
            .unwrap();
        assert!(FileStore::open(&directory, &binding.key_pin).is_err());
        let mut pairing = Pairing::load(store).unwrap();
        let now = time::OffsetDateTime::UNIX_EPOCH + time::Duration::days(20000);
        let invitation = pairing.open(now).unwrap();
        let token = pairing
            .redeem(&invitation.code, "Phone", false, now)
            .unwrap();
        let id = pairing.authenticate(&token).unwrap();
        pairing.permissions(id, true, true).unwrap();
        let viewer = pairing.begin_viewer(id, Cancellation::new(|| {})).unwrap();
        pairing.mark_viewer_ready(viewer.id);
        let audio = pairing.begin_audio(id, Cancellation::new(|| {})).unwrap();
        pairing
            .renew_identity(Binding {
                key_pin: binding.key_pin.clone(),
                certificate_ref: "C".repeat(40),
            })
            .unwrap();
        assert!(pairing.authenticate(&token).is_some());
        assert!(!viewer.cancellation.is_canceled());
        assert!(
            pairing
                .renew_identity(Binding {
                    key_pin: "D".repeat(64),
                    certificate_ref: "E".repeat(40)
                })
                .is_err()
        );
        let file = directory.join("pairing-state.json");
        let previous = directory.join("previous-state");
        std::fs::rename(&file, &previous).unwrap();
        std::fs::create_dir(&file).unwrap();
        let replacement = Binding {
            key_pin: "D".repeat(64),
            certificate_ref: "E".repeat(40),
        };
        assert_eq!(
            pairing.reset_identity(replacement.clone()),
            Err(PairingError::Storage)
        );
        assert!(pairing.authenticate(&token).is_some());
        assert!(!viewer.cancellation.is_canceled());
        assert!(!audio.cancellation.is_canceled());
        std::fs::remove_dir(&file).unwrap();
        std::fs::rename(&previous, &file).unwrap();
        let preferences = pairing.preferences();
        pairing.reset_identity(replacement.clone()).unwrap();
        assert!(pairing.authenticate(&token).is_none());
        assert!(viewer.cancellation.is_canceled());
        assert!(audio.cancellation.is_canceled());
        assert!(pairing.invitation(now).is_none());
        assert!(pairing.initial(now).unwrap().is_none());
        assert_eq!(pairing.preferences().port, preferences.port);
        drop(pairing);
        let store = FileStore::open_candidate(&directory).unwrap();
        assert_eq!(store.identity().unwrap().key_pin, replacement.key_pin);
        assert_eq!(
            store.identity().unwrap().certificate_ref,
            replacement.certificate_ref
        );
        assert!(store.load().unwrap().devices.is_empty());
        assert!(store.load().unwrap().protection.automatic_enrollment_used);
    }
    #[test]
    fn production_style_or_missing_directories_never_initialize_implicitly() {
        let root = tempfile::tempdir().unwrap();
        assert!(FileStore::open(root.path(), ID).is_err());
        std::fs::write(root.path().join("devices.json"), b"[]").unwrap();
        assert!(FileStore::initialize(root.path(), ID).is_err());
        assert!(!root.path().join("pairing-state.json").exists());
    }
}
