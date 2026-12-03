use std::sync::Arc;
use tapmypc_core::{activity::ActivityFeed, audio::AudioNotice};
use tokio::sync::Semaphore;

pub enum LaunchError {
    Missing,
    Storage,
    Busy,
    Failed(String),
}
pub async fn launch(
    credentials: &crate::pairing::Credentials,
    activity: &ActivityFeed,
    slots: Arc<Semaphore>,
    id: uuid::Uuid,
) -> Result<AudioNotice, LaunchError> {
    let permit = slots.try_acquire_owned().map_err(|_| LaunchError::Busy)?;
    let shortcut = credentials
        .shortcuts()
        .await
        .map_err(|_| LaunchError::Storage)?
        .into_iter()
        .find(|s| s.id == id)
        .ok_or(LaunchError::Missing)?;
    let name = shortcut.name.clone();
    activity.publish(crate::controls::notice(
        "Shortcut",
        format!("Opening {name}…"),
        "Running",
    ));
    let result = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        crate::platform::windows_shortcuts::launch(&shortcut)
    })
    .await
    .map_err(|_| LaunchError::Failed("Shortcut worker failed".into()))?;
    match result {
        Ok(()) => Ok(activity.publish(crate::controls::notice(
            "Shortcut",
            format!("Open request sent: {name}"),
            "Requested",
        ))),
        Err(error) => {
            activity.publish(crate::controls::notice(
                "Shortcut",
                format!("Could not open {name}. Check its saved target on the PC."),
                "Failed",
            ));
            Err(LaunchError::Failed(error))
        }
    }
}
