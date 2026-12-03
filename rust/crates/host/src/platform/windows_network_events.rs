//! Native notifications only signal reconciliation; callbacks never change listeners.
use std::sync::Arc;
use windows::{
    Win32::{
        Foundation::HANDLE,
        NetworkManagement::IpHelper::{
            CancelMibChangeNotify2, MIB_IPINTERFACE_ROW, MIB_NOTIFICATION_TYPE,
            NotifyIpInterfaceChange,
        },
        Networking::{NetworkListManager::*, WinSock::AF_UNSPEC},
        System::Com::{CLSCTX_ALL, CoCreateInstance, IConnectionPoint, IConnectionPointContainer},
    },
    core::{GUID, IUnknown, Interface, implement},
};
type Refresh = Arc<dyn Fn() + Send + Sync>;
fn signal(refresh: &Refresh) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| refresh()));
}
struct IpWatch {
    handle: HANDLE,
    context: Option<Box<Refresh>>,
}
unsafe extern "system" fn interface_changed(
    context: *const std::ffi::c_void,
    _: *const MIB_IPINTERFACE_ROW,
    _: MIB_NOTIFICATION_TYPE,
) {
    if !context.is_null() {
        signal(unsafe { &*context.cast::<Refresh>() });
    }
}
impl IpWatch {
    fn start(refresh: Refresh) -> windows::core::Result<Self> {
        let context = Box::new(refresh);
        let mut handle = HANDLE::default();
        unsafe {
            NotifyIpInterfaceChange(
                AF_UNSPEC,
                Some(interface_changed),
                Some((&*context as *const Refresh).cast()),
                false,
                &mut handle,
            )
        }
        .ok()?;
        Ok(Self {
            handle,
            context: Some(context),
        })
    }
}
impl Drop for IpWatch {
    fn drop(&mut self) {
        // Never cancel from the callback or while holding a resource it needs.
        // Successful cancellation waits for callbacks before their context is freed.
        if unsafe { CancelMibChangeNotify2(self.handle) }.is_err()
            && let Some(context) = self.context.take()
        {
            // A native cancellation failure must not turn a late callback into UAF.
            // Preserve this one small callback context until process termination.
            let _ = Box::leak(context);
        }
    }
}
#[implement(INetworkEvents)]
struct ProfileEvents {
    refresh: Refresh,
}
#[allow(non_snake_case)]
impl INetworkEvents_Impl for ProfileEvents_Impl {
    fn NetworkAdded(&self, _: &GUID) -> windows::core::Result<()> {
        signal(&self.refresh);
        Ok(())
    }
    fn NetworkDeleted(&self, _: &GUID) -> windows::core::Result<()> {
        signal(&self.refresh);
        Ok(())
    }
    fn NetworkConnectivityChanged(
        &self,
        _: &GUID,
        _: NLM_CONNECTIVITY,
    ) -> windows::core::Result<()> {
        signal(&self.refresh);
        Ok(())
    }
    fn NetworkPropertyChanged(
        &self,
        _: &GUID,
        _: NLM_NETWORK_PROPERTY_CHANGE,
    ) -> windows::core::Result<()> {
        signal(&self.refresh);
        Ok(())
    }
}
struct ProfileWatch {
    point: IConnectionPoint,
    cookie: u32,
}
impl ProfileWatch {
    fn start(refresh: Refresh) -> windows::core::Result<Self> {
        unsafe {
            let manager: INetworkListManager =
                CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL)?;
            let container: IConnectionPointContainer = manager.cast()?;
            let point = container.FindConnectionPoint(&INetworkEvents::IID)?;
            let sink: IUnknown = ProfileEvents { refresh }.into();
            let cookie = point.Advise(&sink)?;
            Ok(Self { point, cookie })
        }
    }
}
impl Drop for ProfileWatch {
    fn drop(&mut self) {
        unsafe {
            let _ = self.point.Unadvise(self.cookie);
        }
    }
}
/// Construct/drop on the host's COM-initialized thread. Each subscription owns its lifetime.
pub struct NetworkEvents {
    _ip: Option<IpWatch>,
    _profiles: Option<ProfileWatch>,
}
impl NetworkEvents {
    pub fn start(refresh: impl Fn() + Send + Sync + 'static) -> Self {
        let refresh: Refresh = Arc::new(refresh);
        Self {
            _ip: IpWatch::start(refresh.clone()).ok(),
            _profiles: ProfileWatch::start(refresh).ok(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    #[test]
    fn native_subscriptions_and_both_callback_paths_are_owned_and_released() {
        let _com = super::super::windows_audio::ComApartment::initialize().unwrap();
        let signals = Arc::new(AtomicUsize::new(0));
        let count = signals.clone();
        let watch = NetworkEvents::start(move || {
            count.fetch_add(1, Ordering::SeqCst);
        });
        assert!(watch._ip.is_some(), "IP change subscription failed");
        assert!(
            watch._profiles.is_some(),
            "Network profile subscription failed"
        );
        let before = signals.load(Ordering::SeqCst);
        let refresh = watch._ip.as_ref().unwrap().context.as_ref().unwrap();
        unsafe {
            interface_changed(
                (&**refresh as *const Refresh).cast(),
                std::ptr::null(),
                MIB_NOTIFICATION_TYPE(0),
            );
        }
        let refresh = refresh.as_ref().clone();
        let sink: INetworkEvents = ProfileEvents { refresh }.into();
        unsafe {
            sink.NetworkPropertyChanged(GUID::zeroed(), NLM_NETWORK_PROPERTY_CHANGE_CATEGORY_VALUE)
                .unwrap();
        }
        assert!(signals.load(Ordering::SeqCst) >= before + 2);
        drop(sink);
        drop(watch);
        // No adapter/category changes are made to trigger these synthetic callbacks.
    }
}
