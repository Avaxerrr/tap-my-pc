//! Own only the settings renderer. Its lifetime cannot orphan a GUI after host exit.
use std::{ffi::OsString, os::windows::ffi::OsStrExt, path::PathBuf};
use windows::{
    Win32::{
        Foundation::{BOOL, CloseHandle, HANDLE, HWND, LPARAM, WAIT_TIMEOUT},
        System::{JobObjects::*, Threading::*},
        UI::WindowsAndMessaging::*,
    },
    core::{PCWSTR, PWSTR},
};
struct Handle(HANDLE);
// These are kernel process/thread/job handles, all valid across threads. Ownership
// remains unique; the launcher is serialized behind a mutex.
unsafe impl Send for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
pub struct Launcher {
    job: Handle,
    child: Option<(Handle, u32)>,
    pipe: String,
    fixture_directory: Option<PathBuf>,
}
impl Launcher {
    pub fn new(pipe: String, fixture_directory: Option<PathBuf>) -> Result<Self, String> {
        let job = Handle(
            unsafe { CreateJobObjectW(None, PCWSTR::null()) }
                .map_err(|_| "Settings process ownership unavailable")?,
        );
        let limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
            BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION {
                // Future external apps opened by the GUI must remain outside this job.
                LimitFlags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                    | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&limits) as u32,
            )
        }
        .map_err(|_| "Settings ownership policy unavailable")?;
        Ok(Self {
            job,
            child: None,
            pipe,
            fixture_directory,
        })
    }
    pub fn open(&mut self) -> Result<(), String> {
        if let Some((process, pid)) = &self.child
            && unsafe { WaitForSingleObject(process.0, 0) } == WAIT_TIMEOUT
        {
            let mut existing = Existing {
                process: process.0,
                pid: *pid,
            };
            unsafe {
                let _ = EnumWindows(
                    Some(restore),
                    LPARAM((&mut existing as *mut Existing) as isize),
                );
            }
            return Ok(());
        }
        self.child = None;
        let executable = std::env::current_exe()
            .map_err(|_| "Settings path unavailable")?
            .with_file_name("tapmypc-desktop.exe");
        let mut arguments: Vec<OsString> = vec![
            executable.as_os_str().into(),
            "--connect".into(),
            self.pipe.clone().into(),
        ];
        if let Some(directory) = &self.fixture_directory {
            arguments.push("--owned-test".into());
            arguments.push(
                directory
                    .join(format!("owned-dashboard-{}.json", uuid::Uuid::new_v4()))
                    .into_os_string(),
            );
        }
        let mut line = OsString::new();
        for argument in arguments {
            // These are internal paths/pipe names. Windows filenames cannot contain quotes;
            // none of these arguments end in a backslash or come from remote clients.
            if argument.encode_wide().any(|c| c == 0 || c == 34) {
                return Err("Invalid internal settings argument".into());
            }
            line.push("\"");
            line.push(argument);
            line.push("\" ");
        }
        let mut line: Vec<_> = line.encode_wide().chain(Some(0)).collect();
        let executable: Vec<_> = executable
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect();
        let mut size = 0;
        unsafe {
            let _ = InitializeProcThreadAttributeList(
                LPPROC_THREAD_ATTRIBUTE_LIST::default(),
                1,
                0,
                &mut size,
            );
        }
        if size == 0 || size > 16384 {
            return Err("Invalid settings process attribute size".into());
        }
        let mut buffer = vec![0usize; size.div_ceil(std::mem::size_of::<usize>())];
        let attributes = LPPROC_THREAD_ATTRIBUTE_LIST(buffer.as_mut_ptr().cast());
        unsafe { InitializeProcThreadAttributeList(attributes, 1, 0, &mut size) }
            .map_err(|_| "Cannot initialize settings process attributes")?;
        let _attributes = Attributes(attributes);
        unsafe {
            UpdateProcThreadAttribute(
                attributes,
                0,
                PROC_THREAD_ATTRIBUTE_JOB_LIST as usize,
                Some((&self.job.0 as *const HANDLE).cast()),
                std::mem::size_of::<HANDLE>(),
                None,
                None,
            )
        }
        .map_err(|_| "Cannot bind settings process ownership")?;
        let startup = STARTUPINFOEXW {
            StartupInfo: STARTUPINFOW {
                cb: std::mem::size_of::<STARTUPINFOEXW>() as u32,
                ..Default::default()
            },
            lpAttributeList: attributes,
        };
        let mut information = PROCESS_INFORMATION::default();
        // Atomic job assignment closes the parent-crash gap between creation and
        // AssignProcessToJobObject. The child never runs outside its owned job.
        unsafe {
            CreateProcessW(
                PCWSTR(executable.as_ptr()),
                PWSTR(line.as_mut_ptr()),
                None,
                None,
                false,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW,
                None,
                PCWSTR::null(),
                &startup.StartupInfo,
                &mut information,
            )
        }
        .map_err(|_| "Settings executable could not start; repair the complete installation")?;
        let process = Handle(information.hProcess);
        let thread = Handle(information.hThread);
        drop(thread);
        self.child = Some((process, information.dwProcessId));
        Ok(())
    }
}
struct Existing {
    process: HANDLE,
    pid: u32,
}
unsafe extern "system" fn restore(window: HWND, parameter: LPARAM) -> BOOL {
    unsafe {
        let existing = &*(parameter.0 as *const Existing);
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        if pid == existing.pid
            && WaitForSingleObject(existing.process, 0) == WAIT_TIMEOUT
            && IsWindowVisible(window).as_bool()
        {
            if IsIconic(window).as_bool() {
                let _ = ShowWindowAsync(window, SW_RESTORE);
            }
            let _ = SetForegroundWindow(window);
        }
        true.into()
    }
}
struct Attributes(LPPROC_THREAD_ATTRIBUTE_LIST);
impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe {
            DeleteProcThreadAttributeList(self.0);
        }
    }
}
pub async fn open(launcher: std::sync::Arc<std::sync::Mutex<Launcher>>) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        launcher
            .lock()
            .map_err(|_| "Settings launcher unavailable")?
            .open()
    })
    .await
    .map_err(|_| "Settings launcher failed")?
}
