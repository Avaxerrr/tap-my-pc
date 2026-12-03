use serde::Deserialize;
use std::sync::Arc;
use tapmypc_core::{activity::ActivityFeed, audio::AudioNotice, power::PowerAction};
use tokio::sync::Semaphore;

#[derive(Clone, Copy, Deserialize)]
pub enum MediaAction {
    PlayPause,
    Previous,
    Next,
}
#[derive(Clone, Copy, Deserialize)]
pub enum Direction {
    Up,
    Down,
}
#[derive(Clone, Copy)]
pub enum Operation {
    Media(MediaAction),
    Step(Direction),
    DisplayOff,
    Power(PowerAction),
}
#[derive(Clone)]
pub struct Controls {
    pub enabled: bool,
    pub simulated: bool,
    slots: Arc<Semaphore>,
    launch_slots: Arc<Semaphore>,
    pub activity: ActivityFeed,
}
impl Controls {
    pub fn new(enabled: bool, simulated: bool, activity: ActivityFeed) -> Self {
        Self {
            enabled,
            simulated,
            slots: Arc::new(Semaphore::new(1)),
            launch_slots: Arc::new(Semaphore::new(1)),
            activity,
        }
    }
    pub fn power_capabilities(&self) -> (bool, bool) {
        if !self.enabled {
            return (false, false);
        }
        if self.simulated {
            return (true, true);
        }
        #[cfg(windows)]
        {
            crate::platform::windows_controls::capabilities()
        }
        #[cfg(not(windows))]
        {
            (false, false)
        }
    }
    pub async fn launch_shortcut(
        &self,
        credentials: &crate::pairing::Credentials,
        id: uuid::Uuid,
    ) -> Result<AudioNotice, crate::shortcuts::LaunchError> {
        crate::shortcuts::launch(credentials, &self.activity, self.launch_slots.clone(), id).await
    }
    pub async fn run(&self, operation: Operation) -> Result<AudioNotice, String> {
        if !self.enabled {
            return Err("Windows controls unavailable.".into());
        }
        let permit = self
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| "Another Windows command is running.")?;
        let title = match operation {
            Operation::Power(action) => format!("{action:?}"),
            Operation::DisplayOff => "Displays".into(),
            Operation::Step(_) => "Volume".into(),
            Operation::Media(_) => "Media".into(),
        };
        let activity = self.activity.clone();
        activity.publish(notice(
            &title,
            "Sending request to Windows…".into(),
            "Running",
        ));
        let simulated = self.simulated;
        let result = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            if simulated {
                return Ok(());
            }
            #[cfg(windows)]
            {
                match operation {
                    Operation::Power(action) => crate::platform::windows_controls::power(action),
                    Operation::DisplayOff => crate::platform::windows_controls::display_off(),
                    Operation::Media(action) => {
                        crate::platform::windows_controls::media(match action {
                            MediaAction::PlayPause => 0xB3,
                            MediaAction::Next => 0xB0,
                            MediaAction::Previous => 0xB1,
                        })
                    }
                    Operation::Step(direction) => {
                        crate::platform::windows_controls::media(match direction {
                            Direction::Up => 0xAF,
                            Direction::Down => 0xAE,
                        })
                    }
                }
            }
            #[cfg(not(windows))]
            {
                Err("Windows required.".into())
            }
        })
        .await
        .map_err(|_| "Windows command worker failed.")?;
        match result {
            Ok(()) => Ok(activity.publish(notice(
                &title,
                if simulated {
                    "Simulated request completed; no Windows operation ran.".into()
                } else {
                    "Request sent to Windows.".into()
                },
                "Requested",
            ))),
            Err(error) => {
                activity.publish(notice(&title, error.clone(), "Failed"));
                Err(error)
            }
        }
    }
}
pub fn notice(title: &str, message: String, phase: &str) -> AudioNotice {
    AudioNotice {
        sequence: 0,
        title: title.into(),
        message,
        phase: phase.into(),
        at: crate::clock::now_text(),
        audio: None,
        due_at: None,
    }
}
