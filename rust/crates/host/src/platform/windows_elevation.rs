//! A short-lived Windows helper, launched only by an explicit local settings action.
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::Threading::{GetExitCodeProcess, GetProcessId, WaitForSingleObject},
        UI::{
            Shell::{FOLDERID_System, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
            WindowsAndMessaging::SW_HIDE,
        },
    },
    core::{PCWSTR, w},
};
pub struct Process(HANDLE);
// Owned kernel process handles support cross-thread wait/query/close.
unsafe impl Send for Process {}
unsafe impl Sync for Process {}
impl Process {
    pub fn launch(encoded_command: &str) -> Result<Option<Self>, String> {
        let _apartment = super::winrt_async::Apartment::initialize(true)
            .map_err(|_| "Windows setup apartment unavailable")?;
        let shell = super::windows_paths::known(&FOLDERID_System)?
            .join(r"WindowsPowerShell\v1.0\powershell.exe");
        let shell = super::windows_paths::wide(&shell);
        // Only internally generated Base64 is accepted; never interpolate user values here.
        if encoded_command.len() > 30000
            || !encoded_command
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b))
        {
            return Err("Invalid setup command encoding".into());
        }
        let parameters: Vec<_> = format!("-NoProfile -EncodedCommand {encoded_command}")
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let mut execute = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(shell.as_ptr()),
            lpParameters: PCWSTR(parameters.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        match unsafe { ShellExecuteExW(&mut execute) } {
            Ok(()) if !execute.hProcess.is_invalid() => Ok(Some(Self(execute.hProcess))),
            Ok(()) => Err("Windows returned no setup process".into()),
            Err(error) if error.code() == windows::core::HRESULT::from_win32(ERROR_CANCELLED.0) => {
                Ok(None)
            }
            Err(_) => Err("Windows could not start elevated setup".into()),
        }
    }
    pub fn id(&self) -> u32 {
        unsafe { GetProcessId(self.0) }
    }
    pub fn exit_code(&self) -> Result<Option<u32>, String> {
        match unsafe { WaitForSingleObject(self.0, 0) } {
            WAIT_OBJECT_0 => {
                let mut code = 0;
                unsafe { GetExitCodeProcess(self.0, &mut code) }
                    .map_err(|_| "Setup exit code unavailable")?;
                Ok(Some(code))
            }
            WAIT_TIMEOUT => Ok(None),
            _ => Err("Setup process wait failed".into()),
        }
    }
    pub async fn wait(&self) -> Result<u32, String> {
        loop {
            if let Some(code) = self.exit_code()? {
                return Ok(code);
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
