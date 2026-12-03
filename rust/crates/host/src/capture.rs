//! Bounded live packets. Capture/encoder resources exist only for one authorized session.
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
use tokio::sync::Notify;

#[derive(Clone, Copy)]
pub enum Mode {
    Native,
    Simulated,
}
#[derive(Clone)]
pub struct Source {
    mode: Mode,
    slots: Arc<tokio::sync::Semaphore>,
}
impl Source {
    pub fn new(mode: Mode) -> Self {
        Self {
            mode,
            slots: Arc::new(tokio::sync::Semaphore::new(1)),
        }
    }
    pub async fn start(&self) -> Result<Capture, String> {
        let permit = self
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| "Playback capture is still stopping.")?;
        Capture::start(self.mode, permit).await
    }
}
#[derive(Default)]
struct State {
    packets: VecDeque<Vec<u8>>,
    ended: Option<Result<(), String>>,
}
#[derive(Default)]
pub struct Frames {
    state: Mutex<State>,
    changed: Notify,
}
impl Frames {
    pub fn push(&self, packet: Vec<u8>) {
        if packet.is_empty() || packet.len() > 1275 {
            return;
        }
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.ended.is_some() {
            return;
        }
        if state.packets.len() == 8 {
            state.packets.pop_front();
        }
        state.packets.push_back(packet);
        drop(state);
        self.changed.notify_one();
    }
    pub fn clear(&self) {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .packets
            .clear();
    }
    pub fn finish(&self, result: Result<(), String>) {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).ended = Some(result);
        self.changed.notify_one();
    }
    async fn next(&self) -> Result<Option<Vec<u8>>, String> {
        loop {
            let changed = self.changed.notified();
            {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(packet) = state.packets.pop_front() {
                    return Ok(Some(packet));
                }
                if let Some(result) = &state.ended {
                    return result.clone().map(|()| None);
                }
            }
            changed.await;
        }
    }
}
pub struct Capture {
    frames: Arc<Frames>,
    worker: crate::platform::windows_capture::Worker,
}
impl Capture {
    async fn start(mode: Mode, permit: tokio::sync::OwnedSemaphorePermit) -> Result<Self, String> {
        let frames = Arc::new(Frames::default());
        let (worker, ready) =
            crate::platform::windows_capture::Worker::start(frames.clone(), mode, permit)?;
        let capture = Self { frames, worker };
        match tokio::time::timeout(std::time::Duration::from_secs(3), ready).await {
            Ok(Ok(Ok(()))) => Ok(capture),
            _ => Err("Could not start PC playback capture.".into()),
        }
    }
    pub async fn next(&self) -> Result<Option<Vec<u8>>, String> {
        self.frames.next().await
    }
    pub fn stop(&self) {
        self.worker.stop();
        self.frames.clear();
    }
    pub async fn shutdown(mut self) -> Result<(), String> {
        self.worker.shutdown().await
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        self.worker.stop();
        self.frames.clear();
        self.frames.finish(Ok(()));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn bounded_packets_drop_old_audio_and_surface_worker_failure() {
        let frames = Frames::default();
        for n in 0..20 {
            frames.push(vec![n]);
        }
        frames.push(vec![0; 1276]);
        for expected in 12..20 {
            assert_eq!(frames.next().await.unwrap().unwrap(), vec![expected]);
        }
        frames.finish(Err("capture ended".into()));
        assert_eq!(frames.next().await.unwrap_err(), "capture ended");
        frames.push(vec![1]);
        assert!(frames.state.lock().unwrap().packets.is_empty());
    }
}
