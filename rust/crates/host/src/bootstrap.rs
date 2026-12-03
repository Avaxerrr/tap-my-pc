//! Explicit candidate startup. The installed host must relinquish its instance first.
use std::path::Path;
use tapmypc_core::identity::IdentityStore;

pub struct Candidate {
    pub config: crate::config::FixtureConfig,
    pub store: crate::storage::FileStore,
    pub instance: crate::platform::windows_instance::Instance,
    pub renewal: Option<crate::platform::windows_certificate::PendingRenewal>,
    pub warning: Option<String>,
}
pub fn candidate(directory: &Path) -> Result<Candidate, String> {
    // This must precede opening storage, publishing metadata or initializing devices.
    let instance = crate::platform::windows_instance::Instance::acquire()?;
    load(directory, instance)
}
pub fn default_directory() -> Result<std::path::PathBuf, String> {
    Ok(
        crate::platform::windows_paths::known(&windows::Win32::UI::Shell::FOLDERID_LocalAppData)?
            .join("TapMyPC-Rust"),
    )
}
pub fn normal() -> Result<Candidate, String> {
    let instance = crate::platform::windows_instance::Instance::acquire()?;
    let local =
        crate::platform::windows_paths::known(&windows::Win32::UI::Shell::FOLDERID_LocalAppData)?;
    let directory = default_directory()?;
    if !directory
        .try_exists()
        .map_err(|_| "Cannot inspect Rust settings directory")?
    {
        let current = local.join("TapMyPC");
        let legacy = local.join("PCRemote");
        if has_state(&current)? || has_state(&legacy)? {
            crate::migration::prepare(&current, Some(&legacy), &directory)?;
        } else {
            let pending = fresh(&directory, None)?;
            pending.commit();
        }
    }
    load(&directory, instance)
}
fn has_state(directory: &Path) -> Result<bool, String> {
    match std::fs::read_dir(directory) {
        Ok(mut entries) => match entries.next() {
            None => Ok(false),
            Some(Ok(_)) => Ok(true),
            Some(Err(_)) => Err("Cannot inspect previous desktop data".into()),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err("Cannot inspect previous desktop data".into()),
    }
}
fn fresh(
    directory: &Path,
    name: Option<&str>,
) -> Result<crate::platform::windows_identity_new::PendingIdentity, String> {
    if directory
        .try_exists()
        .map_err(|_| "Cannot inspect fresh destination")?
    {
        return Err("Fresh destination already exists; nothing overwritten".into());
    }
    let parent = directory
        .parent()
        .ok_or("Fresh destination parent missing")?
        .canonicalize()
        .map_err(|_| "Fresh destination parent unavailable")?;
    let staging = tempfile::Builder::new()
        .prefix(".tapmypc-fresh-")
        .tempdir_in(&parent)
        .map_err(|_| "Cannot stage first-run settings")?;
    let pending =
        crate::platform::windows_identity_new::create(std::net::Ipv4Addr::LOCALHOST, name)
            .map_err(|_| "Cannot create first-run identity")?;
    let (_, pin, _) = crate::platform::windows_tls::load(&pending.binding.certificate_ref)
        .map_err(|_| "First-run signing preflight failed")?;
    if pin != pending.binding.key_pin {
        return Err("First-run key mismatch".into());
    }
    let state = staging.path().join("state");
    let store = crate::storage::FileStore::initialize_candidate(
        &state,
        &pending.binding,
        &Default::default(),
    )
    .map_err(|_| "Cannot prepare first-run settings")?;
    crate::migration::mark_fresh(&state)?;
    crate::migration::verify_activation(&state, &store)?;
    drop(store);
    if state.parent() != Some(staging.path()) || staging.path().parent() != Some(parent.as_path()) {
        return Err("First-run staging escaped its parent".into());
    }
    std::fs::rename(&state, directory).map_err(|_| "Cannot publish first-run settings")?;
    let checked = crate::storage::FileStore::open_candidate(directory)
        .map_err(|_| "First-run settings failed reopen")?;
    crate::migration::verify_activation(directory, &checked)?;
    Ok(pending)
}
fn load(
    directory: &Path,
    instance: crate::platform::windows_instance::Instance,
) -> Result<Candidate, String> {
    let store = crate::storage::FileStore::open_candidate(directory)
        .map_err(|_| "Cannot open the protected candidate state exclusively")?;
    let binding = store
        .identity()
        .map_err(|_| "Candidate identity is invalid")?;
    crate::migration::verify_activation(directory, &store)?;
    let key_matches =
        crate::platform::windows_certificate::public_key_pin(&binding.certificate_ref)
            .is_ok_and(|pin| pin.eq_ignore_ascii_case(&binding.key_pin));
    let (renewal, warning) = if !key_matches {
        (None, Some("Saved certificate is missing or does not match the PC key. Remote access remains closed until local recovery.".into()))
    } else {
        match crate::platform::windows_certificate::renewal_needed(&binding.certificate_ref) {
        Ok(false) => (None, None),
        Ok(true) => match crate::platform::windows_certificate::prepare_renewal(&binding.certificate_ref) {
            Ok(pending) => (Some(pending), None),
            Err(_) => (None, Some("Same-key renewal failed; saved authority retained. Check the PC clock and renew or recover locally.".into())),
        },
        Err(_) => (None, Some("Saved certificate unavailable or not valid yet. Check the PC clock and use local identity recovery.".into())),
    }
    };
    let certificate_ref = renewal
        .as_ref()
        .map_or(binding.certificate_ref.as_str(), |pending| {
            pending.thumbprint.as_str()
        });
    Ok(Candidate {
        config: crate::config::FixtureConfig {
            identity_fixture: false,
            new_identity_name: None,
            viewer_audio: true,
            simulated_viewer_audio: false,
            viewer_port: None,
            discovery: true,
            windows_monitors: true,
            use_saved_preferences: true,
            network: Default::default(),
            tray: true,
            windows_controls: true,
            simulated_controls: false,
            windows_audio: true,
            pairing_directory: Some(directory.into()),
            initialize_pairing: false,
            fixture_only: false,
            certificate_thumbprint: certificate_ref.into(),
            token_hash: None,
            run_seconds: 0,
        },
        store,
        instance,
        renewal,
        warning,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_run_publishes_bound_state_once_and_never_overwrites_existing_data() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("fresh");
        let pending = fresh(
            &directory,
            Some(&format!("TapMyPC-Rust-{}", uuid::Uuid::new_v4())),
        )
        .unwrap();
        let store = crate::storage::FileStore::open_candidate(&directory).unwrap();
        let mut pairing = tapmypc_core::pairing::Pairing::load(store).unwrap();
        assert!(
            pairing
                .initial(time::OffsetDateTime::now_utc())
                .unwrap()
                .is_some()
        );
        assert!(
            pairing
                .initial(time::OffsetDateTime::now_utc())
                .unwrap()
                .is_none()
        );
        assert!(fresh(&directory, None).is_err());
        assert!(has_state(&directory).unwrap());
        drop(pairing); // Release state lock before dropping the owned temporary root.
        drop(pending); // The uncommitted disposable key/certificate are removed.
    }
    #[test]
    fn any_existing_legacy_contents_prevent_implicit_fresh_initialization() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("legacy");
        assert!(!has_state(&directory).unwrap());
        std::fs::create_dir(&directory).unwrap();
        assert!(!has_state(&directory).unwrap());
        std::fs::write(directory.join("unknown-state"), b"preserve").unwrap();
        assert!(has_state(&directory).unwrap());
    }
}
