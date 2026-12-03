//! Enrollment behavior with explicit time and durable store boundaries.
use crate::authentication::CredentialHash;
use rand::{Rng, RngCore, rngs::OsRng};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairingError {
    InvalidName,
    Unauthorized,
    Locked,
    Full,
    MissingClient,
    InvalidState,
    Storage,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PairedDevice {
    pub id: Uuid,
    pub name: String,
    pub token_hash: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(default)]
    pub name_customized: bool,
    #[serde(default)]
    pub remote_desktop_enabled: bool,
    #[serde(default)]
    pub remote_desktop_audio_enabled: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Protection {
    pub automatic_enrollment_used: bool,
    pub failed_attempts: u8,
    #[serde(with = "time::serde::rfc3339::option")]
    pub attempts_reset_at: Option<OffsetDateTime>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PairingState {
    #[serde(default)]
    pub host: crate::preferences::HostPreferences,
    #[serde(default)]
    pub appearance: crate::preferences::Appearance,
    #[serde(default)]
    pub shortcuts: Vec<crate::preferences::Shortcut>,
    pub devices: Vec<PairedDevice>,
    pub protection: Protection,
}

impl PairingState {
    pub fn validate(&self) -> Result<(), PairingError> {
        if !self.host.valid()
            || self.shortcuts.len() > 30
            || self
                .shortcuts
                .iter()
                .enumerate()
                .any(|(i, s)| !s.valid() || self.shortcuts[..i].iter().any(|o| o.id == s.id))
        {
            return Err(PairingError::InvalidState);
        }
        let p = &self.protection;
        if self.devices.len() > 20
            || p.failed_attempts > 5
            || (p.failed_attempts > 0
                && (!p.automatic_enrollment_used || p.attempts_reset_at.is_none()))
        {
            return Err(PairingError::InvalidState);
        }
        for (i, device) in self.devices.iter().enumerate() {
            if device.id.is_nil()
                || !valid_name(&device.name)
                || CredentialHash::from_hex(&device.token_hash).is_err()
                || (device.remote_desktop_audio_enabled && !device.remote_desktop_enabled)
                || self.devices[..i].iter().any(|other| {
                    other.id == device.id
                        || other.token_hash.eq_ignore_ascii_case(&device.token_hash)
                })
            {
                return Err(PairingError::InvalidState);
            }
        }
        Ok(())
    }
}

/// Save must atomically replace one complete state; failure leaves old state intact.
pub trait PairingStore {
    fn load(&self) -> Result<PairingState, PairingError>;
    fn save(&mut self, state: &PairingState) -> Result<(), PairingError>;
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Invitation {
    pub code: String,
    pub secret: String,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Client {
    pub id: Uuid,
    pub name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub name_customized: bool,
    pub remote_desktop_enabled: bool,
    pub remote_desktop_audio_enabled: bool,
    pub transport: Option<crate::presence::Transport>,
}

pub struct Pairing<S> {
    pub(crate) presence: crate::presence::Presence,
    pub(crate) streams: crate::streaming::Sessions,
    pub(crate) store: S,
    pub(crate) state: PairingState,
    invitation: Option<Invitation>,
    session_failures: u8,
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.trim().encode_utf16().count() <= 60
        && !name.chars().any(char::is_control)
}
fn random_hex() -> String {
    let mut bytes = [0; 32];
    OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

impl<S: PairingStore> Pairing<S> {
    pub fn viewer_allowed(&self, client: Uuid) -> (bool, bool) {
        self.state
            .devices
            .iter()
            .find(|d| d.id == client)
            .map(|d| {
                (
                    d.remote_desktop_enabled,
                    d.remote_desktop_enabled && d.remote_desktop_audio_enabled,
                )
            })
            .unwrap_or_default()
    }
    pub fn begin_viewer(
        &mut self,
        client: Uuid,
        cancellation: crate::streaming::Cancellation,
    ) -> Result<crate::streaming::Lease, crate::streaming::StreamingError> {
        self.streams
            .begin_viewer(client, self.viewer_allowed(client).0, cancellation)
    }
    pub fn begin_audio(
        &mut self,
        client: Uuid,
        cancellation: crate::streaming::Cancellation,
    ) -> Result<crate::streaming::Lease, crate::streaming::StreamingError> {
        self.streams
            .begin_audio(client, self.viewer_allowed(client).1, cancellation)
    }
    pub fn mark_viewer_ready(&mut self, id: Uuid) -> bool {
        self.streams.mark_ready(id)
    }
    pub fn end_viewer(&mut self, id: Uuid) {
        self.streams.end_viewer(id);
    }
    pub fn end_audio(&mut self, id: Uuid) {
        self.streams.end_audio(id);
    }
    pub fn viewer_name(&self) -> Option<String> {
        let client = self.streams.ready_client()?;
        self.state
            .devices
            .iter()
            .find(|d| d.id == client)
            .map(|d| d.name.clone())
    }
    pub fn preferences(&self) -> crate::preferences::HostPreferences {
        self.state.host.clone()
    }
    pub fn appearance(&self) -> crate::preferences::Appearance {
        self.state.appearance.clone()
    }
    pub fn shortcuts(&self) -> Vec<crate::preferences::Shortcut> {
        self.state.shortcuts.clone()
    }
    pub fn set_preferences(
        &mut self,
        value: crate::preferences::HostPreferences,
    ) -> Result<(), PairingError> {
        let mut state = self.state.clone();
        state.host = value;
        self.commit(state)
    }
    pub fn set_appearance(
        &mut self,
        value: crate::preferences::Appearance,
    ) -> Result<(), PairingError> {
        let mut state = self.state.clone();
        state.appearance = value;
        self.commit(state)
    }
    pub fn add_shortcut(
        &mut self,
        name: String,
        kind: crate::preferences::ShortcutKind,
        target: String,
    ) -> Result<(), PairingError> {
        let mut state = self.state.clone();
        state.shortcuts.push(crate::preferences::Shortcut {
            id: Uuid::new_v4(),
            name: name.trim().into(),
            kind,
            target: target.trim().into(),
        });
        self.commit(state)
    }
    pub fn remove_shortcut(&mut self, id: Uuid) -> Result<(), PairingError> {
        let mut state = self.state.clone();
        state.shortcuts.retain(|s| s.id != id);
        self.commit(state)
    }
    pub fn load(store: S) -> Result<Self, PairingError> {
        let state = store.load()?;
        state.validate()?;
        Ok(Self {
            presence: Default::default(),
            streams: Default::default(),
            store,
            state,
            invitation: None,
            session_failures: 0,
        })
    }
    pub fn open(&mut self, now: OffsetDateTime) -> Result<Invitation, PairingError> {
        if self.state.protection.failed_attempts >= 5
            && self
                .state
                .protection
                .attempts_reset_at
                .is_some_and(|t| t > now)
        {
            return Err(PairingError::Locked);
        }
        let mut next = self.state.clone();
        next.protection.automatic_enrollment_used = true;
        self.commit(next)?;
        let invitation = Invitation {
            code: OsRng.gen_range(100000..1000000).to_string(),
            secret: random_hex(),
            expires_at: now + Duration::minutes(5),
        };
        self.invitation = Some(invitation.clone());
        self.session_failures = 0;
        Ok(invitation)
    }
    pub fn initial(&mut self, now: OffsetDateTime) -> Result<Option<Invitation>, PairingError> {
        if self.state.protection.automatic_enrollment_used || !self.state.devices.is_empty() {
            return Ok(None);
        }
        self.open(now).map(Some)
    }
    pub fn close(&mut self) {
        self.invitation = None;
    }
    pub fn invitation(&self, now: OffsetDateTime) -> Option<Invitation> {
        self.invitation
            .as_ref()
            .filter(|i| i.expires_at > now)
            .cloned()
    }
    pub fn redeem(
        &mut self,
        supplied: &str,
        name: &str,
        qr: bool,
        now: OffsetDateTime,
    ) -> Result<String, PairingError> {
        if !valid_name(name) {
            return Err(PairingError::InvalidName);
        }
        let invitation = self.invitation(now).ok_or(PairingError::Unauthorized)?;
        let expected = if qr {
            &invitation.secret
        } else {
            &invitation.code
        };
        if !bool::from(expected.as_bytes().ct_eq(supplied.as_bytes())) {
            let p = &mut self.state.protection;
            if p.attempts_reset_at.is_none_or(|t| t <= now) {
                p.failed_attempts = 1;
                p.attempts_reset_at = Some(now + Duration::minutes(1));
            } else {
                p.failed_attempts = p.failed_attempts.saturating_add(1).min(5);
            }
            self.session_failures += 1;
            if self.session_failures >= 5 || p.failed_attempts >= 5 {
                self.close();
            }
            // In-memory protection is retained even if writing the failed attempt fails.
            if self.store.save(&self.state).is_err() {
                self.close();
                return Err(PairingError::Storage);
            }
            return Err(PairingError::Unauthorized);
        }
        if self.state.devices.len() >= 20 {
            return Err(PairingError::Full);
        }
        let token = random_hex();
        let mut next = self.state.clone();
        next.devices.push(PairedDevice {
            id: Uuid::new_v4(),
            name: name.trim().into(),
            token_hash: format!("{:X}", Sha256::digest(token.as_bytes())),
            created_at: now,
            name_customized: false,
            remote_desktop_enabled: false,
            remote_desktop_audio_enabled: false,
        });
        self.commit(next)?;
        self.close();
        Ok(token)
    }
    pub fn authenticate(&self, token: &str) -> Option<Uuid> {
        self.state
            .devices
            .iter()
            .find(|d| {
                CredentialHash::from_hex(&d.token_hash).is_ok_and(|hash| hash.verifies(token))
            })
            .map(|d| d.id)
    }
    pub fn clients(&self) -> Vec<Client> {
        self.state
            .devices
            .iter()
            .map(|d| Client {
                id: d.id,
                name: d.name.clone(),
                created_at: d.created_at,
                name_customized: d.name_customized,
                remote_desktop_enabled: d.remote_desktop_enabled,
                remote_desktop_audio_enabled: d.remote_desktop_audio_enabled,
                transport: None,
            })
            .collect()
    }
    pub fn seen(
        &mut self,
        id: Uuid,
        transport: crate::presence::Transport,
        now: OffsetDateTime,
    ) -> bool {
        if !self.state.devices.iter().any(|d| d.id == id) {
            return false;
        }
        self.presence.seen(id, transport, now);
        true
    }
    pub fn clear_presence(&mut self, transport: Option<crate::presence::Transport>) {
        self.presence.clear(transport);
    }
    pub fn clients_at(&self, now: OffsetDateTime) -> Vec<Client> {
        self.clients()
            .into_iter()
            .map(|mut client| {
                client.transport = self.presence.active(client.id, now);
                client
            })
            .collect()
    }
    pub fn revoke(&mut self, id: Uuid) -> Result<(), PairingError> {
        let mut next = self.state.clone();
        next.devices.retain(|d| d.id != id);
        self.commit(next)
    }
    pub fn revoke_all(&mut self) -> Result<(), PairingError> {
        let mut next = self.state.clone();
        next.devices.clear();
        self.commit(next)?;
        self.close();
        Ok(())
    }
    pub fn rename(&mut self, id: Uuid, name: &str) -> Result<(), PairingError> {
        if !valid_name(name) {
            return Err(PairingError::InvalidName);
        }
        let mut next = self.state.clone();
        let client = next
            .devices
            .iter_mut()
            .find(|d| d.id == id)
            .ok_or(PairingError::MissingClient)?;
        client.name = name.trim().into();
        client.name_customized = true;
        self.commit(next)
    }
    pub fn permissions(
        &mut self,
        id: Uuid,
        desktop: bool,
        audio: bool,
    ) -> Result<(), PairingError> {
        if audio && !desktop {
            return Err(PairingError::InvalidState);
        }
        let mut next = self.state.clone();
        let client = next
            .devices
            .iter_mut()
            .find(|d| d.id == id)
            .ok_or(PairingError::MissingClient)?;
        client.remote_desktop_enabled = desktop;
        client.remote_desktop_audio_enabled = audio;
        self.commit(next)
    }
    fn commit(&mut self, next: PairingState) -> Result<(), PairingError> {
        next.validate()?;
        self.store.save(&next)?;
        self.state = next;
        self.presence
            .retain(|id| self.state.devices.iter().any(|d| d.id == *id));
        self.streams.reconcile(|id| self.viewer_allowed(id));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    #[derive(Clone, Default)]
    struct Memory(Arc<Mutex<(PairingState, bool)>>);
    impl PairingStore for Memory {
        fn load(&self) -> Result<PairingState, PairingError> {
            Ok(self.0.lock().unwrap().0.clone())
        }
        fn save(&mut self, state: &PairingState) -> Result<(), PairingError> {
            let mut memory = self.0.lock().unwrap();
            if memory.1 {
                return Err(PairingError::Storage);
            }
            memory.0 = state.clone();
            Ok(())
        }
    }
    fn now() -> OffsetDateTime {
        OffsetDateTime::UNIX_EPOCH + Duration::days(20000)
    }
    #[test]
    fn presence_is_ephemeral_and_failed_revocation_retains_current_authority() {
        use crate::presence::Transport;
        let store = Memory::default();
        let mut p = Pairing::load(store.clone()).unwrap();
        let i = p.open(now()).unwrap();
        let token = p.redeem(&i.code, "Phone", false, now()).unwrap();
        let id = p.authenticate(&token).unwrap();
        assert!(!p.seen(Uuid::new_v4(), Transport::WiFi, now()));
        assert!(p.seen(id, Transport::WiFi, now()));
        assert!(p.clients_at(now())[0].transport == Some(Transport::WiFi));
        assert!(
            p.clients_at(now() + Duration::seconds(10))[0]
                .transport
                .is_none()
        );
        assert!(
            Pairing::load(store.clone()).unwrap().clients_at(now())[0]
                .transport
                .is_none()
        );
        store.0.lock().unwrap().1 = true;
        assert!(p.revoke(id).is_err());
        assert!(p.clients_at(now())[0].transport.is_some());
        store.0.lock().unwrap().1 = false;
        p.revoke(id).unwrap();
        assert!(p.authenticate(&token).is_none());
        assert!(p.presence.active(id, now()).is_none());
    }
    #[test]
    fn manual_and_qr_are_one_window_and_reload_retains_only_hashes() {
        let store = Memory::default();
        let mut p = Pairing::load(store.clone()).unwrap();
        let i = p.initial(now()).unwrap().unwrap();
        assert_eq!(i.code.len(), 6);
        assert_eq!(i.secret.len(), 64);
        let token = p.redeem(&i.code, " Phone ", false, now()).unwrap();
        assert_eq!(
            p.redeem(&i.secret, "Other", true, now()),
            Err(PairingError::Unauthorized)
        );
        let mut loaded = Pairing::load(store.clone()).unwrap();
        let id = loaded.authenticate(&token).unwrap();
        assert_ne!(store.load().unwrap().devices[0].token_hash, token);
        assert!(loaded.initial(now()).unwrap().is_none());
        loaded.revoke(id).unwrap();
        assert!(Pairing::load(store).unwrap().authenticate(&token).is_none());
    }
    #[test]
    fn regenerated_invitations_share_persistent_attempt_budget_and_expire() {
        let store = Memory::default();
        for _ in 0..5 {
            let mut p = Pairing::load(store.clone()).unwrap();
            p.open(now()).unwrap();
            assert_eq!(
                p.redeem("bad", "Phone", false, now()),
                Err(PairingError::Unauthorized)
            );
        }
        let mut p = Pairing::load(store).unwrap();
        assert!(matches!(p.open(now()), Err(PairingError::Locked)));
        let t = now() + Duration::minutes(1);
        let i = p.open(t).unwrap();
        assert_eq!(
            p.redeem(&i.secret, "Phone", true, t + Duration::minutes(5)),
            Err(PairingError::Unauthorized)
        );
        let i = p.open(t).unwrap();
        assert!(p.redeem(&i.secret, "Phone", true, t).is_ok());
    }
    #[test]
    fn storage_failure_never_publishes_credentials_or_revocation() {
        let store = Memory::default();
        let mut p = Pairing::load(store.clone()).unwrap();
        let i = p.open(now()).unwrap();
        store.0.lock().unwrap().1 = true;
        assert_eq!(
            p.redeem(&i.code, "Phone", false, now()),
            Err(PairingError::Storage)
        );
        assert!(p.clients().is_empty());
        assert_eq!(
            p.redeem("bad", "Phone", false, now()),
            Err(PairingError::Storage)
        );
        assert!(p.invitation(now()).is_none());
        store.0.lock().unwrap().1 = false;
        let i = p.open(now()).unwrap();
        let token = p.redeem(&i.code, "Phone", false, now()).unwrap();
        store.0.lock().unwrap().1 = true;
        assert_eq!(p.revoke_all(), Err(PairingError::Storage));
        assert!(p.authenticate(&token).is_some());
    }
    #[test]
    fn invalid_names_permissions_and_state_rejected() {
        let mut p = Pairing::load(Memory::default()).unwrap();
        let i = p.open(now()).unwrap();
        for name in [" ", "a\nb", &"😀".repeat(31)] {
            assert_eq!(
                p.redeem(&i.code, name, false, now()),
                Err(PairingError::InvalidName)
            );
        }
        let token = p.redeem(&i.secret, "Phone", true, now()).unwrap();
        let id = p.authenticate(&token).unwrap();
        assert_eq!(
            p.permissions(id, false, true),
            Err(PairingError::InvalidState)
        );
        p.permissions(id, true, true).unwrap();
        p.rename(id, "Laptop").unwrap();
        assert!(p.clients()[0].name_customized);
        assert_eq!(p.clients()[0].name, "Laptop");
        let mut bad = PairingState::default();
        bad.protection.failed_attempts = 1;
        assert_eq!(bad.validate(), Err(PairingError::InvalidState));
    }
    #[test]
    fn persisted_revocation_cancels_streams_but_failed_saves_do_not_change_authority() {
        use crate::streaming::Cancellation;
        let store = Memory::default();
        let mut p = Pairing::load(store.clone()).unwrap();
        let invite = p.open(now()).unwrap();
        let token = p.redeem(&invite.secret, "Viewer", true, now()).unwrap();
        let client = p.authenticate(&token).unwrap();
        p.permissions(client, true, true).unwrap();
        let viewer = p.begin_viewer(client, Cancellation::new(|| {})).unwrap();
        assert!(p.mark_viewer_ready(viewer.id));
        let audio = p.begin_audio(client, Cancellation::new(|| {})).unwrap();
        store.0.lock().unwrap().1 = true;
        assert_eq!(p.revoke(client), Err(PairingError::Storage));
        assert!(!viewer.cancellation.is_canceled());
        assert!(!audio.cancellation.is_canceled());
        store.0.lock().unwrap().1 = false;
        p.permissions(client, true, false).unwrap();
        assert!(!viewer.cancellation.is_canceled());
        assert!(audio.cancellation.is_canceled());
        assert_eq!(p.viewer_name().as_deref(), Some("Viewer"));
        p.revoke_all().unwrap();
        assert!(viewer.cancellation.is_canceled());
        assert!(p.viewer_name().is_none());
        assert!(p.authenticate(&token).is_none());
    }
    #[test]
    fn preferences_and_approved_shortcuts_are_atomic_and_survive_reload() {
        use crate::preferences::{Accent, Appearance, ShortcutKind, Theme};
        let store = Memory::default();
        let mut p = Pairing::load(store.clone()).unwrap();
        let mut host = p.preferences();
        host.connections_enabled = false;
        host.port = 45832;
        p.set_preferences(host).unwrap();
        p.set_appearance(Appearance {
            theme: Theme::Forest,
            accent: Accent::Mint,
        })
        .unwrap();
        p.add_shortcut(
            "  Documentation  ".into(),
            ShortcutKind::Website,
            "https://example.com/help".into(),
        )
        .unwrap();
        let id = p.shortcuts()[0].id;
        assert_eq!(p.shortcuts()[0].name, "Documentation");
        assert_eq!(
            p.add_shortcut(
                "Bad".into(),
                ShortcutKind::Website,
                "https://user:secret@example.com".into()
            ),
            Err(PairingError::InvalidState)
        );
        store.0.lock().unwrap().1 = true;
        assert_eq!(p.remove_shortcut(id), Err(PairingError::Storage));
        assert_eq!(p.shortcuts().len(), 1);
        store.0.lock().unwrap().1 = false;
        let mut p = Pairing::load(store).unwrap();
        assert!(!p.preferences().connections_enabled);
        assert_eq!(p.preferences().port, 45832);
        assert!(matches!(p.appearance().theme, Theme::Forest));
        assert!(matches!(p.appearance().accent, Accent::Mint));
        assert_eq!(p.shortcuts()[0].id, id);
        p.remove_shortcut(id).unwrap();
        assert!(p.shortcuts().is_empty());
    }
    #[test]
    fn slow_failures_still_close_window_and_cap_clients() {
        let mut p = Pairing::load(Memory::default()).unwrap();
        p.open(now()).unwrap();
        for n in 0..5 {
            assert_eq!(
                p.redeem("bad", "Phone", false, now() + Duration::seconds(n * 50)),
                Err(PairingError::Unauthorized)
            );
        }
        assert!(p.invitation(now()).is_none());
        for _ in 0..20 {
            let t = now() + Duration::minutes(6);
            let i = p.open(t).unwrap();
            p.redeem(&i.secret, "Phone", true, t).unwrap();
        }
        let t = now() + Duration::minutes(6);
        let i = p.open(t).unwrap();
        assert_eq!(
            p.redeem(&i.secret, "Phone", true, t),
            Err(PairingError::Full)
        );
    }
}
