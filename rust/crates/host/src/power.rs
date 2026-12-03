use crate::controls::{Controls, Operation, notice};
use std::sync::{Arc, Mutex};
use tapmypc_core::{
    audio::AudioNotice,
    power::{PendingPower, PowerAction, PowerError, PowerScheduler, SchedulerState},
};
use tokio::sync::{mpsc, watch};
use uuid::Uuid;

#[derive(Clone)]
pub struct PowerHandle {
    scheduler: Arc<Mutex<PowerScheduler>>,
    changed: watch::Sender<u64>,
    controls: Controls,
    dispatch: mpsc::Sender<PowerAction>,
}
pub struct PowerWorker {
    pub handle: PowerHandle,
    task: tokio::task::JoinHandle<()>,
}
impl PowerHandle {
    pub fn resumed(&self) {
        self.changed.send_modify(|v| *v = v.wrapping_add(1));
    }
    pub fn begin_exit(&self) -> bool {
        self.scheduler
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .begin_exit()
    }
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }
    pub fn cancel_exit_notice(&self) {
        self.controls.activity.publish(notice(
            "Exit paused",
            if self.state().pending.is_some() {
                "Cancel the pending power timer in TapMyPC before exiting."
            } else {
                "Wait for the current power request to finish before exiting."
            }
            .into(),
            "Requested",
        ));
    }
    pub fn state(&self) -> SchedulerState {
        self.scheduler
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .state()
    }
    pub fn schedule(&self, action: PowerAction, delay: i32) -> Result<PendingPower, PowerError> {
        if !self.controls.enabled {
            return Err(PowerError::Unavailable);
        }
        let (sleep, hibernate) = self.controls.power_capabilities();
        let pending = self
            .scheduler
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .schedule(
                action,
                delay,
                time::OffsetDateTime::now_utc(),
                sleep,
                hibernate,
            )?;
        let mut event = notice(
            &format!("{action:?}"),
            format!("{action:?} scheduled in {delay} seconds. You can cancel before it starts."),
            "Scheduled",
        );
        event.due_at = Some(
            pending
                .due_at
                .format(&time::format_description::well_known::Rfc3339)
                .expect("UTC format"),
        );
        self.controls.activity.publish(event);
        self.changed.send_modify(|v| *v = v.wrapping_add(1));
        Ok(pending)
    }
    pub fn cancel(&self, id: Uuid) -> bool {
        let cancelled = self
            .scheduler
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .cancel(id);
        if cancelled {
            self.controls.activity.publish(notice(
                "Power action canceled",
                "The pending power action will not run.".into(),
                "Canceled",
            ));
            self.changed.send_modify(|v| *v = v.wrapping_add(1));
        }
        cancelled
    }
    pub fn prepare(&self, action: PowerAction) -> Result<(Uuid, AudioNotice), PowerError> {
        if !self.controls.enabled {
            return Err(PowerError::Unavailable);
        }
        let (sleep, hibernate) = self.controls.power_capabilities();
        let id = self
            .scheduler
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .prepare_immediate(action, sleep, hibernate)?;
        let event = self.controls.activity.publish(notice(
            &format!("{action:?}"),
            format!("{action:?} requested."),
            "Requested",
        ));
        Ok((id, event))
    }
    pub fn complete(&self, id: Uuid, sent: bool) {
        if !sent {
            self.abandon(id);
            return;
        }
        let action = self
            .scheduler
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take_immediate(id);
        if let Some(action) = action {
            // Once the response is sent, dispatch belongs to the host worker.
            // This synchronous handoff cannot be canceled with the connection.
            if self.dispatch.try_send(action).is_err() {
                let error =
                    "Host power worker is unavailable; no power action was dispatched.".to_owned();
                self.scheduler
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .failed(error.clone());
                self.controls
                    .activity
                    .publish(notice("Power", error, "Failed"));
                self.changed.send_modify(|v| *v = v.wrapping_add(1));
            }
        }
    }
    async fn execute(&self, action: PowerAction) {
        if let Err(error) = self.controls.run(Operation::Power(action)).await {
            self.scheduler
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .failed(error);
        }
        self.scheduler
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .dispatch_completed();
        self.changed.send_modify(|v| *v = v.wrapping_add(1));
    }
    pub fn abandon(&self, id: Uuid) {
        self.scheduler
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .abandon_immediate(id);
    }
}
impl PowerWorker {
    pub fn start(controls: Controls) -> Self {
        let (changed, mut receiver) = watch::channel(0);
        let (dispatch, mut commands) = mpsc::channel(1);
        let handle = PowerHandle {
            scheduler: Arc::new(Mutex::new(PowerScheduler::default())),
            changed,
            controls,
            dispatch,
        };
        let worker = handle.clone();
        let task = tokio::spawn(async move {
            loop {
                let pending = worker.state().pending;
                let wait = async {
                    if let Some(pending) = pending {
                        let delay =
                            (pending.due_at - time::OffsetDateTime::now_utc()).unsigned_abs();
                        if pending.due_at > time::OffsetDateTime::now_utc() {
                            tokio::time::sleep(delay).await;
                        }
                        return Some(pending.id);
                    } else {
                        std::future::pending::<()>().await;
                    }
                    None
                };
                let due = tokio::select! {
                    Some(action) = commands.recv() => {
                        worker.execute(action).await;
                        None
                    },
                    _ = receiver.changed() => None,
                    due = wait => due,
                };
                if let Some(id) = due {
                    let action = worker
                        .scheduler
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .take_due(id, time::OffsetDateTime::now_utc());
                    if let Some(action) = action {
                        worker.execute(action).await;
                    }
                }
            }
        });
        Self { handle, task }
    }
    pub async fn shutdown(self) {
        self.handle
            .scheduler
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.task.abort();
        let _ = self.task.await;
    }
}

/// Per-connection completion handoff; never accepts a remotely supplied action.
#[derive(Clone, Default)]
pub struct ResponseCompletion(pub Arc<Mutex<Option<Uuid>>>);
pub struct CompletionGuard {
    pub completion: ResponseCompletion,
    pub power: PowerHandle,
}
impl Drop for CompletionGuard {
    fn drop(&mut self) {
        if let Some(id) = self
            .completion
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            self.power.abandon(id);
        }
    }
}
