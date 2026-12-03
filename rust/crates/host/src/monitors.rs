use std::sync::{Arc, Mutex};
use tapmypc_core::{
    activity::ActivityFeed,
    audio::AudioNotice,
    monitors::{Change, MonitorController, MonitorError, MonitorStatus},
};

#[derive(Clone)]
pub struct MonitorHandle {
    controller: Arc<Mutex<crate::platform::windows_monitors::WindowsMonitors>>,
    gate: Arc<tokio::sync::Semaphore>,
    activity: ActivityFeed,
}
impl MonitorHandle {
    pub fn new(activity: ActivityFeed) -> Self {
        Self {
            controller: Default::default(),
            gate: Arc::new(tokio::sync::Semaphore::new(1)),
            activity,
        }
    }
    async fn native<T: Send + 'static>(
        &self,
        run: impl FnOnce(
            &mut crate::platform::windows_monitors::WindowsMonitors,
        ) -> Result<T, MonitorError>
        + Send
        + 'static,
    ) -> Result<T, MonitorError> {
        let permit = self
            .gate
            .clone()
            .try_acquire_owned()
            .map_err(|_| MonitorError::Busy)?;
        let controller = self.controller.clone();
        let task = tokio::task::spawn_blocking(move || {
            // A canceled running operation retains the permit until native I/O returns.
            let _permit = permit;
            let _com = crate::platform::windows_audio::ComApartment::initialize()
                .map_err(|_| MonitorError::Unavailable)?;
            let mut controller = controller.lock().map_err(|_| MonitorError::Unavailable)?;
            run(&mut controller)
        });
        finish_native(task).await
    }
    pub async fn list(&self) -> Result<Vec<MonitorStatus>, MonitorError> {
        self.native(|c| c.list()).await
    }
    pub async fn change(&self, id: String, change: Change) -> Result<AudioNotice, MonitorError> {
        let activity = self.activity.clone();
        self.native(move |c| {
            tapmypc_core::monitors::change(c, &activity, &id, change, crate::clock::now_text)
        })
        .await
    }
}
struct NativeTask<T>(tokio::task::JoinHandle<T>);
impl<T> Drop for NativeTask<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn finish_native<T>(
    handle: tokio::task::JoinHandle<Result<T, MonitorError>>,
) -> Result<T, MonitorError> {
    let mut task = NativeTask(handle);
    tokio::time::timeout(std::time::Duration::from_secs(3), &mut task.0)
        .await
        .map_err(|_| MonitorError::TimedOut)?
        .map_err(|_| MonitorError::Unavailable)?
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn timed_out_native_monitor_keeps_its_permit_until_the_call_finishes() {
        let gate = Arc::new(tokio::sync::Semaphore::new(1));
        let permit = gate.clone().try_acquire_owned().unwrap();
        let (release, wait) = std::sync::mpsc::channel();
        let (started, ready) = tokio::sync::oneshot::channel();
        let (finished, done) = tokio::sync::oneshot::channel();
        let task = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let _ = started.send(());
            let _ = wait.recv();
            drop(_permit);
            let _ = finished.send(());
            Ok::<_, MonitorError>(())
        });
        ready.await.unwrap();
        let result = finish_native(task).await;
        let busy = gate.clone().try_acquire_owned().is_err();
        release.send(()).unwrap();
        done.await.unwrap();
        assert!(matches!(result, Err(MonitorError::TimedOut)));
        assert!(
            busy,
            "timed-out in-flight native call must retain its permit"
        );
        assert!(gate.try_acquire_owned().is_ok());
    }
}
