use std::sync::{Arc, Mutex};
use windows::{
    Foundation::{
        AsyncActionCompletedHandler, AsyncOperationCompletedHandler, IAsyncAction, IAsyncOperation,
    },
    core::RuntimeType,
};
pub struct Apartment(std::marker::PhantomData<*mut ()>);
impl Apartment {
    pub fn initialize(single_threaded: bool) -> windows::core::Result<Self> {
        use windows::Win32::System::WinRT::{
            RO_INIT_MULTITHREADED, RO_INIT_SINGLETHREADED, RoInitialize,
        };
        unsafe {
            RoInitialize(if single_threaded {
                RO_INIT_SINGLETHREADED
            } else {
                RO_INIT_MULTITHREADED
            })?;
        }
        Ok(Self(std::marker::PhantomData))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            windows::Win32::System::WinRT::RoUninitialize();
        }
    }
}
struct CancelOperation<T: RuntimeType + 'static>(IAsyncOperation<T>);
impl<T: RuntimeType + 'static> Drop for CancelOperation<T> {
    fn drop(&mut self) {
        let _ = self.0.Cancel();
        let _ = self.0.Close();
    }
}
struct CancelAction(IAsyncAction);
impl Drop for CancelAction {
    fn drop(&mut self) {
        let _ = self.0.Cancel();
        let _ = self.0.Close();
    }
}
pub async fn operation<T: RuntimeType + 'static>(
    operation: IAsyncOperation<T>,
) -> windows::core::Result<T> {
    let guard = CancelOperation(operation.clone());
    let (send, receive) = tokio::sync::oneshot::channel();
    let send = Arc::new(Mutex::new(Some(send)));
    operation.SetCompleted(&AsyncOperationCompletedHandler::new(move |_, _| {
        if let Some(send) = send.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = send.send(());
        }
        Ok(())
    }))?;
    let _ = receive.await;
    let result = operation.GetResults();
    drop(guard);
    result
}
pub async fn action(operation: IAsyncAction) -> windows::core::Result<()> {
    let guard = CancelAction(operation.clone());
    let (send, receive) = tokio::sync::oneshot::channel();
    let send = Arc::new(Mutex::new(Some(send)));
    operation.SetCompleted(&AsyncActionCompletedHandler::new(move |_, _| {
        if let Some(send) = send.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = send.send(());
        }
        Ok(())
    }))?;
    let _ = receive.await;
    let result = operation.GetResults();
    drop(guard);
    result
}
