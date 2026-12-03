use tapmypc_core::audio::{AudioController, AudioError, AudioState};
use windows::Win32::{
    Media::Audio::{
        Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia,
        eRender,
    },
    System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    },
};

pub struct WindowsAudio;
/// Must be created and dropped on the same dedicated audio thread.
pub struct ComApartment(std::marker::PhantomData<*mut ()>);
impl ComApartment {
    pub fn initialize() -> Result<Self, AudioError> {
        // SAFETY: dedicated worker owns its apartment and balances successful init.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() }
            .map_err(|_| AudioError::Unavailable)?;
        Ok(Self(std::marker::PhantomData))
    }
}
impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn endpoint() -> Result<IAudioEndpointVolume, AudioError> {
    // SAFETY: called only inside the initialized worker apartment. Owned COM
    // wrappers release endpoint/device/enumerator; none cross the thread boundary.
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|_| AudioError::Unavailable)?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .map_err(|_| AudioError::Unavailable)?;
        device
            .Activate(CLSCTX_ALL, None)
            .map_err(|_| AudioError::Unavailable)
    }
}
impl AudioController for WindowsAudio {
    fn outputs(&mut self) -> Result<Vec<tapmypc_core::audio::AudioOutput>, AudioError> {
        super::windows_audio_outputs::list().map_err(|_| AudioError::Unavailable)
    }
    fn select_output(&mut self, id: &str) -> Result<(), AudioError> {
        super::windows_audio_outputs::select(id).map_err(|_| AudioError::Unavailable)
    }
    fn set_mute(&mut self, muted: bool) -> Result<(), AudioError> {
        unsafe { endpoint()?.SetMute(muted, std::ptr::null()) }.map_err(|_| AudioError::Unavailable)
    }
    fn read(&mut self) -> Result<AudioState, AudioError> {
        let endpoint = endpoint()?;
        unsafe {
            let volume = endpoint
                .GetMasterVolumeLevelScalar()
                .map_err(|_| AudioError::Unavailable)?;
            let muted = endpoint
                .GetMute()
                .map_err(|_| AudioError::Unavailable)?
                .as_bool();
            Ok(AudioState {
                volume: (volume * 100.0).round_ties_even() as i32,
                muted,
            })
        }
    }
    fn set_volume(&mut self, percent: i32) -> Result<(), AudioError> {
        if !(0..=100).contains(&percent) {
            return Err(AudioError::InvalidVolume);
        }
        unsafe { endpoint()?.SetMasterVolumeLevelScalar(percent as f32 / 100.0, std::ptr::null()) }
            .map_err(|_| AudioError::Unavailable)
    }
}
