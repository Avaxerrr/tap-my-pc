//! Owner-only firewall workflow. Journal before elevation; preserve ambiguous rules and interrupted operations.
use crate::{firewall::Rule, network::NetworkHandle};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tapmypc_core::{activity::ActivityFeed, networking::Profile};
#[derive(Clone, Copy)]
pub enum Operation {
    Check,
    Allow,
    Cleanup,
}
#[derive(Clone)]
pub struct Controller(Arc<Inner>);
struct Inner {
    directory: Option<PathBuf>,
    network: NetworkHandle,
    activity: ActivityFeed,
    session: String,
    state: Mutex<State>,
}
#[derive(Default)]
struct State {
    running: bool,
    stopping: bool,
    report: serde_json::Value,
    error: Option<String>,
}
impl Controller {
    pub fn new(directory: Option<PathBuf>, network: NetworkHandle, activity: ActivityFeed) -> Self {
        Self(Arc::new(Inner {
            directory,
            network,
            activity,
            session: uuid::Uuid::new_v4().simple().to_string(),
            state: Mutex::new(State::default()),
        }))
    }
    pub fn running(&self) -> bool {
        self.0
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .running
    }
    pub fn stop(&self) {
        self.0
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .stopping = true;
    }
    fn available(&self) -> bool {
        self.0.directory.is_some()
            && std::env::current_exe()
                .ok()
                .and_then(|p| p.file_name().map(|n| n.eq_ignore_ascii_case("TapMyPC.exe")))
                .unwrap_or(false)
    }
    pub fn snapshot(&self) -> serde_json::Value {
        let state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
        serde_json::json!({"available":self.available(),"running":state.running,"report":state.report,"error":state.error})
    }
    pub fn begin(&self, operation: Operation) -> Result<(), String> {
        let mut state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
        if !self.available() || state.stopping {
            return Err("Managed firewall changes require the published TapMyPC host".into());
        }
        if state.running {
            return Err("Another firewall operation is running".into());
        }
        state.running = true;
        state.error = None;
        drop(state);
        let controller = self.clone();
        tokio::spawn(async move {
            let result = controller.execute(operation).await;
            let mut state = controller.0.state.lock().unwrap_or_else(|e| e.into_inner());
            state.running = false;
            match result {
                Ok(report) => state.report = report,
                Err(error) => {
                    state.error = Some(error);
                    state.report = serde_json::Value::Null;
                }
            }
            let succeeded = state.error.is_none();
            drop(state);
            if !matches!(operation, Operation::Check) {
                controller.0.activity.publish(crate::controls::notice("Firewall",if succeeded {"Managed firewall request finished. Review Connections for current coverage."} else {"Managed firewall request did not finish. Review Connections; existing rules were preserved unless ownership was verified."}.into(),if succeeded {"Succeeded"} else {"Failed"}));
            }
        });
        Ok(())
    }
    async fn target(&self) -> Result<Option<Rule>, String> {
        use sha2::{Digest, Sha256};
        let Some((adapter, port)) = self.0.network.firewall_adapter().await else {
            return Ok(None);
        };
        let profile = match adapter.profile {
            Profile::Domain => 1,
            Profile::Private => 2,
            Profile::Public => 4,
            _ => return Ok(None),
        };
        let program = std::env::current_exe()
            .map_err(|_| "Host executable unavailable")?
            .to_str()
            .ok_or("Host path is not valid Unicode")?
            .to_owned();
        let sid = crate::platform::local_security::current_user()
            .map_err(|_| "Windows user identity unavailable")?;
        let session = (profile == 4).then(|| self.0.session.clone());
        let scope = serde_json::json!({"program":program,"adapter":adapter.name,"address":adapter.address,"port":port,"profile":profile,"networkKey":adapter.network_key,"session":session});
        let digest = format!("{:X}", Sha256::digest(scope.to_string().as_bytes()));
        let target = Rule {
            name: format!("TapMyPC managed ({sid}) {}", &digest[..24]),
            program,
            adapter: adapter.name,
            address: adapter.address.to_string(),
            port,
            profile,
            network_key: adapter.network_key,
            session_id: session,
        };
        let directory = self
            .0
            .directory
            .clone()
            .ok_or("Firewall storage unavailable")?;
        tokio::task::spawn_blocking(move || {
            // Preserve a matching imported rule's name rather than labeling the
            // currently useful allowance obsolete merely because hash encoders differ.
            let journal = crate::firewall::load(&directory)?;
            Ok(Some(
                journal
                    .into_iter()
                    .find(|r| r.same_listener(&target))
                    .unwrap_or(target),
            ))
        })
        .await
        .map_err(|_| "Firewall journal worker failed")?
    }
    async fn inspect(
        &self,
        target: Option<Rule>,
    ) -> Result<(Vec<Rule>, crate::platform::windows_firewall::Report), String> {
        let directory = self
            .0
            .directory
            .clone()
            .ok_or("Firewall storage unavailable")?;
        tokio::task::spawn_blocking(move || {
            let journal = crate::firewall::load(&directory)?;
            let report = crate::platform::windows_firewall::inspect(target.as_ref(), &journal)?;
            Ok((journal, report))
        })
        .await
        .map_err(|_| "Firewall inventory worker failed")?
    }
    async fn save(&self, journal: Vec<Rule>) -> Result<(), String> {
        let directory = self
            .0
            .directory
            .clone()
            .ok_or("Firewall storage unavailable")?;
        tokio::task::spawn_blocking(move || crate::firewall::save(&directory, &journal))
            .await
            .map_err(|_| "Firewall journal worker failed")?
    }
    async fn execute(&self, operation: Operation) -> Result<serde_json::Value, String> {
        let target = self.target().await?;
        let (journal, report) = self.inspect(target.clone()).await?;
        if matches!(operation, Operation::Check) {
            return Ok(
                serde_json::json!({"coverage":report.coverage,"obsolete":report.owned.iter().filter(|r|Some(*r)!=target.as_ref()).count(),"target":target}),
            );
        }
        let obsolete: Vec<_> = report
            .owned
            .into_iter()
            .filter(|r| Some(r) != target.as_ref())
            .collect();
        match operation {
            Operation::Allow => {
                let target = target.as_ref().ok_or(
                    "Start connections on a trusted LAN before configuring its firewall allowance",
                )?;
                if report.coverage != "Missing" {
                    return Err(format!(
                        "Firewall coverage is {}. Refresh and review Windows Firewall before adding a rule.",
                        report.coverage
                    ));
                }
                let mut pending = journal.clone();
                if !pending.contains(target) {
                    pending.push(target.clone());
                }
                self.save(pending).await?;
                if !crate::platform::windows_firewall::apply(Some(target.clone()), obsolete).await?
                {
                    return Err("Administrator approval was canceled; the ownership journal was retained for recovery".into());
                }
                self.save(vec![target.clone()]).await?;
            }
            Operation::Cleanup if !obsolete.is_empty() => {
                if !crate::platform::windows_firewall::apply(None, obsolete.clone()).await? {
                    return Err("Administrator approval was canceled; allowances may remain".into());
                }
                self.save(
                    journal
                        .into_iter()
                        .filter(|r| !obsolete.contains(r))
                        .collect(),
                )
                .await?;
            }
            _ => {}
        }
        let current = self.target().await?;
        let (_, report) = self.inspect(current.clone()).await?;
        Ok(
            serde_json::json!({"coverage":report.coverage,"obsolete":report.owned.iter().filter(|r|Some(*r)!=current.as_ref()).count(),"target":current}),
        )
    }
}
