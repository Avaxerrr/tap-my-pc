use crate::storage::FileStore;
use std::sync::{Arc, Mutex};
use tapmypc_core::{
    authentication::CredentialHash,
    pairing::{Client, Invitation, Pairing, PairingError},
};
use uuid::Uuid;

#[derive(Clone)]
pub enum Credentials {
    Fixture(Arc<CredentialHash>),
    Paired(Arc<Mutex<Pairing<FileStore>>>),
}
impl Credentials {
    pub async fn appearance(&self) -> tapmypc_core::preferences::Appearance {
        let Self::Paired(pairing) = self else {
            return Default::default();
        };
        let pairing = pairing.clone();
        tokio::task::spawn_blocking(move || {
            pairing
                .lock()
                .map(|p| p.appearance().clone())
                .unwrap_or_default()
        })
        .await
        .unwrap_or_default()
    }
    pub async fn seen(&self, id: Uuid, transport: tapmypc_core::presence::Transport) -> bool {
        let Self::Paired(pairing) = self else {
            return id.is_nil();
        };
        let pairing = pairing.clone();
        tokio::task::spawn_blocking(move || {
            pairing
                .lock()
                .map(|mut p| p.seen(id, transport, time::OffsetDateTime::now_utc()))
                .unwrap_or(false)
        })
        .await
        .unwrap_or(false)
    }
    pub async fn clear_presence(&self, transport: Option<tapmypc_core::presence::Transport>) {
        if let Self::Paired(pairing) = self {
            let pairing = pairing.clone();
            let _ = tokio::task::spawn_blocking(move || {
                if let Ok(mut p) = pairing.lock() {
                    p.clear_presence(transport);
                }
            })
            .await;
        }
    }
    pub async fn show_notifications(&self) -> bool {
        match self {
            Self::Fixture(_) => true,
            Self::Paired(pairing) => {
                let pairing = pairing.clone();
                tokio::task::spawn_blocking(move || {
                    pairing
                        .lock()
                        .map(|p| p.preferences().show_notifications)
                        .unwrap_or(false)
                })
                .await
                .unwrap_or(false)
            }
        }
    }
    pub async fn shortcuts(
        &self,
    ) -> Result<Vec<tapmypc_core::preferences::Shortcut>, PairingError> {
        let Self::Paired(pairing) = self else {
            return Ok(vec![]);
        };
        let pairing = pairing.clone();
        tokio::task::spawn_blocking(move || {
            Ok(pairing
                .lock()
                .map_err(|_| PairingError::Storage)?
                .shortcuts())
        })
        .await
        .map_err(|_| PairingError::Storage)?
    }
    pub async fn authenticate(&self, token: String) -> Option<Uuid> {
        match self {
            Self::Fixture(hash) => hash.verifies(&token).then_some(Uuid::nil()),
            Self::Paired(pairing) => {
                let pairing = pairing.clone();
                tokio::task::spawn_blocking(move || pairing.lock().ok()?.authenticate(&token))
                    .await
                    .ok()
                    .flatten()
            }
        }
    }
    pub async fn redeem(
        &self,
        supplied: String,
        name: String,
        qr: bool,
    ) -> Result<String, PairingError> {
        let Self::Paired(pairing) = self else {
            return Err(PairingError::Unauthorized);
        };
        let pairing = pairing.clone();
        tokio::task::spawn_blocking(move || {
            pairing.lock().map_err(|_| PairingError::Storage)?.redeem(
                &supplied,
                &name,
                qr,
                time::OffsetDateTime::now_utc(),
            )
        })
        .await
        .map_err(|_| PairingError::Storage)?
    }
    pub async fn local(&self, command: LocalCommand) -> Result<serde_json::Value, PairingError> {
        if matches!(self, Self::Fixture(_)) && matches!(command, LocalCommand::State) {
            return Ok(serde_json::json!({"clients":[],"invitation":null}));
        }
        let Self::Paired(pairing) = self else {
            return Err(PairingError::InvalidState);
        };
        let pairing = pairing.clone();
        tokio::task::spawn_blocking(move || {
            let mut pairing = pairing.lock().map_err(|_| PairingError::Storage)?;
            match command {
                LocalCommand::State => {
                    let clients: Vec<Client> = pairing.clients_at(time::OffsetDateTime::now_utc()); let invitation: Option<Invitation> = pairing.invitation(time::OffsetDateTime::now_utc());
                    Ok(serde_json::json!({"clients":clients,"invitation":invitation,"preferences":pairing.preferences(),"appearance":pairing.appearance(),"shortcuts":pairing.shortcuts(),"remoteDesktopViewer":pairing.viewer_name()}))
                }
                LocalCommand::OpenPairing => Ok(serde_json::json!({"invitation":pairing.open(time::OffsetDateTime::now_utc())?})),
                LocalCommand::ClosePairing => { pairing.close(); Ok(serde_json::json!({"closed":true})) }
                LocalCommand::Revoke { id } => { pairing.revoke(id)?; Ok(serde_json::json!({"revoked":true})) }
                LocalCommand::RevokeAll => { pairing.revoke_all()?; Ok(serde_json::json!({"revoked":true})) }
                LocalCommand::Rename { id, name } => { pairing.rename(id, &name)?; Ok(serde_json::json!({"renamed":true})) }
                LocalCommand::Permissions { id, desktop, audio } => { pairing.permissions(id, desktop, audio)?; Ok(serde_json::json!({"updated":true})) }
                LocalCommand::Preferences{value}=>{pairing.set_preferences(value)?;Ok(serde_json::json!({"saved":true}))}
                LocalCommand::Appearance{value}=>{pairing.set_appearance(value)?;Ok(serde_json::json!({"saved":true}))}
                LocalCommand::AddShortcut{name,kind,target}=>{pairing.add_shortcut(name,kind,target)?;Ok(serde_json::json!({"saved":true}))}
                LocalCommand::RemoveShortcut{id}=>{pairing.remove_shortcut(id)?;Ok(serde_json::json!({"removed":true}))}
            }
        }).await.map_err(|_| PairingError::Storage)?
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(tag = "command", rename_all = "camelCase", deny_unknown_fields)]
pub enum LocalCommand {
    Preferences {
        value: tapmypc_core::preferences::HostPreferences,
    },
    Appearance {
        value: tapmypc_core::preferences::Appearance,
    },
    AddShortcut {
        name: String,
        kind: tapmypc_core::preferences::ShortcutKind,
        target: String,
    },
    RemoveShortcut {
        id: Uuid,
    },
    State,
    OpenPairing,
    ClosePairing,
    Revoke {
        id: Uuid,
    },
    RevokeAll,
    Rename {
        id: Uuid,
        name: String,
    },
    Permissions {
        id: Uuid,
        desktop: bool,
        audio: bool,
    },
}
