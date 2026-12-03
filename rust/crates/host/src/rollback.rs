//! Export current authority for C# rollback. Never restore an old credential backup.
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::Path,
};
use tapmypc_core::{
    identity::{Binding, IdentityStore},
    pairing::{PairingState, PairingStore},
    preferences::ShortcutKind,
};

pub fn prepare(candidate: &Path, destination: &Path) -> Result<(), String> {
    if destination
        .try_exists()
        .map_err(|_| "Cannot inspect rollback destination")?
    {
        return Err("Rollback destination already exists; nothing overwritten".into());
    }
    // The running Rust host retains this lock for its entire lifetime.
    let store = crate::storage::FileStore::open_candidate(candidate).map_err(
        |_| "Stop the Rust host normally before preparing its current rollback snapshot",
    )?;
    let binding = store.identity().map_err(|_| "Candidate identity invalid")?;
    let bytes = source_bytes(candidate)?;
    let firewall = crate::firewall::load(candidate)?;
    let state = store
        .load()
        .map_err(|_| "Candidate authorization invalid")?;
    if source_bytes(candidate)? != bytes || crate::firewall::load(candidate)? != firewall {
        return Err("Candidate changed while taking the rollback snapshot".into());
    }
    let pin = crate::platform::windows_certificate::public_key_pin(&binding.certificate_ref)
        .map_err(|_| "Current certificate missing; identity recovery must be handled locally")?;
    if !pin.eq_ignore_ascii_case(&binding.key_pin) {
        return Err("Current certificate pin mismatch".into());
    }
    let source_hash = format!("{:X}", Sha256::digest(&bytes));
    let destination =
        std::path::absolute(destination).map_err(|_| "Invalid rollback destination")?;
    let parent = destination
        .parent()
        .ok_or("Rollback parent missing")?
        .canonicalize()
        .map_err(|_| "Create rollback parent first")?;
    let staging = tempfile::Builder::new()
        .prefix(".tapmypc-rollback-")
        .tempdir_in(&parent)
        .map_err(|_| "Cannot stage rollback")?;
    let root = staging.path().join("state");
    std::fs::create_dir(&root).map_err(|_| "Cannot create rollback state")?;
    crate::platform::local_security::restrict_directory(&root)
        .map_err(|_| "Cannot protect rollback state")?;
    write_snapshot(&root, &binding, &state)?;
    write(&root, "firewall-rules.json", json!(firewall))?;
    let files = [
        "identity.json",
        "host.json",
        "devices.json",
        "pairing-protection.json",
        "appearance.json",
        "shortcuts.json",
        "firewall-rules.json",
    ]
    .into_iter()
    .map(|name| {
        let bytes = std::fs::read(root.join(name)).map_err(|_| "Cannot verify rollback file")?;
        Ok(json!({"name":name,"sha256":format!("{:X}", Sha256::digest(bytes))}))
    })
    .collect::<Result<Vec<_>, String>>()?;
    write(
        &root,
        "rust-rollback.json",
        json!({
            "version":1, "applied":false,
            "candidateDirectory":std::path::absolute(candidate).map_err(|_| "Invalid candidate path")?,
            "sourceSha256":source_hash, "keyPin":binding.key_pin,
            "files":files,
            "firewallJournalSha256":format!("{:X}",Sha256::digest(serde_json::to_vec(&firewall).map_err(|_|"Cannot encode firewall proof")?)),
            "connectionsDisabledForCompatibility":state.host.connections_enabled && !state.host.bluetooth_enabled,
            "notice":"Inactive export only. Recheck source hash under both host locks before applying the complete snapshot; never restore original credential backups. Firewall/startup are separate."
        }),
    )?;
    // Parsing with the existing import contract catches naming/enumeration/date mistakes.
    crate::legacy::Snapshot::read(&root, None)?;
    if source_bytes(candidate)? != bytes || crate::firewall::load(candidate)? != firewall {
        return Err("Candidate changed before publishing rollback".into());
    }
    if root.parent() != Some(staging.path()) || staging.path().parent() != Some(parent.as_path()) {
        return Err("Rollback staging escaped its parent".into());
    }
    std::fs::rename(&root, destination).map_err(|_| "Cannot publish rollback directory")?;
    Ok(())
}
fn source_bytes(candidate: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(candidate.join("pairing-state.json"))
        .map_err(|_| "Cannot read rollback source")?
        .take(131073)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read rollback source")?;
    if bytes.len() > 131072 {
        return Err("Rollback source exceeds bound".into());
    }
    Ok(bytes)
}

/// Apply only a fresh export of the current Rust authority. Original migration
/// backups are never accepted as rollback input.
pub fn apply(
    candidate: &Path,
    export: &Path,
    destination: &Path,
    isolated: bool,
) -> Result<(), String> {
    let candidate = candidate
        .canonicalize()
        .map_err(|_| "Rollback candidate missing")?;
    let export = export
        .canonicalize()
        .map_err(|_| "Rollback export missing")?;
    let destination =
        std::path::absolute(destination).map_err(|_| "Invalid rollback destination")?;
    let destination = if destination.exists() {
        destination
            .canonicalize()
            .map_err(|_| "Cannot resolve rollback destination")?
    } else {
        destination
            .parent()
            .ok_or("Rollback destination has no parent")?
            .canonicalize()
            .map_err(|_| "Create rollback destination parent first")?
            .join(
                destination
                    .file_name()
                    .ok_or("Invalid rollback destination")?,
            )
    };
    if candidate.starts_with(&destination)
        || export.starts_with(&destination)
        || destination.starts_with(&candidate)
        || destination.starts_with(&export)
    {
        return Err("Rollback source/export/destination must be separate trees".into());
    }
    let _instance = if isolated {
        let temporary = std::env::temp_dir()
            .canonicalize()
            .map_err(|_| "Temporary directory unavailable")?;
        let root = candidate.parent().ok_or("Isolated rollback root missing")?;
        if root.parent() != Some(temporary.as_path())
            || !root
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("TapMyPC-RustMigration-"))
            || export.parent() != Some(root)
            || destination.parent() != Some(root)
        {
            return Err("Isolated rollback requires three sibling directories in its owned temporary fixture".into());
        }
        None
    } else {
        Some(crate::platform::windows_instance::Instance::acquire()?)
    };
    let store = crate::storage::FileStore::open_candidate(&candidate)
        .map_err(|_| "Stop the Rust host normally before applying rollback")?;
    let binding = store
        .identity()
        .map_err(|_| "Current PC identity invalid")?;
    let state_bytes = source_bytes(&candidate)?;
    let journal = crate::firewall::load(&candidate)?;
    let proof_path = export.join("rust-rollback.json");
    let proof_bytes = bounded(&proof_path)?;
    let mut proof: serde_json::Value =
        serde_json::from_slice(&proof_bytes).map_err(|_| "Invalid rollback manifest")?;
    if proof["version"] != 1
        || proof["applied"] != false
        || proof["keyPin"] != binding.key_pin
        || proof["sourceSha256"] != format!("{:X}", Sha256::digest(&state_bytes))
        || proof["firewallJournalSha256"]
            != format!(
                "{:X}",
                Sha256::digest(
                    serde_json::to_vec(&journal).map_err(|_| "Cannot verify firewall source")?
                )
            )
        || proof["candidateDirectory"]
            .as_str()
            .and_then(|p| Path::new(p).canonicalize().ok())
            .as_ref()
            != Some(&candidate)
    {
        return Err(
            "Rollback export is stale, already applied, or belongs to another candidate".into(),
        );
    }
    let pin = crate::platform::windows_certificate::public_key_pin(&binding.certificate_ref)
        .map_err(|_| "Current PC certificate unavailable")?;
    if !pin.eq_ignore_ascii_case(&binding.key_pin) {
        return Err("Current PC certificate pin mismatch".into());
    }
    let names = [
        "identity.json",
        "host.json",
        "appearance.json",
        "shortcuts.json",
        "firewall-rules.json",
        "pairing-protection.json",
        "devices.json",
    ];
    let entries = proof["files"]
        .as_array()
        .ok_or("Rollback file list missing")?;
    if entries.len() != names.len() {
        return Err("Incomplete rollback file list".into());
    }
    let mut files = Vec::new();
    for name in names {
        let matching: Vec<_> = entries.iter().filter(|f| f["name"] == name).collect();
        if matching.len() != 1 {
            return Err("Duplicate/missing rollback file".into());
        }
        let bytes = bounded(&export.join(name))?;
        if matching[0]["sha256"] != format!("{:X}", Sha256::digest(&bytes)) {
            return Err("Rollback file changed after export".into());
        }
        files.push((name, bytes));
    }
    let converted = crate::legacy::Snapshot::read(&export, None)?;
    if !converted
        .certificate_thumbprint
        .eq_ignore_ascii_case(&binding.certificate_ref)
        || !converted.pairing.protection.automatic_enrollment_used
    {
        return Err("Rollback identity/enrollment protection mismatch".into());
    }
    if export.join("rollback-apply.started.json").exists() {
        return Err("This rollback was already started. Do not replay credentials; inspect its protected backup and destination before recovery".into());
    }
    let backup = export.join("destination-backup");
    std::fs::create_dir(&backup).map_err(|_| "Cannot create fresh rollback destination backup")?;
    crate::platform::local_security::restrict_directory(&backup)
        .map_err(|_| "Cannot protect rollback backup")?;
    let mut previous = Vec::new();
    for name in names {
        let path = destination.join(name);
        let bytes = match std::fs::File::open(&path) {
            Ok(_) => Some(bounded(&path)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return Err("Cannot back up existing C# settings".into()),
        };
        if let Some(bytes) = &bytes {
            atomic_file(&backup, name, bytes)?;
        }
        previous.push(json!({"name":name,"present":bytes.is_some()}));
    }
    // All preflight failures occur before touching C# data.
    if source_bytes(&candidate)? != state_bytes
        || crate::firewall::load(&candidate)? != journal
        || bounded(&proof_path)? != proof_bytes
    {
        return Err("Rollback source changed during preflight".into());
    }
    atomic_file(&export,"rollback-apply.started.json",&serde_json::to_vec_pretty(&json!({"version":1,"destination":destination,"sourceSha256":proof["sourceSha256"],"previous":previous,"notice":"An interrupted apply intentionally leaves devices.json invalid, closing C# startup rather than reopening enrollment or restoring stale clients. Never replay this snapshot after C# has resumed."})).map_err(|_| "Cannot encode rollback transaction")?)?;
    if !destination.exists() {
        std::fs::create_dir(&destination).map_err(|_| "Cannot create C# settings destination")?;
        crate::platform::local_security::restrict_directory(&destination)
            .map_err(|_| "Cannot protect C# settings destination")?;
    }
    publish_settings(&destination,&files).map_err(|_| "Rollback settings publication did not finish. Keep both hosts stopped; the protected export/backup is retained. Do not restore old credentials or replay the export automatically")?;
    proof["applied"] = true.into();
    atomic_file(
        &export,
        "rust-rollback.json",
        &serde_json::to_vec_pretty(&proof)
            .map_err(|_| "Settings applied, but cannot encode completion proof; do not reapply")?,
    )
    .map_err(|_| "Settings applied, but completion proof could not be saved; do not reapply".into())
}
fn bounded(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| "Cannot read rollback file")?
        .take(131073)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read rollback file")?;
    if bytes.len() > 131072 {
        return Err("Rollback file exceeds bound".into());
    }
    Ok(bytes)
}
fn atomic_file(directory: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    let mut temporary =
        tempfile::NamedTempFile::new_in(directory).map_err(|_| "Cannot stage rollback file")?;
    temporary
        .write_all(bytes)
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(|_| "Cannot flush rollback file")?;
    temporary
        .persist(directory.join(name))
        .map_err(|_| "Cannot publish rollback file")?;
    Ok(())
}
fn publish_settings(destination: &Path, files: &[(&str, Vec<u8>)]) -> Result<(), String> {
    // A valid empty list could trigger first-run enrollment if protection has not
    // been published yet. An invalid list is a deliberate fail-closed barrier.
    atomic_file(
        destination,
        "devices.json",
        br#"{"TapMyPCRustRollback":"incomplete; keep host stopped"}"#,
    )?;
    for (name, bytes) in files.iter().filter(|(name, _)| *name != "devices.json") {
        atomic_file(destination, name, bytes)?;
    }
    let devices = files
        .iter()
        .find(|(name, _)| *name == "devices.json")
        .ok_or("Rollback devices missing")?;
    atomic_file(destination, "devices.json", &devices.1)
}
fn write(root: &Path, name: &str, value: serde_json::Value) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(&value).map_err(|_| "Cannot encode C# rollback state")?;
    if bytes.len() > 131072 {
        return Err("Rollback file exceeds C# size limit".into());
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join(name))
        .map_err(|_| "Cannot create rollback file")?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(|_| "Cannot flush rollback file".into())
}
fn write_snapshot(root: &Path, binding: &Binding, state: &PairingState) -> Result<(), String> {
    state.validate().map_err(|_| "Invalid rollback state")?;
    write(
        root,
        "identity.json",
        json!({"CertificateThumbprint":binding.certificate_ref}),
    )?;
    write(
        root,
        "host.json",
        json!({
            "Address":state.host.address, "Port":state.host.port, "Version":3,
            "ShowNotifications":state.host.show_notifications,
            // C# has no Bluetooth-only disable preference. Keep transports off rather
            // than silently advertising one that the owner disabled in Rust.
            "ConnectionsEnabled":state.host.connections_enabled && state.host.bluetooth_enabled,
            "TailscaleEnabled":state.host.tailscale_enabled
        }),
    )?;
    write(root, "devices.json", json!(state.devices))?;
    write(
        root,
        "pairing-protection.json",
        json!({
            "AutomaticEnrollmentUsed":true, "FailedAttempts":state.protection.failed_attempts,
            "AttemptsResetAt":state.protection.attempts_reset_at.map(|t| t.format(&time::format_description::well_known::Rfc3339)).transpose().map_err(|_| "Invalid protection timestamp")?
                .unwrap_or_else(|| "0001-01-01T00:00:00+00:00".into())
        }),
    )?;
    write(root, "appearance.json", json!(state.appearance))?;
    let shortcuts: Vec<_> = state.shortcuts.iter().map(|s| json!({
        "Id":s.id, "Name":s.name, "Kind": if s.kind == ShortcutKind::App { 0 } else { 1 }, "Target":s.target
    })).collect();
    write(root, "shortcuts.json", json!(shortcuts))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn failed_multi_file_apply_leaves_invalid_authorization_instead_of_old_clients_or_first_run() {
        let root = tempfile::tempdir().unwrap();
        let appearance = root.path().join("appearance.json");
        std::fs::write(&appearance, b"old appearance").unwrap();
        std::fs::write(root.path().join("devices.json"), b"[{\"old\":true}]").unwrap();
        let original_permissions = std::fs::metadata(&appearance).unwrap().permissions();
        let mut permissions = original_permissions.clone();
        permissions.set_readonly(true);
        std::fs::set_permissions(&appearance, permissions).unwrap();
        let result = publish_settings(
            root.path(),
            &[
                ("identity.json", b"new identity".to_vec()),
                ("appearance.json", b"new appearance".to_vec()),
                ("devices.json", b"[]".to_vec()),
            ],
        );
        std::fs::set_permissions(&appearance, original_permissions).unwrap();
        assert!(result.is_err());
        let bytes = std::fs::read(root.path().join("devices.json")).unwrap();
        assert!(serde_json::from_slice::<Vec<serde_json::Value>>(&bytes).is_err());
        assert_ne!(bytes, b"[{\"old\":true}]");
    }
    #[test]
    fn legacy_export_keeps_revocations_protection_and_numeric_shortcut_kinds() {
        use tapmypc_core::{
            pairing::{PairedDevice, Protection},
            preferences::Shortcut,
        };
        let root = tempfile::tempdir().unwrap();
        let binding = Binding {
            key_pin: "A".repeat(64),
            certificate_ref: "B".repeat(40),
        };
        let now = time::OffsetDateTime::now_utc();
        let retained = uuid::Uuid::new_v4();
        let mut state = PairingState::default();
        state.devices.push(PairedDevice {
            id: retained,
            name: "Retained phone".into(),
            token_hash: "C".repeat(64),
            created_at: now,
            name_customized: true,
            remote_desktop_enabled: true,
            remote_desktop_audio_enabled: false,
        });
        state.protection = Protection {
            automatic_enrollment_used: true,
            failed_attempts: 5,
            attempts_reset_at: Some(now + time::Duration::minutes(1)),
        };
        state.shortcuts.push(Shortcut {
            id: uuid::Uuid::new_v4(),
            name: "Docs".into(),
            kind: ShortcutKind::Website,
            target: "https://example.com".into(),
        });
        state.host.bluetooth_enabled = false;
        write_snapshot(root.path(), &binding, &state).unwrap();
        let loaded = crate::legacy::Snapshot::read(root.path(), None).unwrap();
        assert_eq!(loaded.pairing.devices.len(), 1);
        assert_eq!(loaded.pairing.devices[0].id, retained);
        assert_eq!(loaded.pairing.devices[0].token_hash, "C".repeat(64));
        assert!(loaded.pairing.devices[0].remote_desktop_enabled);
        assert!(!loaded.pairing.devices[0].remote_desktop_audio_enabled);
        assert_eq!(loaded.pairing.protection.failed_attempts, 5);
        assert_eq!(
            loaded.pairing.protection.attempts_reset_at,
            state.protection.attempts_reset_at
        );
        assert!(!loaded.pairing.host.connections_enabled);
        assert!(loaded.pairing.shortcuts[0].kind == ShortcutKind::Website);
        assert!(write_snapshot(root.path(), &binding, &state).is_err());
    }
    #[test]
    fn empty_protection_never_reopens_initial_enrollment_and_uses_dotnet_min_date() {
        let root = tempfile::tempdir().unwrap();
        let binding = Binding {
            key_pin: "A".repeat(64),
            certificate_ref: "B".repeat(40),
        };
        write_snapshot(root.path(), &binding, &Default::default()).unwrap();
        let loaded = crate::legacy::Snapshot::read(root.path(), None).unwrap();
        assert!(loaded.pairing.protection.automatic_enrollment_used);
        assert_eq!(loaded.pairing.protection.failed_attempts, 0);
        assert!(loaded.pairing.protection.attempts_reset_at.is_none());
    }
}
