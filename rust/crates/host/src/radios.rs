use std::sync::{Arc, atomic::AtomicBool};
use tapmypc_core::{activity::ActivityFeed, audio::AudioNotice, bluetooth::RadioStatus};
#[derive(Clone)]
pub struct BluetoothControl {
    ui: crate::platform::windows_tray::UiDispatcher,
    gate: Arc<tokio::sync::Mutex<()>>,
    access: Arc<AtomicBool>,
    activity: ActivityFeed,
}
impl BluetoothControl {
    pub fn new(ui: crate::platform::windows_tray::UiDispatcher, activity: ActivityFeed) -> Self {
        Self {
            ui,
            gate: Default::default(),
            access: Default::default(),
            activity,
        }
    }
    pub async fn read(&self) -> RadioStatus {
        crate::platform::windows_bluetooth::radio_status().await
    }
    pub async fn set(&self, enabled: bool) -> Result<(AudioNotice, RadioStatus), String> {
        let _guard = self
            .gate
            .try_lock()
            .map_err(|_| "A Bluetooth change is already in progress")?;
        self.activity.publish(crate::controls::notice(
            "Bluetooth",
            if enabled {
                "Turning Bluetooth on…"
            } else {
                "Turning Bluetooth off…"
            }
            .into(),
            "Running",
        ));
        match crate::platform::windows_bluetooth::set_radio(enabled, &self.ui, &self.access).await {
            Ok(status) => {
                let confirmed = status.state == if enabled { "On" } else { "Off" };
                let event = self.activity.publish(crate::controls::notice(
                    "Bluetooth",
                    if confirmed {
                        format!("Bluetooth {}", if enabled { "on" } else { "off" })
                    } else {
                        "Bluetooth change requested; state is still transitioning.".into()
                    },
                    if confirmed { "Succeeded" } else { "Requested" },
                ));
                Ok((event, status))
            }
            Err(error) => {
                self.activity.publish(crate::controls::notice(
                    "Bluetooth",
                    error.clone(),
                    "Failed",
                ));
                Err(error)
            }
        }
    }
}

/// A read cannot retain a status request indefinitely; dropping cancels the WinRT query.
pub(crate) async fn bounded_read(
    read: impl std::future::Future<Output = RadioStatus>,
    deadline: std::time::Duration,
) -> RadioStatus {
    tokio::time::timeout(deadline, read)
        .await
        .unwrap_or_else(|_| RadioStatus {
            available: false,
            can_control: false,
            state: "Unavailable".into(),
            message: Some(
                "Windows Bluetooth status timed out. Other PC controls remain available.".into(),
            ),
        })
}
#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn stalled_radio_read_returns_unavailable_and_cancels_its_future() {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        struct Mark(Arc<AtomicBool>);
        impl Drop for Mark {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let dropped = Arc::new(AtomicBool::new(false));
        let mark = Mark(dropped.clone());
        let read = async move {
            let _mark = mark;
            std::future::pending::<()>().await;
            Default::default()
        };
        let state = super::bounded_read(read, std::time::Duration::from_millis(10)).await;
        assert!(!state.available && !state.can_control);
        assert_eq!(state.state, "Unavailable");
        assert!(dropped.load(Ordering::SeqCst));
    }
}
