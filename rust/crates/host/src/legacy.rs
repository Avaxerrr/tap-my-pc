//! Read-only C# settings conversion. Publication/identity checks are separate.
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    io::Read,
    path::{Path, PathBuf},
};
use tapmypc_core::{
    pairing::{PairedDevice, PairingState, Protection},
    preferences::{Appearance, HostPreferences, Shortcut, ShortcutKind},
};
use time::OffsetDateTime;
use uuid::Uuid;
const LIMIT: u64 = 131072;
const FILES: [&str; 7] = [
    "identity.json",
    "host.json",
    "devices.json",
    "pairing-protection.json",
    "appearance.json",
    "shortcuts.json",
    "firewall-rules.json",
];
pub struct SourceFile {
    pub name: String,
    pub legacy: bool,
    pub bytes: Vec<u8>,
}
pub struct Snapshot {
    pub certificate_thumbprint: String,
    pub fallback_identity: Option<String>,
    pub pairing: PairingState,
    pub files: Vec<SourceFile>,
    inputs: Vec<(PathBuf, Option<Vec<u8>>)>,
}
fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("Cannot read saved C# settings".into()),
    };
    let mut bytes = vec![];
    file.by_ref()
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read saved C# settings")?;
    if bytes.len() as u64 > LIMIT {
        return Err("Saved C# settings exceed size limit".into());
    }
    Ok(Some(bytes))
}
fn json<T: serde::de::DeserializeOwned>(bytes: &[u8], name: &str) -> Result<T, String> {
    serde_json::from_slice(bytes)
        .map_err(|_| format!("Saved {name} is invalid; original contents preserved"))
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Identity {
    certificate_thumbprint: String,
}
fn identity(bytes: &[u8]) -> Result<String, String> {
    let value: Identity = json(bytes, "identity.json")?;
    if value.certificate_thumbprint.len() != 40
        || !value
            .certificate_thumbprint
            .bytes()
            .all(|b| b.is_ascii_hexdigit())
    {
        return Err("Saved identity reference is invalid".into());
    }
    Ok(value.certificate_thumbprint.to_uppercase())
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Host {
    address: String,
    port: u16,
    #[serde(default)]
    version: Option<u32>,
    #[serde(default = "yes")]
    show_notifications: bool,
    #[serde(default = "yes")]
    connections_enabled: bool,
    #[serde(default)]
    tailscale_enabled: bool,
}
fn yes() -> bool {
    true
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LegacyProtection {
    automatic_enrollment_used: bool,
    failed_attempts: u8,
    #[serde(with = "time::serde::rfc3339")]
    attempts_reset_at: OffsetDateTime,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LegacyShortcut {
    id: Uuid,
    name: String,
    kind: u8,
    target: String,
}
impl Snapshot {
    pub fn read(current: &Path, legacy: Option<&Path>) -> Result<Self, String> {
        let mut files = vec![];
        let mut inputs = vec![];
        for name in FILES {
            let path = current.join(name);
            let bytes = read(&path)?;
            inputs.push((path, bytes.clone()));
            if let Some(bytes) = bytes {
                files.push(SourceFile {
                    name: name.into(),
                    legacy: false,
                    bytes,
                });
            } else if let Some(legacy) = legacy {
                let path = legacy.join(name);
                let bytes = read(&path)?;
                inputs.push((path, bytes.clone()));
                if let Some(bytes) = bytes {
                    files.push(SourceFile {
                        name: name.into(),
                        legacy: true,
                        bytes,
                    });
                }
            }
        }
        let selected: BTreeMap<_, _> = files.iter().map(|f| (f.name.as_str(), f)).collect();
        if let Some(file) = selected.get("firewall-rules.json") {
            crate::firewall::decode(&file.bytes)?;
        }
        let source_identity = selected.get("identity.json").ok_or(
            "Saved C# identity missing; automatic migration cannot create a replacement key",
        )?;
        let certificate_thumbprint = identity(&source_identity.bytes)?;
        let credential_fallback = selected.get("devices.json").is_some_and(|f| f.legacy);
        let fallback_identity = if !source_identity.legacy && credential_fallback {
            let path = legacy
                .ok_or("Legacy settings unavailable")?
                .join("identity.json");
            let bytes =
                read(&path)?.ok_or("Cannot bind fallback credentials to a saved identity")?;
            let other = identity(&bytes)?;
            inputs.push((path, Some(bytes)));
            if other != certificate_thumbprint {
                Some(other)
            } else {
                None
            }
        } else {
            None
        };
        let mut pairing = PairingState::default();
        if let Some(file) = selected.get("host.json") {
            let host: Host = json(&file.bytes, "host.json")?;
            if host.port < 1024
                || host.version.is_some_and(|v| !(1..=3).contains(&v))
                || (host.address != "auto" && host.address.parse::<std::net::Ipv4Addr>().is_err())
            {
                return Err("Saved host.json is invalid".into());
            }
            let tail = host
                .address
                .parse::<std::net::Ipv4Addr>()
                .is_ok_and(|a| a.octets()[0] == 100 && (64..=127).contains(&a.octets()[1]));
            pairing.host = HostPreferences {
                address: if host.version.is_none() || tail {
                    "auto".into()
                } else {
                    host.address
                },
                port: host.port,
                show_notifications: host.show_notifications,
                connections_enabled: host.connections_enabled,
                tailscale_enabled: host.tailscale_enabled || tail,
                bluetooth_enabled: true,
            };
        }
        if let Some(file) = selected.get("devices.json") {
            pairing.devices = json::<Vec<PairedDevice>>(&file.bytes, "devices.json")?;
            if pairing
                .devices
                .iter()
                .any(|d| d.created_at.unix_timestamp() <= -62135596800)
            {
                return Err("Saved client creation time is invalid".into());
            }
        }
        // Import never resurrects first-run enrollment or an invitation from the old host.
        pairing.protection.automatic_enrollment_used = true;
        if let Some(file) = selected.get("pairing-protection.json") {
            let protection: LegacyProtection = json(&file.bytes, "pairing-protection.json")?;
            if protection.failed_attempts > 0
                && (!protection.automatic_enrollment_used
                    || protection.attempts_reset_at.unix_timestamp() <= -62135596800)
            {
                return Err("Saved pairing protection is invalid".into());
            }
            pairing.protection = Protection {
                automatic_enrollment_used: true,
                failed_attempts: protection.failed_attempts,
                attempts_reset_at: (protection.attempts_reset_at.unix_timestamp() > -62135596800)
                    .then_some(protection.attempts_reset_at),
            };
        }
        if let Some(file) = selected.get("appearance.json") {
            pairing.appearance = json::<Appearance>(&file.bytes, "appearance.json")?;
        }
        if let Some(file) = selected.get("shortcuts.json") {
            for old in json::<Vec<LegacyShortcut>>(&file.bytes, "shortcuts.json")? {
                let kind = match old.kind {
                    0 => ShortcutKind::App,
                    1 => ShortcutKind::Website,
                    _ => return Err("Saved shortcut kind is invalid".into()),
                };
                if kind == ShortcutKind::App {
                    crate::platform::windows_shortcuts::validate_app(&old.target)?;
                }
                pairing.shortcuts.push(Shortcut {
                    id: old.id,
                    name: old.name,
                    kind,
                    target: old.target,
                });
            }
        }
        pairing
            .validate()
            .map_err(|_| "Saved C# authorization/preferences are invalid; contents preserved")?;
        let snapshot = Self {
            certificate_thumbprint,
            fallback_identity,
            pairing,
            files,
            inputs,
        };
        snapshot.recheck()?;
        Ok(snapshot)
    }
    /// Recheck immediately before publication; the owner host must also be stopped.
    pub fn recheck(&self) -> Result<(), String> {
        for (path, expected) in &self.inputs {
            if read(path)? != *expected {
                return Err("C# settings changed during migration; nothing was published".into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn source() -> (tempfile::TempDir, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("current");
        std::fs::create_dir(&path).unwrap();
        std::fs::write(
            path.join("identity.json"),
            serde_json::json!({"CertificateThumbprint":"A".repeat(40)}).to_string(),
        )
        .unwrap();
        (root, path)
    }
    #[test]
    fn legacy_numbers_and_defaults_convert_without_reopening_enrollment_or_rehashing() {
        let (_root, path) = source();
        let id = Uuid::new_v4();
        std::fs::write(path.join("devices.json"), serde_json::json!([{"Id":id,"Name":"Existing phone","TokenHash":"B".repeat(64),"CreatedAt":"2026-11-01T00:00:00+00:00","RemoteDesktopEnabled":true,"RemoteDesktopAudioEnabled":true}]).to_string()).unwrap();
        std::fs::write(path.join("host.json"), r#"{"Address":"100.100.1.2","Port":45831,"Version":3,"ShowNotifications":false,"ConnectionsEnabled":false}"#).unwrap();
        std::fs::write(
            path.join("appearance.json"),
            r#"{"Theme":"Forest","Accent":"Mint"}"#,
        )
        .unwrap();
        std::fs::write(path.join("shortcuts.json"), serde_json::json!([{"Id":Uuid::new_v4(),"Name":"Docs","Kind":1,"Target":"https://example.com/private"}]).to_string()).unwrap();
        let snapshot = Snapshot::read(&path, None).unwrap();
        assert_eq!(snapshot.pairing.devices[0].id, id);
        assert_eq!(snapshot.pairing.devices[0].token_hash, "B".repeat(64));
        assert_eq!(snapshot.pairing.host.address, "auto");
        assert!(snapshot.pairing.host.tailscale_enabled);
        assert!(!snapshot.pairing.host.connections_enabled);
        assert!(snapshot.pairing.protection.automatic_enrollment_used);
        assert_eq!(snapshot.pairing.shortcuts.len(), 1);
        assert_eq!(snapshot.certificate_thumbprint, "A".repeat(40));
        assert!(snapshot.fallback_identity.is_none());
        std::fs::write(path.join("devices.json"), b"[]").unwrap();
        assert!(snapshot.recheck().is_err());
    }
    #[test]
    fn invalid_current_files_never_fall_back_or_get_overwritten() {
        let (root, path) = source();
        let legacy = root.path().join("legacy");
        std::fs::create_dir(&legacy).unwrap();
        std::fs::write(path.join("devices.json"), b"broken").unwrap();
        std::fs::write(legacy.join("devices.json"), b"[]").unwrap();
        assert!(Snapshot::read(&path, Some(&legacy)).is_err());
        assert_eq!(std::fs::read(path.join("devices.json")).unwrap(), b"broken");
        std::fs::remove_file(path.join("devices.json")).unwrap();
        assert!(Snapshot::read(&path, Some(&legacy)).is_err()); // Fallback credential identity absent.
        std::fs::write(
            legacy.join("identity.json"),
            serde_json::json!({"CertificateThumbprint":"C".repeat(40)}).to_string(),
        )
        .unwrap();
        let snapshot = Snapshot::read(&path, Some(&legacy)).unwrap();
        assert_eq!(
            snapshot.fallback_identity.as_deref(),
            Some("CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC")
        );
    }
}
