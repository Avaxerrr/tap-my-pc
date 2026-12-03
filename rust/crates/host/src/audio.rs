use tapmypc_core::audio::{AudioCommands, AudioController, AudioError, AudioNotice, AudioState};
use tokio::sync::{mpsc, oneshot};

type Snapshot = (Option<AudioState>, Vec<AudioNotice>);
enum Request {
    Stop,
    Outputs(oneshot::Sender<Result<Vec<tapmypc_core::audio::AudioOutput>, AudioError>>),
    SelectOutput(String, oneshot::Sender<Result<AudioNotice, AudioError>>),
    Read(oneshot::Sender<Snapshot>),
    SetVolume(i32, oneshot::Sender<Result<AudioNotice, AudioError>>),
    SetMute(bool, oneshot::Sender<Result<AudioNotice, AudioError>>),
}
#[derive(Clone)]
pub struct AudioHandle {
    sender: mpsc::Sender<Request>,
}
pub struct AudioWorker {
    pub handle: AudioHandle,
    thread: std::thread::JoinHandle<()>,
}

impl AudioHandle {
    pub async fn outputs(&self) -> Result<Vec<tapmypc_core::audio::AudioOutput>, AudioError> {
        let (send, receive) = oneshot::channel();
        self.sender
            .try_send(Request::Outputs(send))
            .map_err(queue_error)?;
        await_reply(receive).await?
    }
    pub async fn select_output(&self, id: String) -> Result<AudioNotice, AudioError> {
        if id.is_empty() || id.len() > 2048 || id.contains('\0') {
            return Err(AudioError::InvalidDevice);
        }
        let (send, receive) = oneshot::channel();
        self.sender
            .try_send(Request::SelectOutput(id, send))
            .map_err(queue_error)?;
        await_reply(receive).await?
    }
    pub async fn set_mute(&self, muted: bool) -> Result<AudioNotice, AudioError> {
        let (reply, receive) = oneshot::channel();
        self.sender
            .try_send(Request::SetMute(muted, reply))
            .map_err(queue_error)?;
        await_reply(receive).await?
    }
    pub async fn read(&self) -> Result<Snapshot, AudioError> {
        let (reply, receive) = oneshot::channel();
        self.sender
            .try_send(Request::Read(reply))
            .map_err(queue_error)?;
        await_reply(receive).await
    }
    pub async fn set_volume(&self, volume: i32) -> Result<AudioNotice, AudioError> {
        if !(0..=100).contains(&volume) {
            return Err(AudioError::InvalidVolume);
        }
        let (reply, receive) = oneshot::channel();
        self.sender
            .try_send(Request::SetVolume(volume, reply))
            .map_err(queue_error)?;
        await_reply(receive).await?
    }
}

// Dropping the receiver expires queued work. An already-running COM call cannot
// be interrupted; return a bounded, explicit result without retrying it.
async fn await_reply<T>(receive: oneshot::Receiver<T>) -> Result<T, AudioError> {
    tokio::time::timeout(std::time::Duration::from_secs(2), receive)
        .await
        .map_err(|_| AudioError::TimedOut)?
        .map_err(|_| AudioError::Unavailable)
}

fn queue_error(error: mpsc::error::TrySendError<Request>) -> AudioError {
    match error {
        mpsc::error::TrySendError::Full(_) => AudioError::Busy,
        mpsc::error::TrySendError::Closed(_) => AudioError::Unavailable,
    }
}

impl AudioWorker {
    #[cfg(test)]
    pub fn start<C: AudioController + 'static, G: 'static>(
        initialize: impl FnOnce() -> Result<(G, C), AudioError> + Send + 'static,
    ) -> std::io::Result<Self> {
        Self::with_activity(initialize, tapmypc_core::activity::ActivityFeed::default())
    }
    pub fn with_activity<C: AudioController + 'static, G: 'static>(
        initialize: impl FnOnce() -> Result<(G, C), AudioError> + Send + 'static,
        activity: tapmypc_core::activity::ActivityFeed,
    ) -> std::io::Result<Self> {
        let (sender, mut receiver) = mpsc::channel(8);
        let thread = std::thread::Builder::new()
            .name("tapmypc-audio".into())
            .spawn(move || {
                let Ok((_apartment, controller)) = initialize() else {
                    return;
                };
                let mut commands = AudioCommands::with_activity(controller, activity);
                while let Some(request) = receiver.blocking_recv() {
                    match request {
                        Request::Stop => break,
                        Request::Outputs(reply) if !reply.is_closed() => {
                            let _ = reply.send(commands.outputs());
                        }
                        Request::SelectOutput(id, reply) if !reply.is_closed() => {
                            let _ = reply.send(commands.select_output(&id, crate::clock::now_text));
                        }
                        Request::Read(reply) if !reply.is_closed() => {
                            let _ = reply.send(commands.snapshot());
                        }
                        Request::SetVolume(volume, reply) if !reply.is_closed() => {
                            let result = commands.set_volume(volume, || {
                                time::OffsetDateTime::now_utc()
                                    .format(&time::format_description::well_known::Rfc3339)
                                    .expect("UTC formatting")
                            });
                            let _ = reply.send(result);
                        }
                        Request::SetMute(muted, reply) if !reply.is_closed() => {
                            let result = commands.set_mute(muted, crate::clock::now_text);
                            let _ = reply.send(result);
                        }
                        _ => {} // Disconnected requests still queued must not execute.
                    }
                }
            })?;
        Ok(Self {
            handle: AudioHandle { sender },
            thread,
        })
    }
    pub async fn shutdown(self) -> bool {
        matches!(
            tokio::time::timeout(
                std::time::Duration::from_secs(2),
                tokio::task::spawn_blocking(move || {
                    let _ = self.handle.sender.blocking_send(Request::Stop);
                    self.thread.join()
                })
            )
            .await,
            Ok(Ok(Ok(())))
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    struct Fake(Arc<AtomicUsize>);
    impl AudioController for Fake {
        fn read(&mut self) -> Result<AudioState, AudioError> {
            Ok(AudioState {
                volume: 20,
                muted: false,
            })
        }
        fn set_volume(&mut self, _: i32) -> Result<(), AudioError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
    #[tokio::test]
    async fn bounded_worker_skips_cancelled_queued_commands_and_joins() {
        let writes = Arc::new(AtomicUsize::new(0));
        let (release, wait) = std::sync::mpsc::channel();
        let counter = writes.clone();
        let worker = AudioWorker::start(move || {
            wait.recv().unwrap();
            Ok(((), Fake(counter)))
        })
        .unwrap();
        let (reply, cancelled) = oneshot::channel();
        drop(cancelled);
        worker
            .handle
            .sender
            .try_send(Request::SetVolume(10, reply))
            .unwrap();
        let (reply, received) = oneshot::channel();
        worker.handle.sender.try_send(Request::Read(reply)).unwrap();
        for _ in 0..6 {
            let (reply, _) = oneshot::channel();
            worker.handle.sender.try_send(Request::Read(reply)).unwrap();
        }
        assert_eq!(worker.handle.read().await.unwrap_err(), AudioError::Busy);
        release.send(()).unwrap();
        assert_eq!(received.await.unwrap().0.unwrap().volume, 20);
        let retained_handle = worker.handle.clone();
        assert!(worker.shutdown().await);
        assert_eq!(
            retained_handle.read().await.unwrap_err(),
            AudioError::Unavailable
        );
        assert_eq!(writes.load(Ordering::SeqCst), 0);
    }
    #[tokio::test]
    async fn stalled_audio_expires_queued_commands_without_applying_them_later() {
        let writes = Arc::new(AtomicUsize::new(0));
        let (release, wait) = std::sync::mpsc::channel();
        let counter = writes.clone();
        let worker = AudioWorker::start(move || {
            wait.recv().unwrap();
            Ok(((), Fake(counter)))
        })
        .unwrap();
        let results = tokio::join!(
            worker.handle.read(),
            worker.handle.outputs(),
            worker.handle.set_volume(30),
            worker.handle.set_mute(true),
            worker.handle.select_output("test-output".into())
        );
        // Release before assertions so a test failure cannot leave its native thread stuck.
        release.send(()).unwrap();
        assert!(worker.shutdown().await);
        assert_eq!(results.0.unwrap_err(), AudioError::TimedOut);
        assert_eq!(results.1.unwrap_err(), AudioError::TimedOut);
        assert_eq!(results.2.unwrap_err(), AudioError::TimedOut);
        assert_eq!(results.3.unwrap_err(), AudioError::TimedOut);
        assert_eq!(results.4.unwrap_err(), AudioError::TimedOut);
        assert_eq!(writes.load(Ordering::SeqCst), 0);
    }
}
