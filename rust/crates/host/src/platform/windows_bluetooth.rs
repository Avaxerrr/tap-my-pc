use super::winrt_async::{action, operation};
use std::{net::SocketAddr, sync::Arc};
use tapmypc_core::bluetooth::{ConnectionInfo, RadioStatus};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::Semaphore,
    task::JoinSet,
};
use windows::{
    Devices::{
        Bluetooth::{
            BluetoothAdapter,
            Rfcomm::{RfcommServiceId, RfcommServiceProvider},
        },
        Radios::{Radio, RadioKind, RadioState},
    },
    Foundation::{EventRegistrationToken, IAsyncOperation, TypedEventHandler},
    Networking::Sockets::{
        SocketProtectionLevel, StreamSocket, StreamSocketListener,
        StreamSocketListenerConnectionReceivedEventArgs,
    },
    Storage::Streams::{DataReader, DataWriter, InputStreamOptions},
    core::{GUID, Interface},
};
pub async fn radio_status() -> RadioStatus {
    crate::radios::bounded_read(read_radio_status(), std::time::Duration::from_secs(2)).await
}
async fn read_radio_status() -> RadioStatus {
    match radios().await {
        Ok(radios) if !radios.is_empty() => {
            let states: Vec<_> = radios.iter().filter_map(|r| r.State().ok()).collect();
            let state = if states.len() != radios.len() {
                "Unavailable"
            } else if states.iter().any(|s| *s != states[0]) {
                "Mixed"
            } else {
                match states[0] {
                    RadioState::On => "On",
                    RadioState::Off => "Off",
                    RadioState::Disabled => "Disabled",
                    _ => "Unavailable",
                }
            };
            RadioStatus {
                available: true,
                can_control: states.len() == radios.len()
                    && states
                        .iter()
                        .all(|s| matches!(*s, RadioState::On | RadioState::Off)),
                state: state.into(),
                message: None,
            }
        }
        _ => RadioStatus {
            available: false,
            can_control: false,
            state: "Unavailable".into(),
            message: Some("Bluetooth status is unavailable.".into()),
        },
    }
}
async fn radios() -> windows::core::Result<Vec<Radio>> {
    let all = operation(Radio::GetRadiosAsync()?).await?;
    let mut result = vec![];
    for i in 0..all.Size()? {
        let radio = all.GetAt(i)?;
        if radio.Kind()? == RadioKind::Bluetooth {
            result.push(radio);
        }
    }
    Ok(result)
}

pub async fn radio_ready() -> Result<bool, &'static str> {
    let radios = tokio::time::timeout(std::time::Duration::from_secs(3), radios())
        .await
        .map_err(|_| "Bluetooth radio query timed out")?
        .map_err(|_| "Bluetooth radio query failed")?;
    ready_from_states(radios.iter().map(|radio| radio.State()))
}
fn ready_from_states(
    states: impl IntoIterator<Item = windows::core::Result<RadioState>>,
) -> Result<bool, &'static str> {
    let mut unknown = false;
    for state in states {
        match state {
            Ok(RadioState::On) => return Ok(true),
            Ok(RadioState::Off | RadioState::Disabled) => {}
            _ => unknown = true,
        }
    }
    if unknown {
        Err("Bluetooth radio state unavailable")
    } else {
        Ok(false)
    }
}

pub async fn set_radio(
    enabled: bool,
    ui: &super::windows_tray::UiDispatcher,
    access: &std::sync::atomic::AtomicBool,
) -> Result<RadioStatus, String> {
    use std::sync::atomic::Ordering;
    use windows::Devices::Radios::RadioAccessStatus;
    let radios = radios()
        .await
        .map_err(|_| "Windows Bluetooth status unavailable")?;
    if radios.is_empty() {
        return Err("No Bluetooth adapter found".into());
    }
    let desired = if enabled {
        RadioState::On
    } else {
        RadioState::Off
    };
    let mut changed = vec![];
    for radio in &radios {
        let state = radio
            .State()
            .map_err(|_| "Windows Bluetooth state unavailable")?;
        if !matches!(state, RadioState::On | RadioState::Off) {
            return Err("Bluetooth is disabled or unavailable. Check Windows settings.".into());
        }
        if state != desired {
            changed.push(radio);
        }
    }
    if changed.is_empty() {
        return Ok(radio_status().await);
    }
    if !access.load(Ordering::Acquire) {
        let permission = ui.radio_access().await?;
        if permission != RadioAccessStatus::Allowed {
            return Err(
                "Windows denied Bluetooth control. Check radio permissions on the PC.".into(),
            );
        }
        access.store(true, Ordering::Release);
    }
    for radio in changed {
        let result = operation(
            radio
                .SetStateAsync(desired)
                .map_err(|_| "Bluetooth change could not start")?,
        )
        .await
        .map_err(|_| "Bluetooth change failed")?;
        if result != RadioAccessStatus::Allowed {
            access.store(false, Ordering::Release);
            return Err("Windows rejected the Bluetooth change.".into());
        }
    }
    for _ in 0..10 {
        if radios.iter().all(|r| r.State().ok() == Some(desired)) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
    Ok(radio_status().await)
}

pub struct BluetoothServer {
    pub info: ConnectionInfo,
    provider: RfcommServiceProvider,
    listener: StreamSocketListener,
    registration: EventRegistrationToken,
    task: tokio::task::JoinHandle<()>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
}
impl BluetoothServer {
    pub async fn start(
        endpoint: SocketAddr,
        service: GUID,
        diagnostics: crate::diagnostics::Diagnostics,
    ) -> Result<Self, String> {
        if !endpoint.ip().is_loopback() {
            return Err("Bluetooth forwarding must target process-owned loopback".into());
        }
        let adapter = operation(
            BluetoothAdapter::GetDefaultAsync().map_err(|_| "Bluetooth adapter unavailable")?,
        )
        .await
        .map_err(|_| "Bluetooth adapter unavailable")?;
        if !adapter
            .IsClassicSupported()
            .map_err(|_| "Classic Bluetooth unavailable")?
            || !radio_ready().await.map_err(str::to_owned)?
        {
            return Err("Turn on Bluetooth to use the secondary connection.".into());
        }
        let service_id =
            RfcommServiceId::FromUuid(service).map_err(|_| "Bluetooth service unavailable")?;
        let provider = operation(
            RfcommServiceProvider::CreateAsync(&service_id)
                .map_err(|_| "Cannot create Bluetooth service")?,
        )
        .await
        .map_err(|_| "Cannot create Bluetooth service")?;
        let listener =
            StreamSocketListener::new().map_err(|_| "Cannot create Bluetooth listener")?;
        let slots = Arc::new(Semaphore::new(4));
        let (send, mut receive) = tokio::sync::mpsc::channel(4);
        let registration = listener
            .ConnectionReceived(&TypedEventHandler::<
                StreamSocketListener,
                StreamSocketListenerConnectionReceivedEventArgs,
            >::new(move |_, args| {
                if let Some(args) = args
                    && let Ok(socket) = args.Socket()
                {
                    match slots.clone().try_acquire_owned() {
                        Ok(permit) => {
                            if let Err(error) = send.try_send((CloseSocket(socket), permit)) {
                                drop(error.into_inner());
                            }
                        }
                        Err(_) => {
                            let _ = socket.Close();
                        }
                    }
                }
                Ok(())
            }))
            .map_err(|_| "Cannot observe Bluetooth connections")?;
        let mut server = Self {
            info: ConnectionInfo::default(),
            provider,
            listener,
            registration,
            task: tokio::spawn(std::future::pending()),
            stop: None,
        };
        let binding = server
            .listener
            .BindServiceNameWithProtectionLevelAsync(
                &service_id
                    .AsString()
                    .map_err(|_| "Invalid Bluetooth service")?,
                SocketProtectionLevel::BluetoothEncryptionWithAuthentication,
            )
            .map_err(|_| "Bluetooth bind failed")?;
        action(binding)
            .await
            .map_err(|_| "Bluetooth service bind failed")?;
        server
            .provider
            .StartAdvertisingWithRadioDiscoverability(&server.listener, true)
            .map_err(|_| "Bluetooth advertising failed")?;
        let address = adapter
            .BluetoothAddress()
            .map_err(|_| "Bluetooth address unavailable")?;
        let text = format!("{address:012X}");
        let address = (0..6)
            .map(|i| text[i * 2..i * 2 + 2].to_owned())
            .collect::<Vec<_>>()
            .join(":");
        let (stop, mut stopped) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            let mut tasks = JoinSet::new();
            loop {
                tokio::select! {
                    Some((socket,permit))=receive.recv()=>{
                        diagnostics.transport("RFCOMM accepted", false);
                        let diagnostics = diagnostics.clone();
                        tasks.spawn(async move{
                            let _permit=permit;
                            match forward(socket,endpoint).await {
                                Ok(reason) => diagnostics.transport(reason, false),
                                Err(stage) => diagnostics.transport(stage, true),
                            }
                            diagnostics.transport("RFCOMM closed", false);
                        });
                    },
                    _ = &mut stopped => break,
                    Some(_)=tasks.join_next(),if !tasks.is_empty()=>{},
                }
            }
            tasks.abort_all();
            while tasks.join_next().await.is_some() {}
        });
        server.stop = Some(stop);
        server.task.abort();
        server.task = task;
        server.info = ConnectionInfo {
            available: true,
            address: Some(address),
            service_id: format!("{service:?}").to_lowercase(),
            message: None,
        };
        Ok(server)
    }
    pub fn is_finished(&self) -> bool {
        self.task.is_finished()
    }
    fn stop_accepting(&self) {
        let _ = self.provider.StopAdvertising();
        let _ = self.listener.RemoveConnectionReceived(self.registration);
        let _ = self.listener.Close();
    }
    pub async fn stop(mut self) {
        self.stop_accepting();
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if tokio::time::timeout(std::time::Duration::from_secs(5), &mut self.task)
            .await
            .is_err()
        {
            self.task.abort();
            let _ = (&mut self.task).await;
        }
    }
}
impl Drop for BluetoothServer {
    fn drop(&mut self) {
        self.stop_accepting();
        self.task.abort();
    }
}
struct CloseSocket(StreamSocket);
impl Drop for CloseSocket {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}
async fn forward(socket: CloseSocket, endpoint: SocketAddr) -> Result<&'static str, &'static str> {
    let tcp = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        TcpStream::connect(endpoint),
    )
    .await
    .map_err(|_| "Bluetooth loopback timeout")?
    .map_err(|_| "Bluetooth loopback unavailable")?;
    let (mut read, mut write) = tcp.into_split();
    let reader = DataReader::CreateDataReader(
        &socket
            .0
            .InputStream()
            .map_err(|_| "Bluetooth input unavailable")?,
    )
    .map_err(|_| "Bluetooth reader unavailable")?;
    reader
        .SetInputStreamOptions(InputStreamOptions::Partial)
        .map_err(|_| "Bluetooth reader setup failed")?;
    let writer = DataWriter::CreateDataWriter(
        &socket
            .0
            .OutputStream()
            .map_err(|_| "Bluetooth output unavailable")?,
    )
    .map_err(|_| "Bluetooth writer unavailable")?;
    let inbound = async {
        loop {
            let load: IAsyncOperation<u32> = reader
                .LoadAsync(16384)
                .map_err(|_| "Bluetooth read failed")?
                .cast()
                .map_err(|_| "Bluetooth reader operation unavailable")?;
            let count = operation(load).await.map_err(|_| "Bluetooth read failed")?;
            if count == 0 {
                break;
            }
            let mut bytes = vec![0u8; count as usize];
            reader
                .ReadBytes(&mut bytes)
                .map_err(|_| "Bluetooth read failed")?;
            write
                .write_all(&bytes)
                .await
                .map_err(|_| "Bluetooth loopback write failed")?;
        }
        Ok::<_, &'static str>("RFCOMM input ended")
    };
    let outbound = async {
        let mut bytes = [0u8; 16384];
        loop {
            let count = read
                .read(&mut bytes)
                .await
                .map_err(|_| "Bluetooth loopback read failed")?;
            if count == 0 {
                break;
            }
            writer
                .WriteBytes(&bytes[..count])
                .map_err(|_| "Bluetooth write failed")?;
            let store: IAsyncOperation<u32> = writer
                .StoreAsync()
                .map_err(|_| "Bluetooth write failed")?
                .cast()
                .map_err(|_| "Bluetooth writer operation unavailable")?;
            operation(store)
                .await
                .map_err(|_| "Bluetooth write failed")?;
        }
        Ok::<_, &'static str>("Loopback input ended")
    };
    tokio::select! {result=inbound=>result,result=outbound=>result}
}

#[cfg(test)]
mod readiness_tests {
    use super::*;
    #[test]
    fn unknown_radio_is_not_off_and_any_confirmed_on_is_usable() {
        assert!(ready_from_states([Ok(RadioState::Unknown)]).is_err());
        assert_eq!(ready_from_states([Ok(RadioState::Off)]), Ok(false));
        assert_eq!(
            ready_from_states([Ok(RadioState::Unknown), Ok(RadioState::On)]),
            Ok(true)
        );
        assert_eq!(
            ready_from_states([Ok(RadioState::Off), Ok(RadioState::On)]),
            Ok(true)
        );
        assert!(
            ready_from_states([Err(windows::core::Error::empty()), Ok(RadioState::Off)]).is_err()
        );
    }
}
