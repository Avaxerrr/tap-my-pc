//! Prepare a protected candidate copy; never start listeners or modify C# settings.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::Write,
    path::{Path, PathBuf},
};
use tapmypc_core::{
    identity::{Binding, IdentityStore},
    pairing::PairingStore,
};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceProof {
    pub version: u32,
    pub activated: bool,
    pub current: PathBuf,
    pub legacy: Option<PathBuf>,
    pub files: Vec<DigestFile>,
}
#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DigestFile {
    pub name: String,
    pub legacy: bool,
    pub sha256: String,
}
fn digests(snapshot: &crate::legacy::Snapshot) -> Vec<DigestFile> {
    snapshot
        .files
        .iter()
        .map(|f| DigestFile {
            name: f.name.clone(),
            legacy: f.legacy,
            sha256: Sha256::digest(&f.bytes)
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect(),
        })
        .collect()
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| "Could not create candidate backup/manifest")?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|_| "Could not flush candidate backup/manifest".into())
}
const FRESH_MARKER: &[u8] = b"TapMyPC Rust fresh identity v1\n";
pub fn mark_fresh(directory: &Path) -> Result<(), String> {
    write_new(&directory.join("fresh-storage.marker"), FRESH_MARKER)
}
fn is_fresh(directory: &Path) -> Result<bool, String> {
    use std::io::Read;
    let mut file = match std::fs::File::open(directory.join("fresh-storage.marker")) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err("Cannot read fresh-state marker".into()),
    };
    let mut bytes = Vec::new();
    std::io::Read::by_ref(&mut file)
        .take(129)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read fresh-state marker")?;
    if bytes != FRESH_MARKER
        || directory
            .join("migration-source.json")
            .try_exists()
            .map_err(|_| "Cannot inspect state origin")?
        || directory
            .join("source-backup")
            .try_exists()
            .map_err(|_| "Cannot inspect state origin")?
    {
        return Err("Ambiguous or invalid state origin".into());
    }
    Ok(true)
}
fn read_proof(directory: &Path) -> Result<SourceProof, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(directory.join("migration-source.json"))
        .map_err(|_| "Candidate migration manifest missing")?
        .take(32769)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read migration manifest")?;
    if bytes.len() > 32768 {
        return Err("Migration manifest exceeds size limit".into());
    }
    let proof: SourceProof =
        serde_json::from_slice(&bytes).map_err(|_| "Invalid migration manifest")?;
    if proof.version != 1
        || !proof.current.is_absolute()
        || proof.legacy.as_ref().is_some_and(|p| !p.is_absolute())
    {
        return Err("Invalid migration manifest paths/version".into());
    }
    Ok(proof)
}
/// Called only while both the legacy instance guard and candidate file lock are held.
pub fn verify_activation(
    directory: &Path,
    store: &crate::storage::FileStore,
) -> Result<(), String> {
    if is_fresh(directory)? {
        return Ok(());
    }
    let proof = read_proof(directory)?;
    if proof.activated {
        return Ok(());
    }
    let snapshot = crate::legacy::Snapshot::read(&proof.current, proof.legacy.as_deref())?;
    verify_source(&proof, &snapshot)?;
    let binding = store.identity().map_err(|_| "Candidate identity invalid")?;
    let pin =
        crate::platform::windows_certificate::public_key_pin(&snapshot.certificate_thumbprint)
            .map_err(|_| "Source certificate unavailable")?;
    if !pin.eq_ignore_ascii_case(&binding.key_pin)
        || !binding
            .certificate_ref
            .eq_ignore_ascii_case(&snapshot.certificate_thumbprint)
        || serde_json::to_value(store.load().map_err(|_| "Candidate state unavailable")?)
            .map_err(|_| "Cannot compare candidate state")?
            != serde_json::to_value(&snapshot.pairing).map_err(|_| "Cannot compare source state")?
    {
        return Err("Candidate identity/authorization differs from the prepared source; prepare a fresh copy".into());
    }
    let expected_firewall = snapshot
        .files
        .iter()
        .find(|f| f.name == "firewall-rules.json")
        .map(|f| crate::firewall::decode(&f.bytes))
        .transpose()?
        .unwrap_or_default();
    if crate::firewall::load(directory)? != expected_firewall {
        return Err(
            "Prepared firewall ownership differs from its source; prepare a fresh copy".into(),
        );
    }
    snapshot.recheck()
}
fn verify_source(proof: &SourceProof, snapshot: &crate::legacy::Snapshot) -> Result<(), String> {
    if proof.files != digests(snapshot) {
        return Err(
            "C# settings changed after preparation; prepare a fresh candidate before activation"
                .into(),
        );
    }
    Ok(())
}
pub fn activate(directory: &Path, store: &crate::storage::FileStore) -> Result<(), String> {
    verify_activation(directory, store)?;
    if is_fresh(directory)? {
        return Ok(());
    }
    let mut proof = read_proof(directory)?;
    if proof.activated {
        return Ok(());
    }
    proof.activated = true;
    let mut temporary = tempfile::NamedTempFile::new_in(directory)
        .map_err(|_| "Cannot stage activation manifest")?;
    temporary
        .write_all(&serde_json::to_vec_pretty(&proof).map_err(|_| "Cannot encode activation")?)
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(|_| "Cannot flush activation")?;
    temporary
        .persist(directory.join("migration-source.json"))
        .map_err(|_| "Cannot publish activation")?;
    Ok(())
}
pub fn prepare(current: &Path, legacy: Option<&Path>, destination: &Path) -> Result<(), String> {
    if destination
        .try_exists()
        .map_err(|_| "Cannot inspect candidate destination")?
    {
        return Err("Candidate destination already exists; nothing was overwritten".into());
    }
    let current = std::path::absolute(current).map_err(|_| "Invalid C# settings path")?;
    let legacy = legacy
        .map(std::path::absolute)
        .transpose()
        .map_err(|_| "Invalid legacy settings path")?;
    let destination = std::path::absolute(destination).map_err(|_| "Invalid candidate path")?;
    let parent = destination
        .parent()
        .ok_or("Candidate parent missing")?
        .canonicalize()
        .map_err(|_| "Create the candidate parent directory first")?;
    let snapshot = crate::legacy::Snapshot::read(&current, legacy.as_deref())?;
    let pin =
        crate::platform::windows_certificate::public_key_pin(&snapshot.certificate_thumbprint)
            .map_err(|_| "Saved certificate unavailable; automatic key replacement refused")?;
    if let Some(other) = &snapshot.fallback_identity
        && crate::platform::windows_certificate::public_key_pin(other)
            .map_err(|_| "Fallback identity unavailable")?
            != pin
    {
        return Err("Fallback credentials belong to another PC key; merge refused".into());
    }
    let staging = tempfile::Builder::new()
        .prefix(".tapmypc-migration-")
        .tempdir_in(&parent)
        .map_err(|_| "Could not create migration staging directory")?;
    let state = staging.path().join("state");
    let binding = Binding {
        key_pin: pin,
        certificate_ref: snapshot.certificate_thumbprint.clone(),
    };
    let store =
        crate::storage::FileStore::initialize_candidate(&state, &binding, &snapshot.pairing)
            .map_err(|_| "Could not prepare candidate state")?;
    let backup = state.join("source-backup");
    std::fs::create_dir(&backup).map_err(|_| "Could not create source backup")?;
    for file in &snapshot.files {
        let name = format!(
            "{}-{}",
            if file.legacy { "legacy" } else { "current" },
            file.name
        );
        write_new(&backup.join(name), &file.bytes)?;
    }
    if let Some(file) = snapshot
        .files
        .iter()
        .find(|f| f.name == "firewall-rules.json")
    {
        crate::firewall::save(&state, &crate::firewall::decode(&file.bytes)?)?;
    }
    let proof = SourceProof {
        version: 1,
        activated: false,
        current,
        legacy,
        files: digests(&snapshot),
    };
    write_new(
        &state.join("migration-source.json"),
        &serde_json::to_vec_pretty(&proof).map_err(|_| "Could not encode source manifest")?,
    )?;
    snapshot.recheck()?;
    drop(store); // Release the file lock before publishing the whole prepared directory.
    if state.parent() != Some(staging.path()) || staging.path().parent() != Some(parent.as_path()) {
        return Err("Migration staging path escaped its parent".into());
    }
    std::fs::rename(&state, &destination)
        .map_err(|_| "Could not publish candidate directory; original settings unchanged")?;
    let reopened = crate::storage::FileStore::open_candidate(&destination)
        .map_err(|_| "Prepared candidate failed exclusive reopen")?;
    let saved = reopened
        .load()
        .map_err(|_| "Prepared candidate state invalid")?;
    if reopened
        .identity()
        .map_err(|_| "Prepared candidate identity invalid")?
        .key_pin
        != binding.key_pin
        || saved.devices.len() != snapshot.pairing.devices.len()
    {
        return Err("Prepared candidate verification mismatch".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn activation_rejects_changed_added_and_removed_source_files() {
        let root = tempfile::tempdir().unwrap();
        let current = root.path().join("source");
        std::fs::create_dir(&current).unwrap();
        std::fs::write(
            current.join("identity.json"),
            serde_json::json!({"CertificateThumbprint":"A".repeat(40)}).to_string(),
        )
        .unwrap();
        let original = crate::legacy::Snapshot::read(&current, None).unwrap();
        let proof = SourceProof {
            version: 1,
            activated: false,
            current: current.clone(),
            legacy: None,
            files: digests(&original),
        };
        verify_source(&proof, &original).unwrap();
        std::fs::write(current.join("devices.json"), b"[]").unwrap();
        assert!(
            verify_source(
                &proof,
                &crate::legacy::Snapshot::read(&current, None).unwrap()
            )
            .is_err()
        );
        std::fs::remove_file(current.join("devices.json")).unwrap();
        std::fs::write(
            current.join("identity.json"),
            serde_json::json!({"CertificateThumbprint":"B".repeat(40)}).to_string(),
        )
        .unwrap();
        assert!(
            verify_source(
                &proof,
                &crate::legacy::Snapshot::read(&current, None).unwrap()
            )
            .is_err()
        );
        std::fs::remove_file(current.join("identity.json")).unwrap();
        assert!(crate::legacy::Snapshot::read(&current, None).is_err());
    }
    #[test]
    fn activated_candidate_no_longer_reimports_legacy_authority() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("candidate");
        let binding = Binding {
            key_pin: "A".repeat(64),
            certificate_ref: "B".repeat(40),
        };
        let store = crate::storage::FileStore::initialize_candidate(
            &directory,
            &binding,
            &Default::default(),
        )
        .unwrap();
        assert!(verify_activation(&directory, &store).is_err());
        let mut proof = SourceProof {
            version: 1,
            activated: false,
            current: root.path().join("missing-source"),
            legacy: None,
            files: vec![],
        };
        let manifest = directory.join("migration-source.json");
        std::fs::write(&manifest, serde_json::to_vec(&proof).unwrap()).unwrap();
        assert!(verify_activation(&directory, &store).is_err());
        proof.activated = true;
        std::fs::write(&manifest, serde_json::to_vec(&proof).unwrap()).unwrap();
        verify_activation(&directory, &store).unwrap();
        // Restart must preserve current Rust revocations even if the old C# files remain.
        activate(&directory, &store).unwrap();
        assert!(read_proof(&directory).unwrap().activated);
        std::fs::write(&manifest, vec![b' '; 32769]).unwrap();
        assert!(verify_activation(&directory, &store).is_err());
    }
    #[test]
    fn existing_destination_is_never_replaced_even_when_source_is_missing() {
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("existing");
        std::fs::create_dir(&destination).unwrap();
        std::fs::write(destination.join("keep"), b"original").unwrap();
        assert!(prepare(&root.path().join("missing"), None, &destination).is_err());
        assert_eq!(
            std::fs::read(destination.join("keep")).unwrap(),
            b"original"
        );
    }
}
