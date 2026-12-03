use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::HANDLE,
        System::Com::CoTaskMemFree,
        UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath},
    },
    core::GUID,
};
pub fn known(id: &GUID) -> Result<PathBuf, String> {
    let path = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, HANDLE::default()) }
        .map_err(|_| "Windows folder location unavailable")?;
    let result = PathBuf::from(OsString::from_wide(unsafe { path.as_wide() }));
    unsafe {
        CoTaskMemFree(Some(path.0.cast()));
    }
    Ok(result)
}
pub fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}
