//! Event-driven render-loopback capture; never opens a microphone.
use crate::capture::{Frames, Mode};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
        Media::Audio::*,
        System::{
            Com::{CLSCTX_ALL, CoCreateInstance},
            Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject},
        },
        UI::Shell::PropertiesSystem::PROPERTYKEY,
    },
    core::{PCWSTR, implement},
};
type Ready = tokio::sync::oneshot::Sender<Result<(), String>>;
struct Event(isize);
impl Event {
    fn new(manual: bool) -> Result<Self, String> {
        unsafe { CreateEventW(None, manual, false, PCWSTR::null()) }
            .map(|h| Self(h.0 as isize))
            .map_err(|_| "Audio event unavailable".into())
    }
    fn raw(&self) -> HANDLE {
        HANDLE(self.0 as *mut _)
    }
    fn signal(&self) {
        unsafe {
            let _ = SetEvent(self.raw());
        }
    }
}
impl Drop for Event {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.raw());
        }
    }
}
struct Stop {
    event: Event,
    canceled: AtomicBool,
}
impl Stop {
    fn stop(&self) {
        self.canceled.store(true, Ordering::Release);
        self.event.signal();
    }
    fn canceled(&self) -> bool {
        self.canceled.load(Ordering::Acquire)
    }
}
pub struct Worker {
    stop: Arc<Stop>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Worker {
    /// Isolated diagnostic only: shared-mode zero samples, no volume/mute/device changes.
    pub fn silence_fixture()
    -> Result<(Self, tokio::sync::oneshot::Receiver<Result<(), String>>), String> {
        let stop = Arc::new(Stop {
            event: Event::new(true)?,
            canceled: AtomicBool::new(false),
        });
        let stopping = stop.clone();
        let (ready, receiver) = tokio::sync::oneshot::channel();
        let thread = std::thread::Builder::new()
            .name("tapmypc-silent-fixture".into())
            .spawn(move || {
                let mut ready = Some(ready);
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    render_silence(&stopping, &mut ready)
                }))
                .unwrap_or_else(|_| Err("Silent playback fixture failed".into()));
                if let Some(ready) = ready {
                    let _ = ready.send(result);
                }
            })
            .map_err(|_| "Silent playback fixture unavailable".to_owned())?;
        Ok((
            Self {
                stop,
                thread: Some(thread),
            },
            receiver,
        ))
    }
    pub fn start(
        frames: Arc<Frames>,
        mode: Mode,
        permit: tokio::sync::OwnedSemaphorePermit,
    ) -> Result<(Self, tokio::sync::oneshot::Receiver<Result<(), String>>), String> {
        let stop = Arc::new(Stop {
            event: Event::new(true)?,
            canceled: AtomicBool::new(false),
        });
        let stopping = stop.clone();
        let (ready, receiver) = tokio::sync::oneshot::channel();
        let thread = std::thread::Builder::new()
            .name("tapmypc-playback".into())
            .spawn(move || {
                let _permit = permit;
                let mut ready = Some(ready);
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    record(&frames, &stopping, mode, &mut ready)
                }))
                .unwrap_or_else(|_| Err("Playback worker failed".into()));
                if let Some(ready) = ready {
                    let _ = ready.send(result.clone());
                }
                frames.finish(result);
            })
            .map_err(|_| "Capture worker unavailable".to_owned())?;
        Ok((
            Self {
                stop,
                thread: Some(thread),
            },
            receiver,
        ))
    }
    pub fn stop(&self) {
        self.stop.stop();
    }
    pub async fn shutdown(&mut self) -> Result<(), String> {
        self.stop();
        if let Some(thread) = self.thread.take() {
            match tokio::time::timeout(
                std::time::Duration::from_secs(2),
                tokio::task::spawn_blocking(move || thread.join()),
            )
            .await
            {
                Ok(Ok(Ok(()))) => {}
                _ => return Err("Playback worker did not stop cleanly.".into()),
            }
        }
        Ok(())
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop();
    }
}
fn encoder() -> Result<opus::Encoder, String> {
    let mut encoder = opus::Encoder::new(48000, opus::Channels::Stereo, opus::Application::Audio)
        .map_err(|_| "Opus encoder unavailable")?;
    encoder
        .set_bitrate(opus::Bitrate::Bits(96000))
        .map_err(|_| "Opus bitrate unavailable")?;
    encoder
        .set_complexity(4)
        .map_err(|_| "Opus complexity unavailable")?;
    Ok(encoder)
}
struct Encoder {
    codec: opus::Encoder,
    input: [i16; 1920],
    buffered: usize,
    output: [u8; 1275],
}
impl Encoder {
    fn append(
        &mut self,
        samples: Option<&[i16]>,
        count: usize,
        frames: &Frames,
    ) -> Result<(), String> {
        let mut offset = 0;
        while offset < count {
            let length = (1920 - self.buffered).min(count - offset);
            let target = &mut self.input[self.buffered..self.buffered + length];
            if let Some(samples) = samples {
                target.copy_from_slice(&samples[offset..offset + length]);
            } else {
                target.fill(0);
            }
            self.buffered += length;
            offset += length;
            if self.buffered == 1920 {
                let size = self
                    .codec
                    .encode(&self.input, &mut self.output)
                    .map_err(|_| "Opus encoding failed")?;
                frames.push(self.output[..size].to_vec());
                self.buffered = 0;
            }
        }
        Ok(())
    }
}
#[implement(IMMNotificationClient)]
struct Notifications {
    changed: Arc<Event>,
}
#[allow(non_snake_case)]
impl IMMNotificationClient_Impl for Notifications_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        self.changed.signal();
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        self.changed.signal();
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        self.changed.signal();
        Ok(())
    }
    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        if flow == eRender && role == eMultimedia {
            self.changed.signal();
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}
struct Subscription {
    enumerator: IMMDeviceEnumerator,
    callback: IMMNotificationClient,
}
impl Drop for Subscription {
    fn drop(&mut self) {
        unsafe {
            let _ = self
                .enumerator
                .UnregisterEndpointNotificationCallback(&self.callback);
        }
    }
}
struct AudioStream {
    client: IAudioClient,
    capture: Option<IAudioCaptureClient>,
    event: Event,
    buffer_frames: u32,
}
fn render_silence(stop: &Stop, ready: &mut Option<Ready>) -> Result<(), String> {
    let _com =
        super::windows_audio::ComApartment::initialize().map_err(|_| "Render COM unavailable")?;
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|_| "Render devices unavailable")?;
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) }
        .map_err(|_| "Default render endpoint unavailable")?;
    let client = unsafe { device.Activate::<IAudioClient>(CLSCTX_ALL, None) }
        .map_err(|_| "Render endpoint unavailable")?;
    let mut stream = AudioStream {
        client,
        capture: None,
        event: Event::new(false)?,
        buffer_frames: 0,
    };
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 2,
        nSamplesPerSec: 48000,
        nAvgBytesPerSec: 192000,
        nBlockAlign: 4,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    unsafe {
        stream
            .client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                    | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                    | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                400000,
                0,
                &format,
                None,
            )
            .map_err(|_| "Silent render format unavailable")?;
        stream
            .client
            .SetEventHandle(stream.event.raw())
            .map_err(|_| "Silent render event unavailable")?;
        stream.buffer_frames = stream
            .client
            .GetBufferSize()
            .map_err(|_| "Silent render buffer unavailable")?;
    }
    if stream.buffer_frames == 0 || stream.buffer_frames > 96000 {
        return Err("Silent render buffer exceeds bound".into());
    }
    let render: IAudioRenderClient =
        unsafe { stream.client.GetService() }.map_err(|_| "Silent render service unavailable")?;
    fill_silence(&render, stream.buffer_frames)?;
    unsafe { stream.client.Start() }.map_err(|_| "Silent playback could not start")?;
    if let Some(ready) = ready.take() {
        let _ = ready.send(Ok(()));
    }
    while !stop.canceled() {
        let signaled = unsafe {
            WaitForMultipleObjects(&[stop.event.raw(), stream.event.raw()], false, u32::MAX)
        };
        if signaled == WAIT_OBJECT_0 {
            break;
        }
        if signaled.0 != WAIT_OBJECT_0.0 + 1 {
            return Err("Silent render wait failed".into());
        }
        let padding = unsafe { stream.client.GetCurrentPadding() }
            .map_err(|_| "Silent render padding unavailable")?;
        let available = stream
            .buffer_frames
            .checked_sub(padding)
            .ok_or("Invalid silent render padding")?;
        if available > 0 {
            fill_silence(&render, available)?;
        }
    }
    // Stop the audio client before releasing its render service and event.
    unsafe {
        let _ = stream.client.Stop();
    }
    drop(render);
    Ok(())
}
fn fill_silence(render: &IAudioRenderClient, frames: u32) -> Result<(), String> {
    let data =
        unsafe { render.GetBuffer(frames) }.map_err(|_| "Silent render write unavailable")?;
    if data.is_null() {
        unsafe {
            let _ = render.ReleaseBuffer(frames, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32);
        }
        return Err("Silent render buffer missing".into());
    }
    // Explicit zero PCM keeps the playback clock active without producing sound.
    unsafe {
        std::ptr::write_bytes(data, 0, frames as usize * 4);
        render.ReleaseBuffer(frames, 0)
    }
    .map_err(|_| "Silent render write failed".into())
}
impl AudioStream {
    fn open(device: IMMDevice) -> Result<Self, String> {
        let client = unsafe { device.Activate::<IAudioClient>(CLSCTX_ALL, None) }
            .map_err(|_| "Playback endpoint unavailable")?;
        let mut stream = Self {
            client,
            capture: None,
            event: Event::new(false)?,
            buffer_frames: 0,
        };
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 2,
            nSamplesPerSec: 48000,
            nAvgBytesPerSec: 192000,
            nBlockAlign: 4,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        unsafe {
            stream
                .client
                .Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_LOOPBACK
                        | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                        | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                        | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                    400000,
                    0,
                    &format,
                    None,
                )
                .map_err(|_| "Playback loopback format unavailable")?;
            stream
                .client
                .SetEventHandle(stream.event.raw())
                .map_err(|_| "Playback event unavailable")?;
            stream.buffer_frames = stream
                .client
                .GetBufferSize()
                .map_err(|_| "Playback buffer unavailable")?;
            if stream.buffer_frames == 0 || stream.buffer_frames > 96000 {
                return Err("Playback buffer exceeds bounds".into());
            }
            stream.capture = Some(
                stream
                    .client
                    .GetService()
                    .map_err(|_| "Playback capture unavailable")?,
            );
            stream
                .client
                .Start()
                .map_err(|_| "Playback capture could not start")?;
        }
        Ok(stream)
    }
}
impl Drop for AudioStream {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}
struct Packet<'a> {
    capture: &'a IAudioCaptureClient,
    frames: u32,
}
impl Drop for Packet<'_> {
    fn drop(&mut self) {
        unsafe {
            let _ = self.capture.ReleaseBuffer(self.frames);
        }
    }
}
fn record(
    frames: &Frames,
    stop: &Stop,
    mode: Mode,
    ready: &mut Option<Ready>,
) -> Result<(), String> {
    let _com =
        super::windows_audio::ComApartment::initialize().map_err(|_| "Audio COM unavailable")?;
    let mut encoder = Encoder {
        codec: encoder()?,
        input: [0; 1920],
        buffered: 0,
        output: [0; 1275],
    };
    if matches!(mode, Mode::Simulated) {
        if let Some(ready) = ready.take() {
            let _ = ready.send(Ok(()));
        }
        while !stop.canceled() {
            encoder.append(None, 1920, frames)?;
            if unsafe { WaitForSingleObject(stop.event.raw(), 20) } == WAIT_OBJECT_0 {
                break;
            }
        }
        return Ok(());
    }
    let changed = Arc::new(Event::new(false)?);
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|_| "Playback devices unavailable")?;
    let callback: IMMNotificationClient = Notifications {
        changed: changed.clone(),
    }
    .into();
    unsafe { enumerator.RegisterEndpointNotificationCallback(&callback) }
        .map_err(|_| "Playback notifications unavailable")?;
    let subscription = Subscription {
        enumerator,
        callback,
    };
    while !stop.canceled() {
        let device = match unsafe {
            subscription
                .enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
        } {
            Ok(device) => device,
            Err(_) => {
                match unsafe {
                    WaitForMultipleObjects(&[stop.event.raw(), changed.raw()], false, 2000)
                } {
                    value if value == WAIT_OBJECT_0 => return Ok(()),
                    value if value.0 == WAIT_OBJECT_0.0 + 1 => continue,
                    _ => return Err("Default playback endpoint unavailable".into()),
                }
            }
        };
        let stream = AudioStream::open(device)?;
        frames.clear();
        encoder.buffered = 0;
        if let Some(ready) = ready.take() {
            let _ = ready.send(Ok(()));
        }
        'endpoint: loop {
            let signaled = unsafe {
                WaitForMultipleObjects(
                    &[stop.event.raw(), changed.raw(), stream.event.raw()],
                    false,
                    u32::MAX,
                )
            };
            if signaled == WAIT_OBJECT_0 {
                return Ok(());
            }
            if signaled.0 == WAIT_OBJECT_0.0 + 1 {
                break 'endpoint;
            }
            if signaled.0 != WAIT_OBJECT_0.0 + 2 {
                return Err("Playback wait failed".into());
            }
            let capture = stream.capture.as_ref().unwrap();
            while !stop.canceled()
                && unsafe { capture.GetNextPacketSize() }
                    .map_err(|_| "Playback endpoint disconnected")?
                    > 0
            {
                let (mut data, mut count, mut flags) = (std::ptr::null_mut(), 0, 0);
                unsafe { capture.GetBuffer(&mut data, &mut count, &mut flags, None, None) }
                    .map_err(|_| "Playback read failed")?;
                let _packet = Packet {
                    capture,
                    frames: count,
                };
                if count > stream.buffer_frames {
                    return Err("Playback packet exceeds buffer".into());
                }
                if flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32 != 0 {
                    encoder.buffered = 0;
                }
                let count = count as usize * 2;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    encoder.append(None, count, frames)?;
                } else if count > 0 {
                    if data.is_null() {
                        return Err("Playback packet missing".into());
                    }
                    let samples = unsafe { std::slice::from_raw_parts(data.cast::<i16>(), count) };
                    encoder.append(Some(samples), count, frames)?;
                }
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opus_packets_decode_as_48khz_stereo_twenty_milliseconds() {
        let mut encoder = encoder().unwrap();
        let mut packet = [0; 1275];
        let size = encoder.encode(&[0; 1920], &mut packet).unwrap();
        assert!((1..=1275).contains(&size));
        let mut decoder = opus::Decoder::new(48000, opus::Channels::Stereo).unwrap();
        assert_eq!(
            decoder
                .decode(&packet[..size], &mut [0; 1920], false)
                .unwrap(),
            960
        );
    }
}
