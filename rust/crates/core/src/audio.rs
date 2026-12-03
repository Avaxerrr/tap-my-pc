use crate::activity::ActivityFeed;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioState {
    pub volume: i32,
    pub muted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AudioError {
    InvalidDevice,
    InvalidVolume,
    Unavailable,
    Busy,
    TimedOut,
}

/// Implementations own native resources; commands never call Windows directly.
pub trait AudioController {
    fn read(&mut self) -> Result<AudioState, AudioError>;
    fn set_volume(&mut self, percent: i32) -> Result<(), AudioError>;
    fn set_mute(&mut self, _muted: bool) -> Result<(), AudioError> {
        Err(AudioError::Unavailable)
    }
    fn outputs(&mut self) -> Result<Vec<AudioOutput>, AudioError> {
        Err(AudioError::Unavailable)
    }
    fn select_output(&mut self, _id: &str) -> Result<(), AudioError> {
        Err(AudioError::Unavailable)
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioOutput {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioNotice {
    pub sequence: u64,
    pub title: String,
    pub message: String,
    pub phase: String,
    pub at: String,
    pub audio: Option<AudioState>,
    pub due_at: Option<String>,
}

pub struct AudioCommands<C> {
    controller: C,
    activity: ActivityFeed,
}

impl<C: AudioController> AudioCommands<C> {
    pub fn outputs(&mut self) -> Result<Vec<AudioOutput>, AudioError> {
        self.controller.outputs()
    }
    pub fn select_output(
        &mut self,
        id: &str,
        at: impl Fn() -> String,
    ) -> Result<AudioNotice, AudioError> {
        if id.is_empty() || id.len() > 2048 || id.contains('\0') {
            return Err(AudioError::InvalidDevice);
        }
        let output = self
            .controller
            .outputs()?
            .into_iter()
            .find(|output| output.id == id)
            .ok_or(AudioError::InvalidDevice)?;
        self.activity.publish(AudioNotice {
            sequence: 0,
            title: "Audio output".into(),
            message: format!("Opening {}…", output.name),
            phase: "Running".into(),
            at: at(),
            audio: None,
            due_at: None,
        });
        let changed = self
            .controller
            .select_output(id)
            .and_then(|()| self.controller.outputs());
        match changed {
            Ok(outputs) => {
                let confirmed = outputs
                    .iter()
                    .any(|output| output.id == id && output.is_default);
                Ok(self.activity.publish(AudioNotice {
                    sequence: 0,
                    title: "Audio output".into(),
                    message: format!(
                        "Audio output{}: {}",
                        if confirmed { "" } else { " change requested" },
                        output.name
                    ),
                    phase: if confirmed { "Succeeded" } else { "Requested" }.into(),
                    at: at(),
                    audio: None,
                    due_at: None,
                }))
            }
            Err(error) => {
                self.activity.publish(AudioNotice {
                    sequence: 0,
                    title: "Audio output".into(),
                    message: "Could not change the audio output. Refresh devices.".into(),
                    phase: "Failed".into(),
                    at: at(),
                    audio: None,
                    due_at: None,
                });
                Err(error)
            }
        }
    }
    pub fn new(controller: C) -> Self {
        Self::with_activity(controller, ActivityFeed::default())
    }
    pub fn with_activity(controller: C, activity: ActivityFeed) -> Self {
        Self {
            controller,
            activity,
        }
    }
    pub fn snapshot(&mut self) -> (Option<AudioState>, Vec<AudioNotice>) {
        (self.controller.read().ok(), self.activity.recent())
    }
    pub fn set_mute(
        &mut self,
        muted: bool,
        at: impl Fn() -> String,
    ) -> Result<AudioNotice, AudioError> {
        let title = "Audio";
        self.activity.publish(AudioNotice {
            sequence: 0,
            title: title.into(),
            message: if muted {
                "Muting audio…"
            } else {
                "Unmuting audio…"
            }
            .into(),
            phase: "Running".into(),
            at: at(),
            audio: None,
            due_at: None,
        });
        let result = self
            .controller
            .set_mute(muted)
            .and_then(|()| self.controller.read());
        let (message, phase, audio) = match &result {
            Ok(audio) => (
                if audio.muted {
                    "Audio muted".into()
                } else {
                    format!("Audio unmuted · {}%", audio.volume)
                },
                "Succeeded",
                Some(*audio),
            ),
            Err(_) => (
                "Audio command failed. Check the PC and try again.".into(),
                "Failed",
                None,
            ),
        };
        let notice = self.activity.publish(AudioNotice {
            sequence: 0,
            title: title.into(),
            message,
            phase: phase.into(),
            at: at(),
            audio,
            due_at: None,
        });
        result.map(|_| notice)
    }
    pub fn set_volume(
        &mut self,
        percent: i32,
        at: impl Fn() -> String,
    ) -> Result<AudioNotice, AudioError> {
        if !(0..=100).contains(&percent) {
            return Err(AudioError::InvalidVolume);
        }
        self.publish(
            format!("Setting volume to {percent}%…"),
            "Running",
            None,
            at(),
        );
        let result = self
            .controller
            .set_volume(percent)
            .and_then(|()| self.controller.read());
        match result {
            Ok(audio) => Ok(self.publish(
                format!("Volume {}%", audio.volume),
                "Succeeded",
                Some(audio),
                at(),
            )),
            Err(error) => {
                self.publish(
                    "Volume command failed. Check the PC and try again.".into(),
                    "Failed",
                    None,
                    at(),
                );
                Err(error)
            }
        }
    }
    fn publish(
        &mut self,
        message: String,
        phase: &str,
        audio: Option<AudioState>,
        at: String,
    ) -> AudioNotice {
        let notice = AudioNotice {
            sequence: 0,
            title: "Volume".into(),
            message,
            phase: phase.into(),
            at,
            audio,
            due_at: None,
        };
        self.activity.publish(notice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fake {
        state: AudioState,
        fail: bool,
        writes: usize,
    }
    impl AudioController for Fake {
        fn read(&mut self) -> Result<AudioState, AudioError> {
            if self.fail {
                Err(AudioError::Unavailable)
            } else {
                Ok(self.state)
            }
        }
        fn set_volume(&mut self, value: i32) -> Result<(), AudioError> {
            self.writes += 1;
            self.state.volume = value;
            Ok(())
        }
    }
    fn fake() -> Fake {
        Fake {
            state: AudioState {
                volume: 40,
                muted: true,
            },
            fail: false,
            writes: 0,
        }
    }
    #[test]
    fn validation_precedes_native_work_and_success_keeps_mute_and_bounded_feedback() {
        let mut commands = AudioCommands::new(fake());
        for value in [-1, 101] {
            assert_eq!(
                commands.set_volume(value, String::new).unwrap_err(),
                AudioError::InvalidVolume
            );
        }
        assert_eq!(commands.controller.writes, 0);
        assert!(commands.snapshot().1.is_empty());
        for value in 0..40 {
            let notice = commands.set_volume(value, String::new).unwrap();
            assert_eq!(
                notice.audio.unwrap(),
                AudioState {
                    volume: value,
                    muted: true
                }
            );
        }
        let (_, history) = commands.snapshot();
        assert_eq!(history.len(), 30);
        assert_eq!(history[0].sequence, 80);
    }
    #[test]
    fn failed_readback_never_reports_success() {
        let mut controller = fake();
        controller.fail = true;
        let mut commands = AudioCommands::new(controller);
        assert_eq!(
            commands.set_volume(20, String::new).unwrap_err(),
            AudioError::Unavailable
        );
        assert_eq!(commands.snapshot().1[0].phase, "Failed");
        assert!(commands.snapshot().0.is_none());
    }
}
