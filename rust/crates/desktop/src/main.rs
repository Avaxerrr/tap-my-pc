#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod dialogs;
mod file_dialog;
mod fonts;
mod icons;
mod ipc;
mod notices;
mod settings;
mod shell;
mod theme;
use eframe::egui;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
fn main() -> eframe::Result {
    let mut args: Vec<_> = std::env::args().skip(1).collect();
    let offline = if args.len() == 3 && args[0] == "--render-fixture" {
        use std::io::Read;
        let mut bytes = Vec::new();
        if let Ok(file) = std::fs::File::open(&args[1]) {
            let _ = file.take(131073).read_to_end(&mut bytes);
        }
        if bytes.len() > 131072 {
            return Ok(());
        }
        let Some(value) = serde_json::from_slice::<Value>(&bytes)
            .ok()
            .filter(Value::is_object)
        else {
            return Ok(());
        };
        let value = Some(value);
        let report = args[2].clone();
        args = vec![
            "--connect".into(),
            r"\\.\pipe\TapMyPC-rust-render-only".into(),
            "--smoke-test".into(),
            report,
        ];
        value
    } else {
        None
    };
    if args.len() == 2 && args[0] == "--startup-error" {
        return startup_error(args[1].clone());
    }
    if !matches!(args.len(), 2 | 4)
        || args[0] != "--connect"
        || !args[1].starts_with(r"\\.\pipe\TapMyPC-rust-")
        || (args.len() == 4 && args[2] != "--smoke-test" && args[2] != "--owned-test")
    {
        eprintln!("Open this dashboard from the TapMyPC host tray.");
        return Ok(());
    }
    let pipe = args[1].clone();
    let smoke = if args.len() == 4 && args[2] == "--smoke-test" {
        Some(std::path::PathBuf::from(&args[3]))
    } else {
        None
    };
    let owned =
        (args.len() == 4 && args[2] == "--owned-test").then(|| std::path::PathBuf::from(&args[3]));
    let hidden = smoke.is_some() || owned.is_some();
    let render_only = offline.is_some();
    let initial = match offline {
        Some(value) => value,
        None => match ipc::initial_state(&pipe) {
            Ok(value) => value,
            Err(error) => return startup_error(error),
        },
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_decorations(false)
        .with_transparent(true)
        .with_visible(!hidden)
        .with_inner_size([680., 640.])
        .with_min_inner_size([640., 560.]);
    if let Some(icon) = icons::app_icon() {
        viewport = viewport.with_icon(icon);
    }
    if render_only {
        let value = &initial;
        let width = value["_render"]["width"]
            .as_u64()
            .unwrap_or(680)
            .clamp(640, 1920) as f32;
        let height = value["_render"]["height"]
            .as_u64()
            .unwrap_or(640)
            .clamp(560, 1200) as f32;
        viewport = viewport.with_inner_size([width, height]);
    }
    eframe::run_native(
        "TapMyPC",
        eframe::NativeOptions {
            viewport,
            centered: true,
            ..Default::default()
        },
        Box::new(move |cc| {
            let mut dashboard = Dashboard::new(pipe, cc.egui_ctx.clone(), smoke, owned, initial);
            dashboard.offline = render_only;
            Ok(Box::new(dashboard))
        }),
    )
}
fn startup_error(text: String) -> eframe::Result {
    eframe::run_native(
        "TapMyPC could not start",
        eframe::NativeOptions {
            centered: true,
            viewport: egui::ViewportBuilder::default()
                .with_active(false)
                .with_inner_size([620.0, 280.0]),
            ..Default::default()
        },
        Box::new(move |cc| {
            fonts::install(&cc.egui_ctx);
            theme::apply(&cc.egui_ctx, &Value::Null);
            Ok(Box::new(StartupError(text)))
        }),
    )
}
struct StartupError(String);
impl eframe::App for StartupError {
    fn update(&mut self, context: &egui::Context, _: &mut eframe::Frame) {
        egui::CentralPanel::default().show(context, |ui| {
            ui.heading("TapMyPC could not start"); ui.add_space(12.0); ui.label(&self.0);
            ui.add_space(12.0); ui.label("Saved data has not been reset. Close any other TapMyPC instance, or repair the complete installation and restore a known-good settings backup.");
            if ui.button("Close").clicked() { context.send_viewport_cmd(egui::ViewportCommand::Close); }
        });
    }
}
struct Dashboard {
    icons: std::collections::HashMap<&'static str, egui::TextureHandle>,
    #[cfg(test)]
    sent: Vec<Value>,
    offline: bool,
    open_section: Option<String>,
    selected_client: Option<String>,
    notices: notices::Notices,
    about_detail: Option<&'static str>,
    diagnostics_hold: bool,
    about_feedback: String,
    diagnostics_open: bool,
    last_diagnostics: Instant,
    diagnostics_report: String,
    viewer_pending_operation: Option<String>,
    viewer_copy_feedback: String,
    viewer_generated: bool,
    viewer_password: String,
    viewer_installer: String,
    viewer_fps_input: String,
    viewer_fps: u8,
    viewer_wallpaper: bool,
    viewer_settings_loaded: bool,
    viewer_reset_confirm: bool,
    owned_report: Option<std::path::PathBuf>,
    confirm_identity: Option<String>,
    smoke_requested: bool,
    smoke_saved: bool,
    remote_desktop: Value,
    shortcut_status: String,
    shortcut_name: String,
    shortcut_target: String,
    selected_shortcut: Option<String>,
    network_port: String,
    monitoring: Value,
    last_monitoring: Instant,
    monitoring_visible: bool,
    appearance_key: String,
    ipc: ipc::Client,
    snapshot: Value,
    message: String,
    last_drawer: usize,
    page: usize,
    pair_after_start: bool,
    last_poll: Instant,
    busy: bool,
    rename: String,
    qr: Option<(String, egui::TextureHandle)>,

    smoke: Option<std::path::PathBuf>,
    started: Instant,
    frames: u64,
}
impl Dashboard {
    fn new(
        pipe: String,
        context: egui::Context,
        smoke: Option<std::path::PathBuf>,
        owned_report: Option<std::path::PathBuf>,
        snapshot: Value,
    ) -> Self {
        // Both are installed before egui's first pass, including its font atlas.
        fonts::install(&context);
        theme::apply(&context, &snapshot["appearance"]);
        Self {
            icons: icons::load(&context),
            #[cfg(test)]
            sent: Vec::new(),
            offline: false,
            open_section: snapshot["_render"]["section"].as_str().map(str::to_owned),
            selected_client: None,
            notices: Default::default(),
            about_detail: None,
            diagnostics_hold: false,
            about_feedback: String::new(),
            diagnostics_open: false,
            last_diagnostics: Instant::now() - Duration::from_secs(2),
            diagnostics_report: String::new(),
            viewer_pending_operation: None,
            viewer_copy_feedback: String::new(),
            viewer_generated: false,
            viewer_password: String::new(),
            viewer_installer: String::new(),
            viewer_fps_input: "25".into(),
            viewer_fps: 25,
            viewer_wallpaper: true,
            viewer_settings_loaded: false,
            viewer_reset_confirm: false,
            owned_report,
            confirm_identity: None,
            smoke_requested: false,
            smoke_saved: false,
            remote_desktop: snapshot["remoteDesktop"].clone(),
            shortcut_status: "Approve shortcuts here, then launch them from your phone.".into(),
            shortcut_name: String::new(),
            shortcut_target: String::new(),
            selected_shortcut: None,
            network_port: String::new(),
            monitoring: Value::Null,
            last_monitoring: Instant::now() - Duration::from_secs(5),
            monitoring_visible: false,
            appearance_key: snapshot["appearance"].to_string(),
            ipc: ipc::Client::new(pipe, context),
            message: snapshot["message"]
                .as_str()
                .unwrap_or("Connected to the background host")
                .into(),
            snapshot,
            last_drawer: 0,
            page: if smoke.is_some() {
                std::env::var("TAPMYPC_RUST_SMOKE_PAGE")
                    .ok()
                    .and_then(|s| s.parse::<usize>().ok())
                    .filter(|n| *n <= 4)
                    .unwrap_or(0)
            } else {
                0
            },
            pair_after_start: false,
            last_poll: Instant::now() - Duration::from_secs(2),
            busy: false,
            rename: String::new(),
            qr: None,

            smoke,
            started: Instant::now(),
            frames: 0,
        }
    }
    fn feedback(&self) -> &str {
        if self.message == "Connected to the background host" || self.message == "Done" {
            if self.snapshot["network"]["options"]["enabled"] == true {
                "Ready. Automatic on your phone tries local network, Tailscale, then Bluetooth."
            } else {
                "Start connections to pair or reconnect a phone."
            }
        } else {
            &self.message
        }
    }
    fn version(&self) -> &str {
        self.snapshot["host"]["version"]
            .as_str()
            .filter(|v| {
                v.split_once('+')
                    .is_some_and(|(v, _)| v.split('.').count() == 3)
            })
            .unwrap_or(env!("TAPMYPC_PRODUCT_VERSION"))
    }
    fn send(&mut self, command: Value) {
        if self.offline {
            #[cfg(test)]
            if self.sent.len() < 64 {
                self.sent.push(command);
            }
            return;
        }
        match self.ipc.send(command) {
            Ok(()) => self.busy = true,
            Err(error) => self.message = error,
        }
    }
}

impl eframe::App for Dashboard {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0., 0., 0., 0.]
    }
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if !self.offline {
            while let Some(result) = self.ipc.receive() {
                self.busy = false;
                match result {
                    Ok(value) if value["ok"] == true => {
                        if value["result"]["clients"].is_array() {
                            self.snapshot = value["result"].clone();
                            if self.snapshot["remoteDesktop"].is_object() {
                                self.remote_desktop = self.snapshot["remoteDesktop"].clone();
                            }
                            if self.pair_after_start
                                && (self.snapshot["network"]["snapshot"]["localAddress"]
                                    .is_string()
                                    || self.snapshot["network"]["snapshot"]["tailscaleAddress"]
                                        .is_string())
                            {
                                self.pair_after_start = false;
                                self.send(json!({"command":"openPairing"}));
                            }
                            let appearance = self.snapshot["appearance"].to_string();
                            if appearance != self.appearance_key {
                                theme::apply(ctx, &self.snapshot["appearance"]);
                                self.appearance_key = appearance;
                            }
                            if self.message == "Connecting to TapMyPC…" {
                                self.message = "Connected to the background host".into();
                            }
                        } else {
                            if let Ok(bytes) = serde_json::from_value::<Vec<u8>>(
                                value["result"]["publicCertificate"].clone(),
                            ) && let Some(path) = file_dialog::save_certificate()
                            {
                                self.message = match std::fs::write(path, bytes) {
                                    Ok(()) => "Public certificate exported.".into(),
                                    Err(_) => "Could not save the public certificate.".into(),
                                };
                            }
                            if let Some(password) = value["result"]["viewerPassword"].as_str() {
                                self.viewer_password = password.into();
                                self.viewer_generated = true;
                            }
                            if value["result"]["monitoring"].is_object() {
                                self.monitoring = value["result"]["monitoring"].clone();
                            }
                            if value["result"]["networks"].is_array() {
                                self.snapshot["network"]["addresses"] =
                                    value["result"]["networks"].clone();
                            }
                            if let Some(report) = value["result"]["diagnosticsReport"].as_str() {
                                self.diagnostics_report = report.into();
                            }
                            if value["result"]["remoteDesktop"].is_object() {
                                self.remote_desktop = value["result"]["remoteDesktop"].clone();
                            }
                            match value["command"].as_str(){
                                Some("addShortcut")=>{self.shortcut_name.clear();self.shortcut_target.clear();self.shortcut_status="Shortcut approved. Refresh shortcuts on your phone.".into();self.message=self.shortcut_status.clone();}
                                Some("removeShortcut")=>{self.shortcut_status="Shortcut removed. Remote launch requests for it will be rejected.".into();self.message=self.shortcut_status.clone();}
                                Some("rename")=>self.message="Phone name saved.".into(),
                                Some("permissions")=>self.message="Phone permissions saved.".into(),
                                Some("revoke")=>self.message="Phone access revoked.".into(),
                                Some("openPairing")=>self.message="Scan this QR in the TapMyPC Android app.\nThe code below also works for browser pairing.".into(),
                                Some("cancelTimer")=>self.message="Power action canceled.".into(),
                                Some("appearance")=>self.message="Appearance saved.".into(),
                                Some("configureNetwork")=>self.message="Done".into(),
                                Some("setStartup")=>self.message="Startup preference saved.".into(),
                                _=>{},
                            }
                            self.last_poll = Instant::now() - Duration::from_secs(2);
                        }
                    }
                    Ok(value) => {
                        self.message = value["error"]
                            .as_str()
                            .unwrap_or("The operation could not complete.")
                            .into();
                        if matches!(
                            value["command"].as_str(),
                            Some("addShortcut" | "removeShortcut")
                        ) {
                            self.shortcut_status = self.message.clone();
                        }
                    }
                    Err(error) => self.message = error,
                }
            }
            if !self.busy && self.last_poll.elapsed() >= Duration::from_secs(1) {
                self.send(json!({"command":"state"}));
                self.last_poll = Instant::now();
            }
        }
        self.frames += 1;
        if self.snapshot.is_object()
            && self.frames >= 2
            && let Some(path) = self.owned_report.take()
            && let Ok(file) = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
        {
            let _ = serde_json::to_writer(
                file,
                &json!({"connected":true,"renderedFrames":self.frames}),
            );
        }
        if let Some(path) = &self.smoke {
            let captured = ctx.input(|input| {
                input.events.iter().find_map(|event| match event {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(image) = captured {
                self.smoke_saved = save_render(&path.with_extension("png"), &image).is_ok();
            }
            if self.snapshot.is_object() && self.frames >= 1 && !self.smoke_requested {
                self.smoke_requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            }
        }
        if self.smoke.is_some()
            && ((self.snapshot.is_object() && self.smoke_saved)
                || self.started.elapsed() > Duration::from_secs(8))
        {
            if let Some(path) = self.smoke.take()
                && let Ok(file) = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)
            {
                let _ = serde_json::to_writer(
                    file,
                    &json!({"connected":self.snapshot.is_object(),"renderedFrames":self.frames,"screenshotSaved":self.smoke_saved,"offlineFixture":self.offline}),
                );
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        self.monitoring_visible = false;
        self.render_shell(ctx);
        self.show_dialogs(ctx);
    }
}
fn save_render(
    path: &std::path::Path,
    image: &egui::ColorImage,
) -> Result<(), Box<dyn std::error::Error>> {
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(file),
        u32::try_from(image.size[0])?,
        u32::try_from(image.size[1])?,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let bytes: Vec<_> = image
        .pixels
        .iter()
        .flat_map(|color| color.to_array())
        .collect();
    encoder.write_header()?.write_image_data(&bytes)?;
    Ok(())
}

#[cfg(test)]
mod ui_tests;
