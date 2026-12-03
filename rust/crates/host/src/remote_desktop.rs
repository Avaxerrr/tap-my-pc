//! Owner-only capture-service setup. One job at a time; never exposed through HTTP.
use std::sync::{Arc, Mutex};
use tapmypc_core::activity::ActivityFeed;
use zeroize::Zeroizing;
#[derive(Clone, Copy, serde::Deserialize)]
pub enum Operation {
    Configure,
    Start,
    Stop,
    Save,
    ResetPassword,
}
impl Operation {
    pub fn name(self) -> &'static str {
        match self {
            Self::Configure => "Configure",
            Self::Start => "Start",
            Self::Stop => "Stop",
            Self::Save => "Save",
            Self::ResetPassword => "ResetPassword",
        }
    }
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub operation: Operation,
    pub max_fps: u8,
    pub keep_wallpaper: bool,
    pub password: Option<String>,
    #[serde(default)]
    pub remember_generated_password: bool,
    pub installer_path: Option<std::path::PathBuf>,
}
pub fn valid_password(value: &str) -> bool {
    (1..=8).contains(&value.len()) && value.bytes().all(|b| (32..=126).contains(&b))
}
impl Request {
    pub fn validate(&self) -> Result<(), String> {
        if self.remember_generated_password
            && (self.password.is_none()
                || !matches!(
                    self.operation,
                    Operation::Configure | Operation::ResetPassword
                ))
        {
            return Err(
                "Generated password acknowledgement is only available for password setup".into(),
            );
        }
        if !(5..=60).contains(&self.max_fps) {
            return Err("Viewer frame rate must be between 5 and 60".into());
        }
        if self.password.as_deref().is_some_and(|p| !valid_password(p)) {
            return Err("Viewer password must contain 1–8 printable ASCII characters".into());
        }
        if self.installer_path.is_some() && !matches!(self.operation, Operation::Configure) {
            return Err("A local installer is only available for setup".into());
        }
        Ok(())
    }
}
pub struct Progress {
    pub message: String,
    pub percent: Option<u8>,
}
pub struct Outcome {
    pub result: &'static str,
    pub error: Option<String>,
    pub download_failed: bool,
    pub generated_password: Option<Zeroizing<String>>,
}
impl Outcome {
    pub fn remember_chosen_password(&mut self, remember: bool, password: Option<&str>) {
        if remember && self.result == "Completed" && self.error.is_none() {
            self.generated_password = password.map(|p| Zeroizing::new(p.to_owned()));
        }
    }
    pub fn completed() -> Self {
        Self {
            result: "Completed",
            error: None,
            download_failed: false,
            generated_password: None,
        }
    }
    pub fn canceled() -> Self {
        Self {
            result: "Canceled",
            ..Self::completed()
        }
    }
}
#[derive(Clone)]
pub struct Controller(Arc<Inner>);
struct Inner {
    available: bool,
    state: Mutex<State>,
    backend: crate::viewer_backend::Backend,
    activity: ActivityFeed,
}
#[derive(Default)]
struct State {
    stopping: bool,
    running: bool,
    id: Option<uuid::Uuid>,
    progress: Option<Progress>,
    outcome: Option<Outcome>,
}
impl Controller {
    pub fn new(
        available: bool,
        backend: crate::viewer_backend::Backend,
        activity: ActivityFeed,
    ) -> Self {
        Self(Arc::new(Inner {
            available,
            state: Mutex::new(State::default()),
            backend,
            activity,
        }))
    }
    pub fn running(&self) -> bool {
        self.0
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .running
    }
    pub fn stop(&self) {
        self.0
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .stopping = true;
    }
    pub fn snapshot(&self) -> serde_json::Value {
        let state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
        serde_json::json!({"available":self.0.available,"running":state.running,"id":state.id,"progress":state.progress.as_ref().map(|p| &p.message),"percent":state.progress.as_ref().and_then(|p| p.percent),"result":state.outcome.as_ref().map(|o|o.result),"error":state.outcome.as_ref().and_then(|o|o.error.as_deref()),"downloadFailed":state.outcome.as_ref().is_some_and(|o|o.download_failed),"generatedPassword":state.outcome.as_ref().and_then(|o|o.generated_password.as_ref().map(|p|p.as_str()))})
    }
    pub fn dismiss_password(&self, id: uuid::Uuid) -> Result<(), String> {
        let mut state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.id != Some(id) || state.running {
            return Err("Viewer setup result changed".into());
        }
        if let Some(outcome) = &mut state.outcome {
            outcome.generated_password = None;
        }
        Ok(())
    }
    pub fn begin(&self, request: Request) -> Result<uuid::Uuid, String> {
        request.validate()?;
        let mut state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
        if !self.0.available || state.stopping {
            return Err("Capture service management unavailable in this host".into());
        }
        if state.running {
            return Err("Another capture service operation is running".into());
        }
        if state
            .outcome
            .as_ref()
            .is_some_and(|o| o.generated_password.is_some())
        {
            return Err(
                "Save and dismiss the generated viewer password before another operation".into(),
            );
        }
        let id = uuid::Uuid::new_v4();
        *state = State {
            running: true,
            id: Some(id),
            ..State::default()
        };
        drop(state);
        let controller = self.clone();
        tokio::spawn(async move {
            let reporting = controller.clone();
            let result = crate::platform::windows_viewer_setup::run(
                request,
                Arc::new(move |progress| {
                    reporting
                        .0
                        .state
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .progress = Some(progress);
                }),
            )
            .await;
            // Refresh only after an explicit operation; no resident service polling.
            let _ = controller.0.backend.inventory(true).await;
            controller.0.backend.changed();
            let outcome = result.unwrap_or_else(|error| Outcome {
                result: "Failed",
                error: Some(error),
                ..Outcome::completed()
            });
            controller.0.activity.publish(crate::controls::notice(
                "Remote Desktop setup",
                format!(
                    "Capture service operation {}",
                    outcome.result.to_ascii_lowercase()
                ),
                if outcome.result == "Completed" {
                    "Succeeded"
                } else if outcome.result == "Canceled" {
                    "Canceled"
                } else {
                    "Failed"
                },
            ));
            let mut state = controller.0.state.lock().unwrap_or_else(|e| e.into_inner());
            state.running = false;
            state.outcome = Some(outcome);
        });
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn generated_choice_is_retained_only_after_success_for_owner_acknowledgement() {
        for result in ["Completed", "Canceled", "Failed"] {
            let mut outcome = Outcome {
                result,
                ..Outcome::completed()
            };
            outcome.remember_chosen_password(true, Some("Secret12"));
            assert_eq!(outcome.generated_password.is_some(), result == "Completed");
        }
        let mut custom = Outcome::completed();
        custom.remember_chosen_password(false, Some("Secret12"));
        assert!(custom.generated_password.is_none());
    }
    #[tokio::test]
    async fn fixture_setup_is_disabled_and_invalid_requests_never_start_windows_helpers() {
        let activity = ActivityFeed::default();
        let controller = Controller::new(
            false,
            crate::viewer_backend::Backend::fixture(None),
            activity.clone(),
        );
        let mut request = Request {
            operation: Operation::Configure,
            max_fps: 25,
            keep_wallpaper: true,
            password: None,
            remember_generated_password: false,
            installer_path: None,
        };
        for password in ["", "123456789", "a\nb", "é"] {
            request.password = Some(password.into());
            assert!(request.validate().is_err());
        }
        request.password = Some("Good1234".into());
        assert!(request.validate().is_ok());
        request.max_fps = 61;
        assert!(request.validate().is_err());
        request.max_fps = 25;
        request.operation = Operation::Start;
        request.installer_path = Some("owned-fixture.exe".into());
        assert!(request.validate().is_err());
        request.installer_path = None;
        assert!(controller.begin(request).is_err());
        assert!(!controller.running());
        assert!(activity.recent().is_empty());
        assert!(controller.snapshot()["generatedPassword"].is_null());
    }
}
