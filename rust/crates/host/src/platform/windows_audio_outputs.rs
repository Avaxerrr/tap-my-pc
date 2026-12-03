use tapmypc_core::audio::AudioOutput;
use windows::core::IUnknown_Vtbl;
use windows::{
    Win32::{
        Media::Audio::{
            DEVICE_STATE_ACTIVE, IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender,
        },
        System::Com::{
            CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ,
            StructuredStorage::PropVariantToStringAlloc,
        },
        UI::Shell::PropertiesSystem::PROPERTYKEY,
    },
    core::{GUID, HRESULT, IUnknown, PCWSTR, PWSTR},
};

unsafe fn take_string(value: PWSTR) -> windows::core::Result<String> {
    let result = unsafe { value.to_string() }.map_err(|_| windows::core::Error::from_win32());
    unsafe {
        CoTaskMemFree(Some(value.0.cast()));
    }
    result
}
pub fn list() -> windows::core::Result<Vec<AudioOutput>> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let current = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .and_then(|device| take_string(device.GetId()?))
            .ok();
        let collection = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut result = vec![];
        for i in 0..collection.GetCount()? {
            let device = collection.Item(i)?;
            let id = take_string(device.GetId()?)?;
            let properties = device.OpenPropertyStore(STGM_READ)?;
            let name = properties.GetValue(&PROPERTYKEY {
                fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
                pid: 14,
            })?;
            // PROPVARIANT has an owning Drop in windows-core; allocated string has
            // separate CoTaskMem ownership and is freed by take_string.
            let name = take_string(PropVariantToStringAlloc(&name)?)?;
            let is_default = current.as_deref() == Some(&id);
            result.push(AudioOutput {
                id,
                name,
                is_default,
            });
        }
        Ok(result)
    }
}

// Windows' undocumented PolicyConfig ABI is isolated here, as in the existing
// adapter. Only set_default_endpoint is invoked; preceding slots preserve its ABI.
#[windows::core::interface("F8679F50-850A-41CF-9C72-430F290290C8")]
unsafe trait PolicyConfig: IUnknown {
    fn get_mix_format(&self) -> HRESULT;
    fn get_device_format(&self) -> HRESULT;
    fn reset_device_format(&self) -> HRESULT;
    fn set_device_format(&self) -> HRESULT;
    fn get_processing_period(&self) -> HRESULT;
    fn set_processing_period(&self) -> HRESULT;
    fn get_share_mode(&self) -> HRESULT;
    fn set_share_mode(&self) -> HRESULT;
    fn get_property_value(&self) -> HRESULT;
    fn set_property_value(&self) -> HRESULT;
    fn set_default_endpoint(&self, id: PCWSTR, role: i32) -> HRESULT;
}
pub fn select(id: &str) -> windows::core::Result<()> {
    let id: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let policy: PolicyConfig = CoCreateInstance(
            &GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9),
            None,
            CLSCTX_ALL,
        )?;
        for role in 0..3 {
            policy
                .set_default_endpoint(PCWSTR(id.as_ptr()), role)
                .ok()?;
        }
    }
    Ok(())
}
