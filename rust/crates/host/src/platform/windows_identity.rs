pub fn legacy_running() -> bool {
    use windows::{
        Win32::{
            Foundation::CloseHandle,
            System::Threading::{OpenMutexW, SYNCHRONIZATION_ACCESS_RIGHTS},
        },
        core::w,
    };
    match unsafe {
        OpenMutexW(
            SYNCHRONIZATION_ACCESS_RIGHTS(0x00100000),
            false,
            w!("Local\\PCRemote.Desktop"),
        )
    } {
        Ok(handle) => {
            unsafe {
                let _ = CloseHandle(handle);
            }
            true
        }
        Err(error) => error.code() != windows::Win32::Foundation::ERROR_FILE_NOT_FOUND.to_hresult(),
    }
}
