use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{
                NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_NOSOUND, NIM_ADD,
                NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, w},
};
#[derive(Clone, Copy)]
pub enum Event {
    FeedbackUnavailable,
    Resume,
    Open,
    Exit,
}
struct Context {
    cancel: super::windows_countdown::Cancel,
    events: tokio::sync::mpsc::Sender<Event>,
    countdown: Option<super::windows_countdown::Window>,
    notification: Option<super::windows_countdown::Window>,
    show_feedback: bool,
}
pub struct Tray {
    window: isize,
    thread: Option<std::thread::JoinHandle<()>>,
}
const CALLBACK: u32 = WM_APP + 7;
const NOTIFY: u32 = WM_APP + 8;
const RADIO_ACCESS: u32 = WM_APP + 9;
const COUNTDOWN: u32 = WM_APP + 10;
type RadioReply = tokio::sync::oneshot::Sender<
    Result<
        windows::Foundation::IAsyncOperation<windows::Devices::Radios::RadioAccessStatus>,
        String,
    >,
>;
#[derive(Clone)]
pub struct UiDispatcher {
    window: isize,
}
impl UiDispatcher {
    pub fn countdown(&self, state: Option<super::windows_countdown::State>) {
        let pointer = Box::into_raw(Box::new(state));
        if unsafe {
            PostMessageW(
                HWND(self.window as *mut _),
                COUNTDOWN,
                WPARAM(0),
                LPARAM(pointer as isize),
            )
        }
        .is_err()
        {
            unsafe {
                drop(Box::from_raw(pointer));
            }
        }
    }
    pub async fn radio_access(
        &self,
    ) -> Result<windows::Devices::Radios::RadioAccessStatus, String> {
        let (send, receive): (RadioReply, _) = tokio::sync::oneshot::channel();
        let pointer = Box::into_raw(Box::new(send));
        if unsafe {
            PostMessageW(
                HWND(self.window as *mut _),
                RADIO_ACCESS,
                WPARAM(0),
                LPARAM(pointer as isize),
            )
        }
        .is_err()
        {
            unsafe {
                drop(Box::from_raw(pointer));
            }
            return Err("PC consent dispatcher unavailable".into());
        }
        let operation = receive
            .await
            .map_err(|_| "PC consent dispatcher stopped")??;
        super::winrt_async::operation(operation)
            .await
            .map_err(|_| "Windows radio permission request failed".into())
    }
}
struct Notification {
    title: String,
    message: String,
    phase: String,
    appearance: tapmypc_core::preferences::Appearance,
}

impl Tray {
    pub fn dispatcher(&self) -> UiDispatcher {
        UiDispatcher {
            window: self.window,
        }
    }
    pub fn notify(
        &self,
        title: &str,
        message: &str,
        phase: &str,
        appearance: tapmypc_core::preferences::Appearance,
    ) {
        let pointer = Box::into_raw(Box::new(Notification {
            title: title.into(),
            message: message.into(),
            phase: phase.into(),
            appearance,
        }));
        if unsafe {
            PostMessageW(
                HWND(self.window as *mut _),
                NOTIFY,
                WPARAM(0),
                LPARAM(pointer as isize),
            )
        }
        .is_err()
        {
            unsafe {
                drop(Box::from_raw(pointer));
            }
        }
    }
    pub fn start(
        events: tokio::sync::mpsc::Sender<Event>,
        show_feedback: bool,
        cancel: super::windows_countdown::Cancel,
    ) -> Result<Self, String> {
        let (ready, receive) = std::sync::mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("tapmypc-tray".into())
            .spawn(move || {
                let result = unsafe { run(events, show_feedback, cancel, &ready) };
                if let Err(error) = result {
                    let _ = ready.send(Err(error));
                }
            })
            .map_err(|_| "Tray thread could not start")?;
        let window = receive.recv().map_err(|_| "Tray startup failed")??;
        Ok(Self {
            window,
            thread: Some(thread),
        })
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = PostMessageW(HWND(self.window as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
unsafe fn run(
    events: tokio::sync::mpsc::Sender<Event>,
    show_feedback: bool,
    cancel: super::windows_countdown::Cancel,
    ready: &std::sync::mpsc::SyncSender<Result<isize, String>>,
) -> Result<(), String> {
    // All HWND/menu/icon work remains on this message-loop thread.
    unsafe {
        let _apartment = super::winrt_async::Apartment::initialize(true)
            .map_err(|_| "Tray UI apartment unavailable")?;
        let instance = GetModuleHandleW(None).map_err(|_| "Windows module unavailable")?;
        let name: Vec<u16> = format!("TapMyPCTray-{}", uuid::Uuid::new_v4())
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance.into(),
            lpszClassName: PCWSTR(name.as_ptr()),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err("Tray class could not register".into());
        }
        let mut context = Box::new(Context {
            cancel,
            events,
            countdown: None,
            notification: None,
            show_feedback,
        });
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            PCWSTR(name.as_ptr()),
            w!("TapMyPC background host"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            instance,
            Some((&mut *context as *mut Context).cast()),
        )
        .map_err(|_| "Tray window could not start")?;
        let icon = icon(window)?;
        if !Shell_NotifyIconW(NIM_ADD, &icon).as_bool() {
            let _ = DestroyWindow(window);
            return Err("Tray icon could not start".into());
        }
        let _ = ready.send(Ok(window.0 as isize));
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        let _ = Shell_NotifyIconW(NIM_DELETE, &icon);
        let _ = UnregisterClassW(PCWSTR(name.as_ptr()), instance);
        drop(context);
    }
    Ok(())
}
unsafe fn icon(window: HWND) -> Result<NOTIFYICONDATAW, String> {
    let mut icon = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: CALLBACK,
        hIcon: unsafe {
            LoadIconW(
                windows::Win32::Foundation::HINSTANCE(
                    GetModuleHandleW(None)
                        .map_err(|_| "Tray module unavailable")?
                        .0,
                ),
                PCWSTR(std::ptr::without_provenance(1)),
            )
        }
        .map_err(|_| "Tray icon unavailable")?,
        ..Default::default()
    };
    for (slot, value) in icon.szTip.iter_mut().zip("TapMyPC".encode_utf16()) {
        *slot = value;
    }
    Ok(icon)
}
unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        if message == WM_NCCREATE {
            let create = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(window, GWLP_USERDATA, create.lpCreateParams as isize);
        }
        let context = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut Context;
        if message == COUNTDOWN && !context.is_null() && lparam.0 != 0 {
            let state = Box::from_raw(lparam.0 as *mut Option<super::windows_countdown::State>);
            let context = &mut *context;
            if let Some(state) = state.as_ref() {
                let _ = KillTimer(window, 1);
                context.notification = None;
                let result = if let Some(countdown) = &mut context.countdown {
                    countdown.update(state)
                } else {
                    super::windows_countdown::Window::new(
                        state,
                        context.cancel.clone(),
                        context.show_feedback,
                    )
                    .map(|created| context.countdown = Some(created))
                };
                if result.is_err() {
                    context.countdown = None;
                    let _ = context.events.try_send(Event::FeedbackUnavailable);
                }
            } else {
                context.countdown = None;
            }
            return LRESULT(0);
        }
        if message == WM_POWERBROADCAST
            && matches!(
                wparam.0 as u32,
                PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND
            )
            && !context.is_null()
        {
            let _ = (*context).events.try_send(Event::Resume);
            return LRESULT(1);
        }
        if message == RADIO_ACCESS && lparam.0 != 0 {
            let reply = Box::from_raw(lparam.0 as *mut RadioReply);
            let operation = windows::Devices::Radios::Radio::RequestAccessAsync()
                .map_err(|_| "Windows radio consent could not start".into());
            let _ = reply.send(operation);
            return LRESULT(0);
        }
        if message == NOTIFY && lparam.0 != 0 {
            let notification = Box::from_raw(lparam.0 as *mut Notification);
            if !context.is_null() {
                let context = &mut *context;
                if context.countdown.is_some() {
                    return LRESULT(0);
                }
                let _ = KillTimer(window, 1);
                context.notification = None;
                let duration = if notification.phase == "Failed" {
                    7000
                } else {
                    2500
                };
                let state = super::windows_countdown::State {
                    id: uuid::Uuid::nil(),
                    action: notification.title.clone(),
                    seconds: 0,
                    appearance: notification.appearance.clone(),
                    notice: Some(super::windows_countdown::Notice {
                        message: notification.message.clone(),
                        phase: notification.phase.clone(),
                    }),
                };
                if let Ok(created) = super::windows_countdown::Window::new(
                    &state,
                    context.cancel.clone(),
                    context.show_feedback,
                ) {
                    context.notification = Some(created);
                    if SetTimer(window, 1, duration, None) != 0 {
                        return LRESULT(0);
                    }
                    context.notification = None;
                }
            }
            // A native feedback failure still has a quiet shell-notification fallback.
            let mut icon = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: window,
                uID: 1,
                uFlags: NIF_INFO,
                dwInfoFlags: NIIF_INFO | NIIF_NOSOUND,
                ..Default::default()
            };
            for (slot, value) in icon
                .szInfoTitle
                .iter_mut()
                .take(63)
                .zip(notification.title.encode_utf16())
            {
                *slot = value;
            }
            for (slot, value) in icon
                .szInfo
                .iter_mut()
                .take(255)
                .zip(notification.message.encode_utf16())
            {
                *slot = value;
            }
            let _ = Shell_NotifyIconW(NIM_MODIFY, &icon);
            return LRESULT(0);
        }
        if message == WM_TIMER && wparam.0 == 1 && !context.is_null() {
            let _ = KillTimer(window, 1);
            (*context).notification = None;
            return LRESULT(0);
        }
        if message == CALLBACK && !context.is_null() {
            if lparam.0 as u32 == WM_LBUTTONUP
                || lparam.0 as u32 == windows::Win32::UI::Shell::NIN_BALLOONUSERCLICK
            {
                let _ = (*context).events.try_send(Event::Open);
            } else if lparam.0 as u32 == WM_RBUTTONUP
                && let Ok(menu) = CreatePopupMenu()
            {
                let _ = AppendMenuW(menu, MF_STRING, 1, w!("Open TapMyPC"));
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                let _ = AppendMenuW(menu, MF_STRING, 2, w!("Exit TapMyPC"));
                let mut position = POINT::default();
                let _ = GetCursorPos(&mut position);
                let _ = SetForegroundWindow(window);
                let command = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_NONOTIFY,
                    position.x,
                    position.y,
                    0,
                    window,
                    None,
                )
                .0;
                if command == 1 {
                    let _ = (*context).events.try_send(Event::Open);
                } else if command == 2 {
                    let _ = (*context).events.try_send(Event::Exit);
                }
                let _ = DestroyMenu(menu);
                let _ = PostMessageW(window, WM_NULL, WPARAM(0), LPARAM(0));
            }
            return LRESULT(0);
        }
        // Explorer restart recreates shell icons without restarting our host.
        if message == RegisterWindowMessageW(w!("TaskbarCreated")) {
            if let Ok(icon) = icon(window) {
                let _ = Shell_NotifyIconW(NIM_ADD, &icon);
            }
            return LRESULT(0);
        }
        if message == WM_CLOSE {
            let _ = DestroyWindow(window);
            return LRESULT(0);
        }
        if message == WM_DESTROY {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        DefWindowProcW(window, message, wparam, lparam)
    }
}
