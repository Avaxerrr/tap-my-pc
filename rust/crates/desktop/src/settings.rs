//! Settings presentation mapped to owner-host commands. No Windows feature operations.
use super::{Dashboard, file_dialog, shell, theme};
use eframe::egui;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
impl Dashboard {
    pub(super) fn card(ui: &mut egui::Ui, render: impl FnOnce(&mut egui::Ui)) {
        egui::Frame::new()
            .fill(ui.visuals().window_fill)
            .stroke(ui.visuals().window_stroke)
            .corner_radius(8)
            .inner_margin(16.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 8.;
                render(ui);
            });
    }
    pub(super) fn about(&mut self, ui: &mut egui::Ui) {
        ui.set_width((ui.available_width() - 6.).max(100.));
        if let Some(title) = self.about_detail {
            let guide = include_str!("pairing-guide.txt");
            let mut text = if title == "Setup guide" {
                guide
            } else {
                self.notices.text.as_str()
            };
            ui.add(
                egui::TextEdit::multiline(&mut text)
                    .desired_width(f32::INFINITY)
                    .desired_rows(28),
            );
            return;
        }
        let p = theme::palette(&self.snapshot["appearance"]);
        ui.label(
            egui::RichText::new("Control your Windows PC from your phone.")
                .size(12.)
                .color(p.secondary),
        );
        ui.add_space(8.);
        let version = self.version().to_owned();
        egui::Frame::new()
            .fill(p.elevated)
            .stroke(egui::Stroke::new(1., p.border))
            .corner_radius(8)
            .inner_margin(16.)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.;
                    self.icon_tile(ui, p, "\u{e7f4}");
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        ui.label(
                            egui::RichText::new("Windows app")
                                .size(11.5)
                                .color(p.secondary),
                        );
                        ui.label(
                            egui::RichText::new(
                                version.replace('+', " (build ")
                                    + if version.contains('+') { ")" } else { "" },
                            )
                            .font(theme::semi(15.)),
                        );
                    });
                });
            });
        ui.add_space(14.);
        for (label, url) in [
            ("Copy version info", None),
            ("Setup guide", None),
            ("Third-party licenses", None),
            (
                "GitHub repository",
                Some("https://github.com/Avaxerrr/tap-my-pc"),
            ),
        ] {
            if self
                .drawer_action(
                    ui,
                    label,
                    if label == "Copy version info" {
                        "\u{e8c8}"
                    } else if label == "GitHub repository" {
                        "\u{e8a7}"
                    } else {
                        "\u{e76c}"
                    },
                    p,
                )
                .clicked()
            {
                if let Some(url) = url {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                } else if label == "Copy version info" {
                    ui.ctx()
                        .copy_text(format!("TapMyPC Windows app: {version}"));
                    self.about_feedback = "Version info copied.".into();
                } else if label == "Setup guide" {
                    self.about_detail = Some("Setup guide");
                } else {
                    self.notices.open();
                    self.about_detail = Some("Third-party licenses");
                }
            }
        }
        ui.label(
            egui::RichText::new(&self.about_feedback)
                .size(12.)
                .color(p.accent_text),
        );
        ui.add_space(12.);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Developed by")
                    .size(12.)
                    .color(p.secondary),
            );
            ui.spacing_mut().item_spacing.x = 3.;
            ui.hyperlink_to(
                egui::RichText::new("@Avaxerrr")
                    .size(12.)
                    .color(p.accent_text)
                    .underline(),
                "https://github.com/Avaxerrr",
            );
        });
    }
    pub(super) fn configure(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 0.;
        ui.spacing_mut().interact_size.y = 22.;
        let p = theme::palette(&self.snapshot["appearance"]);
        ui.label(
            egui::RichText::new(self.feedback())
                .size(12.)
                .color(p.accent_text),
        );
        ui.add_space(16.);
        for name in [
            "Authorized phones",
            "Connections",
            "Remote Desktop",
            "Quick launch shortcuts",
            "Hardware monitoring",
        ] {
            let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                ui.make_persistent_id(name),
                self.offline && self.snapshot["_render"]["expandAll"] == true,
            );
            let requested = self.open_section.as_deref() == Some(name);
            if requested {
                state.set_open(true);
                self.open_section = None;
            }
            let header = ui.horizontal(|ui| {
                ui.spacing_mut().interact_size.y = 22.;
                ui.spacing_mut().icon_width = 18.;
                ui.spacing_mut().indent = 22.;
                state.show_toggle_button(ui, |ui, openness, response| {
                    let center = response.rect.center();
                    ui.painter().circle_filled(center, 9., egui::Color32::WHITE);
                    ui.painter().text(
                        center,
                        egui::Align2::CENTER_CENTER,
                        if openness > 0.5 {
                            "\u{e70e}"
                        } else {
                            "\u{e70d}"
                        },
                        theme::symbol(10.),
                        egui::Color32::from_rgb(70, 70, 70),
                    );
                });
                if let Some(icon) = self.icons.get(name) {
                    ui.add(egui::Image::new((icon.id(), egui::vec2(16., 16.))).tint(p.text));
                }
                let label = ui.add(
                    egui::Label::new(egui::RichText::new(name).font(theme::semi(13.)))
                        .sense(egui::Sense::click()),
                );
                if label.clicked() {
                    state.toggle(ui);
                }
            });
            if requested {
                header.response.scroll_to_me(Some(egui::Align::Min));
            }
            state.show_body_unindented(ui, |ui| {
                ui.add_space(8.);
                if name == "Connections" {
                    self.connections(ui);
                } else {
                    Self::card(ui, |ui| match name {
                        "Authorized phones" => self.authorized_phones(ui),

                        "Remote Desktop" => self.remote_settings(ui),
                        "Quick launch shortcuts" => self.shortcuts(ui),
                        _ => self.hardware_monitoring(ui),
                    });
                }
            });
            ui.add_space(12.);
        }
        ui.add_space(2.);
        ui.label(egui::RichText::new("APPEARANCE").size(11.).color(p.muted));
        ui.add_space(8.);
        Self::card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            self.appearance(ui);
            ui.add_space(20.);
        });
        ui.add_space(22.);
        let mut advanced = egui::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(),
            ui.make_persistent_id("advanced"),
            self.offline && self.snapshot["_render"]["expandAll"] == true,
        );
        let requested = self.open_section.as_deref() == Some("Advanced");
        if requested {
            advanced.set_open(true);
            self.open_section = None;
        }
        let advanced_header = ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 22.;
            ui.spacing_mut().icon_width = 18.;
            ui.spacing_mut().indent = 22.;
            advanced.show_toggle_button(ui, theme::expander_icon);
            if ui
                .add(egui::Label::new("Advanced").sense(egui::Sense::click()))
                .clicked()
            {
                advanced.toggle(ui);
            }
        });
        if requested {
            advanced_header
                .response
                .scroll_to_me(Some(egui::Align::Min));
        }
        advanced.show_body_unindented(ui, |ui| {
            ui.add_space(8.);
            Self::card(ui, |ui| self.advanced(ui));
        });
        ui.add_space(30.);
        if self
            .drawer_action(ui, "About TapMyPC", "\u{e76c}", p)
            .clicked()
        {
            self.page = 4;
            self.about_detail = None;
        }
        ui.add_space(14.);
        ui.label(
            egui::RichText::new("Firewall setup requires your approval.")
                .size(11.)
                .color(p.secondary),
        );
    }
    pub(super) fn remote_settings(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().button_padding = egui::vec2(10., 6.);
        ui.style_mut()
            .text_styles
            .insert(egui::TextStyle::Button, theme::medium(12.));
        let p = theme::palette(&self.snapshot["appearance"]);
        let setup = self.snapshot["viewerSetup"].clone();
        let status = self.remote_desktop.clone();
        let installed = status["installed"] == true;
        ui.label(format!(
            "Service · {}",
            status["serviceState"]
                .as_str()
                .unwrap_or("Status unavailable")
        ));
        if let Some(message) = setup["progress"].as_str().or(setup["error"].as_str()) {
            ui.label(egui::RichText::new(message).size(11.5).color(p.accent_text));
        }
        if setup["running"] == true {
            if let Some(percent) = setup["percent"].as_u64() {
                ui.add(egui::ProgressBar::new(percent as f32 / 100.).desired_height(4.));
            } else {
                ui.spinner();
            }
        }
        if !self.viewer_settings_loaded && status["captureSettings"].is_object() {
            self.viewer_fps = status["captureSettings"]["maxFps"]
                .as_u64()
                .filter(|n| (5..=60).contains(n))
                .unwrap_or(25) as u8;
            self.viewer_fps_input = self.viewer_fps.to_string();
            self.viewer_wallpaper = status["captureSettings"]["keepWallpaper"]
                .as_bool()
                .unwrap_or(true);
            self.viewer_settings_loaded = true;
        }
        if let Some(password) = setup["generatedPassword"].as_str() {
            ui.label("Save this viewer password before dismissing it.");
            ui.monospace(password);
            ui.horizontal(|ui| {
                if ui.button("Copy password").clicked() {
                    ui.ctx().copy_text(password.into());
                }
                if ui.button("Done").clicked() {
                    self.send(json!({"command":"dismissViewerPassword","id":setup["id"]}));
                }
            });
        }
        let mut operation = None;
        ui.add_enabled_ui(setup["available"]==true && setup["running"]!=true && setup["generatedPassword"].is_null(),|ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button(if status["configured"]==true{"Repair setup"}else{"Set up Remote Desktop"}).clicked(){operation=Some("Configure");}
                if installed {
                    if ui.button(if status["running"]==true{"Stop"}else{"Start"}).clicked(){operation=Some(if status["running"]==true{"Stop"}else{"Start"});}
                    if ui.button("Reset viewer password").clicked(){operation=Some("ResetPassword");}
                }
            });
            if !installed {
                if ui.button("Use downloaded installer").clicked() && !self.offline && let Some(path)=file_dialog::open("Official UltraVNC x64 installer",&["*.exe"]){self.viewer_installer=path;operation=Some("Configure");}
                if setup["downloadFailed"]==true{ui.hyperlink_to("Download UltraVNC manually","https://uvnc.com/downloads/ultravnc.html");}
            } else {
                ui.horizontal(|ui|{ui.label("Max capture FPS (5–60)");ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{ui.add(theme::input(&mut self.viewer_fps_input).char_limit(2).desired_width(45.));});});
                theme::checkbox(ui,&mut self.viewer_wallpaper,"Keep wallpaper while connected");
                if ui.button("Save settings").clicked(){operation=Some("Save");}
                ui.collapsing("Diagnostics",|ui| {
                    ui.label(format!("UltraVNC {}",status["version"].as_str().unwrap_or("version unavailable")));
                    ui.label(status["listener"].as_str().unwrap_or("Listener status unavailable"));
                    if ui.button("Refresh service status").clicked(){self.viewer_settings_loaded=false;self.send(json!({"command":"remoteDesktopStatus"}));}
                });
                ui.label(egui::RichText::new("Saving settings restarts a running capture service and disconnects the viewer.").size(11.5).color(p.secondary));
            }
        });
        if let Some(operation) = operation {
            if operation == "Save" {
                if let Ok(fps) = self.viewer_fps_input.parse::<u8>()
                    && (5..=60).contains(&fps)
                {
                    self.viewer_fps = fps;
                } else {
                    self.message = "Enter a capture limit from 5 to 60 FPS.".into();
                    return;
                }
            }
            if operation == "ResetPassword" || operation == "Configure" && !installed {
                self.viewer_password.clear();
                self.viewer_reset_confirm = false;
                self.viewer_generated = false;
                self.viewer_pending_operation = Some(operation.into());
            } else {
                self.begin_viewer_operation(operation);
            }
        }
    }
    pub(super) fn begin_viewer_operation(&mut self, operation: &str) {
        self.viewer_copy_feedback.clear();
        self.send(json!({"command":"beginRemoteDesktop","request":{"operation":operation,"rememberGeneratedPassword":self.viewer_generated,"maxFps":self.viewer_fps,"keepWallpaper":self.viewer_wallpaper,"password":if self.viewer_password.is_empty(){None}else{Some(self.viewer_password.clone())},"installerPath":if operation=="Configure" && !self.viewer_installer.is_empty(){Some(self.viewer_installer.clone())}else{None}}}));
        self.viewer_password.clear();
        self.viewer_generated = false;
        self.viewer_installer.clear();
    }
    pub(super) fn shortcuts(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().interact_size.y = 34.;
        let p = theme::palette(&self.snapshot["appearance"]);
        ui.label(
            egui::RichText::new("Approve apps or websites your phone is allowed to open.")
                .size(12.)
                .color(p.secondary),
        );
        ui.add_space(4.);
        ui.label(
            egui::RichText::new("Shortcut name")
                .size(12.)
                .color(p.secondary),
        );
        ui.add(
            theme::input(&mut self.shortcut_name)
                .char_limit(60)
                .desired_width(f32::INFINITY),
        );
        ui.label(
            egui::RichText::new("Website address (http:// or https://)")
                .size(12.)
                .color(p.secondary),
        );
        ui.horizontal(|ui| {
            let button_width = ui.painter().layout_no_wrap("Add URL".into(), theme::medium(13.), p.text).size().x + 2. * ui.spacing().button_padding.x;
            let input_width = (ui.available_width() - button_width - ui.spacing().item_spacing.x - 20.).max(24.);
            ui.add(theme::input(&mut self.shortcut_target).char_limit(2048).desired_width(input_width));
            if ui.button("Add URL").clicked() {self.send(json!({"command":"addShortcut","name":self.shortcut_name,"kind":"Website","target":self.shortcut_target}));}
        });
        if ui
            .add_sized(
                [ui.available_width(), 30.],
                egui::Button::new("Choose local app or .lnk…"),
            )
            .clicked()
            && !self.offline
            && let Some(path) = file_dialog::open("Applications and shortcuts", &["*.exe", "*.lnk"])
        {
            let name = if self.shortcut_name.trim().is_empty() {
                std::path::Path::new(&path)
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            } else {
                self.shortcut_name.clone()
            };
            self.send(json!({"command":"addShortcut","name":name,"kind":"App","target":path}));
        }
        let shortcuts = self.snapshot["shortcuts"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        egui::Frame::new()
            .fill(theme::palette(&self.snapshot["appearance"]).background)
            .stroke(ui.visuals().window_stroke)
            .inner_margin(8.)
            .show(ui, |ui| {
                ui.set_min_height(48.);
                ui.set_width(ui.available_width());
                let p = theme::palette(&self.snapshot["appearance"]);
                theme::scroller(ui, p);
                egui::ScrollArea::vertical()
                    .id_salt("approved-shortcuts")
                    .auto_shrink([false, true])
                    .max_height(150.)
                    .show(ui, |ui| {
                        theme::scroll_content(ui, p);
                        for shortcut in &shortcuts {
                            let id = shortcut["Id"].as_str().unwrap_or("");
                            if ui
                                .selectable_label(
                                    self.selected_shortcut.as_deref() == Some(id),
                                    shortcut["Name"].as_str().unwrap_or("Shortcut"),
                                )
                                .clicked()
                            {
                                self.selected_shortcut = Some(id.into());
                            }
                            ui.label(
                                egui::RichText::new(shortcut["Target"].as_str().unwrap_or(""))
                                    .size(11.)
                                    .weak(),
                            );
                        }
                    });
            });
        let selected = self
            .selected_shortcut
            .clone()
            .filter(|id| shortcuts.iter().any(|s| s["Id"].as_str() == Some(id)));
        if ui
            .add_enabled(selected.is_some(), egui::Button::new("Remove selected"))
            .clicked()
        {
            self.send(json!({"command":"removeShortcut","id":selected}));
            self.selected_shortcut = None;
        }
        ui.label(egui::RichText::new(&self.shortcut_status).size(11.5).weak());
    }
    pub(super) fn appearance(&mut self, ui: &mut egui::Ui) {
        let mut appearance = self.snapshot["appearance"].clone();
        let original = appearance.clone();
        ui.columns(2, |columns| {
            for (index, field, label, values) in [
                (
                    0,
                    "Theme",
                    "Theme",
                    &["Dark", "Light", "Midnight", "Forest", "Plum"][..],
                ),
                (
                    1,
                    "Accent",
                    "Accent color",
                    &["Blue", "Mint", "Purple", "Teal", "Amber"][..],
                ),
            ] {
                let ui = &mut columns[index];
                ui.spacing_mut().item_spacing.y = 6.;
                ui.label(egui::RichText::new(label).size(12.));
                let mut selected = appearance[field].as_str().unwrap_or(values[0]).to_owned();
                egui::ComboBox::from_id_salt(field)
                    .width(ui.available_width() - 12.)
                    .selected_text(&selected)
                    .show_ui(ui, |ui| {
                        for value in values {
                            ui.selectable_value(&mut selected, (*value).to_owned(), *value);
                        }
                    });
                appearance[field] = selected.into();
            }
        });
        if appearance != original {
            self.send(json!({"command":"appearance","value":appearance}));
        }
    }
    pub(super) fn connections(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().interact_size.y = 34.;
        let p = theme::palette(&self.snapshot["appearance"]);
        let mut options = self.snapshot["network"]["options"].clone();
        if !options.is_object() {
            ui.label("Waiting for background host…");
            return;
        }
        Self::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("\u{e774}").font(theme::symbol(14.)));
                ui.label(egui::RichText::new("Local network").font(theme::semi(14.)));
            });
            ui.label(egui::RichText::new(self.local_summary()).color(p.secondary));
            egui::CollapsingHeader::new("Adapter and port")
                .default_open(self.offline && self.snapshot["_render"]["expandAll"] == true)
                .show(ui, |ui| {
                    ui.label(
                    egui::RichText::new(
                        "Automatic is recommended. Stop connections to change the adapter or port.",
                    )
                    .size(11.5)
                    .color(p.secondary),
                );
                    ui.add_enabled_ui(options["enabled"] != true, |ui| {
                        let mut selected =
                            options["selected"].as_str().unwrap_or("auto").to_owned();
                        let previous = selected.clone();
                        if self.network_port.is_empty() {
                            self.network_port = options["port"].to_string();
                        }
                        ui.horizontal(|ui| {
                            ui.spacing_mut().button_padding = egui::vec2(10., 9.);
                            let refresh_width = ui
                                .painter()
                                .layout_no_wrap("Refresh".into(), theme::medium(13.), p.text)
                                .size()
                                .x
                                + 2. * ui.spacing().button_padding.x;
                            let adapter_width = (ui.available_width()
                                - 72.
                                - refresh_width
                                - 2. * ui.spacing().item_spacing.x)
                                .max(40.);
                            ui.allocate_ui_with_layout(
                                egui::vec2(adapter_width, 34.),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    egui::ComboBox::from_id_salt("network-address")
                                        .width(adapter_width)
                                        .truncate()
                                        .selected_text(if selected == "auto" {
                                            "Automatic (recommended)"
                                        } else {
                                            &selected
                                        })
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(
                                                &mut selected,
                                                "auto".into(),
                                                "Automatic (recommended)",
                                            );
                                            ui.selectable_value(
                                                &mut selected,
                                                "127.0.0.1".into(),
                                                "This PC only · debugging",
                                            );
                                            for adapter in self.snapshot["network"]["addresses"]
                                                .as_array()
                                                .into_iter()
                                                .flatten()
                                            {
                                                if adapter["isTailscale"] == true {
                                                    continue;
                                                }
                                                if let Some(address) = adapter["address"].as_str() {
                                                    ui.selectable_value(
                                                        &mut selected,
                                                        address.into(),
                                                        format!(
                                                            "{} · {address}",
                                                            adapter["name"]
                                                                .as_str()
                                                                .unwrap_or("Adapter")
                                                        ),
                                                    );
                                                }
                                            }
                                        });
                                },
                            );
                            if selected != previous {
                                options["selected"] = selected.into();
                                self.send(json!({"command":"configureNetwork","options":options}));
                            }
                            let input = ui.add(
                                theme::input(&mut self.network_port)
                                    .char_limit(5)
                                    .desired_width(52.),
                            );
                            if input.lost_focus() {
                                if let Ok(port) = self.network_port.parse::<u16>()
                                    && port >= 1024
                                {
                                    if options["port"] != port {
                                        options["port"] = port.into();
                                        self.send(
                                            json!({"command":"configureNetwork","options":options}),
                                        );
                                    }
                                } else {
                                    self.message = "Enter a port from 1024 to 65535.".into();
                                }
                            }
                            if ui.button("Refresh").clicked() {
                                self.send(json!({"command":"networks"}));
                            }
                        });
                    });
                });
            for adapter in self.snapshot["network"]["addresses"]
                .as_array()
                .cloned()
                .unwrap_or_default()
            {
                if adapter["profile"] == "Public" && adapter["networkKey"].is_string() {
                    ui.label("Allow nearby devices to reach pairing on this Public network for this session. Only approve networks you control.");
                    let approved = self.snapshot["network"]["publicGrant"] == adapter["networkKey"];
                    if ui
                        .button(if approved {
                            "Revoke session approval"
                        } else {
                            "Allow for this session"
                        })
                        .clicked()
                    {
                        self.send(json!({"command":"approveNetwork","key":if approved{Value::Null}else{adapter["networkKey"].clone()}}));
                    }
                }
            }
            ui.add_space(4.);
            ui.separator();
            ui.add_space(4.);
            let firewall = self.snapshot["firewall"].clone();
            let report = &firewall["report"];
            ui.strong(match report["coverage"].as_str() {
                Some("Missing") => "Firewall access needs setup",
                Some("Allowed" | "Covered") => "Firewall access is ready",
                Some("Blocked") => "Windows Firewall is blocking this connection",
                _ => "Windows Firewall",
            });
            ui.label(
                egui::RichText::new("Allow phones on your local subnet to reach TapMyPC.")
                    .size(11.5)
                    .color(p.secondary),
            );
            if let Some(error) = firewall["error"].as_str() {
                ui.label(egui::RichText::new(error).color(p.accent_text));
            }
            ui.add_enabled_ui(
                firewall["available"] == true && firewall["running"] != true,
                |ui| {
                    if report.is_null() && ui.button("Check firewall access").clicked() {
                        self.send(json!({"command":"firewall","operation":"Check"}));
                    }
                    if report["coverage"] == "Missing"
                        && ui.button("Set up firewall access…").clicked()
                    {
                        self.send(json!({"command":"firewall","operation":"Allow"}));
                    }
                    if report["obsolete"].as_u64().unwrap_or(0) > 0
                        && ui.button("Remove obsolete app rules…").clicked()
                    {
                        self.send(json!({"command":"firewall","operation":"Cleanup"}));
                    }
                },
            );
            ui.label(
                egui::RichText::new(
                    self.snapshot["bluetoothConnection"]["message"]
                        .as_str()
                        .unwrap_or("Bluetooth status unavailable"),
                )
                .size(11.5)
                .color(p.secondary),
            );
        });
        ui.add_space(12.);
        Self::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Allow access through Tailscale").size(12.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut enabled = options["tailscale"].as_bool().unwrap_or(false);
                    if shell::switch(ui, &mut enabled, p).changed() {
                        options["tailscale"] = enabled.into();
                        self.send(json!({"command":"configureNetwork","options":options}));
                    }
                });
            });
            ui.label(
                egui::RichText::new("Connect Tailscale on both devices for access away from home.")
                    .size(11.5)
                    .color(p.secondary),
            );
            if let Some(address) = self.snapshot["network"]["snapshot"]["tailscaleAddress"].as_str()
            {
                let address = address.to_owned();
                ui.label(
                    egui::RichText::new(format!("Tailscale ready · {address}"))
                        .size(11.5)
                        .color(p.accent_text),
                );
                ui.add(theme::input(&mut address.as_str()).desired_width(f32::INFINITY));
            }
        });
    }
    pub(super) fn advanced(&mut self, ui: &mut egui::Ui) {
        if ui.button("Connection diagnostics…").clicked() {
            self.diagnostics_open = true;
            self.send(json!({"command":"diagnostics","operation":"report"}));
        }
        egui::CollapsingHeader::new("Connection identity").default_open(self.offline && self.snapshot["_render"]["expandAll"] == true).show(ui,|ui| {
            ui.small("CERTIFICATE FINGERPRINT (SHA-256)");
            let fingerprint=self.snapshot["identity"]["fingerprint"].as_str().unwrap_or("").to_owned();
            Self::fingerprint_field(ui, &fingerprint);
            ui.label(egui::RichText::new("This certificate identifies this PC. Compare its fingerprint before pairing.").size(11.5).weak());
            if ui.button("Export public certificate").clicked(){self.send(json!({"command":"exportCertificate"}));}
            let available=self.snapshot["identityMaintenanceAvailable"]==true && !self.busy;
            if ui.add_enabled(available,egui::Button::new("Reset connection identity…")).clicked(){self.confirm_identity=self.snapshot["identity"]["keyPin"].as_str().map(str::to_owned);}
            if let Some(expected)=self.confirm_identity.clone(){
                ui.label("Reset this PC’s connection identity? All phones will lose access and must pair again with a new QR. Pending timers continue.");
                ui.horizontal_wrapped(|ui|{
                    if ui.add_enabled(available,egui::Button::new("Reset and revoke all phones")).clicked(){self.send(json!({"command":"resetIdentity","confirmed":true,"expectedKeyPin":expected}));self.confirm_identity=None;}
                    if ui.button("Keep current identity").clicked(){self.confirm_identity=None;}
                });
            }
        });
    }
    pub(super) fn hardware_monitoring(&mut self, ui: &mut egui::Ui) {
        self.monitoring_visible = true;
        if !self.busy && self.last_monitoring.elapsed() >= Duration::from_secs(5) {
            self.last_monitoring = Instant::now();
            self.send(json!({"command":"monitoringStatus"}));
        }
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("PC Stats Tray").font(theme::semi(12.5)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(self.monitoring["status"].as_str().unwrap_or("Checking…"))
                        .size(12.)
                        .weak(),
                );
            });
        });
        if let Some(details) = self.monitoring["details"].as_str() {
            ui.label(egui::RichText::new(details).size(11.5).weak());
        }
    }
    pub(super) fn pairing(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().interact_size.y = 34.;
        let p = theme::palette(&self.snapshot["appearance"]);
        let invitation = self.snapshot["invitation"].clone();
        let enabled = self.snapshot["network"]["options"]["enabled"] == true;
        let has_network = self.snapshot["network"]["snapshot"]["localAddress"].is_string()
            || self.snapshot["network"]["snapshot"]["tailscaleAddress"].is_string();
        let paired = self.snapshot["clients"]
            .as_array()
            .is_some_and(|c| !c.is_empty());
        let hint = if !enabled {
            "Start connections to pair or reconnect a phone."
        } else if !has_network {
            "Waiting for an approved network. Check Connections for the selected adapter. Saved phones may use Bluetooth."
        } else if invitation.is_object() {
            "On Android: Add PC → Scan PC QR. The QR hides automatically after successful pairing."
        } else if paired {
            "Your paired phones reconnect automatically. Use Add another phone only for a new device."
        } else {
            "Select Show pairing QR to open a temporary pairing window."
        };
        ui.label(egui::RichText::new(hint).size(13.).color(p.secondary));
        ui.add_space(12.);
        if invitation.is_object() {
            if let Some(text) = self.snapshot["pairingQr"].as_str() {
                if self
                    .qr
                    .as_ref()
                    .is_none_or(|(previous, _)| previous != text)
                    && let Ok(code) = qrcode::QrCode::new(text)
                {
                    let size = code.width() + 8;
                    let mut image = egui::ColorImage::new([size, size], egui::Color32::WHITE);
                    for y in 0..code.width() {
                        for x in 0..code.width() {
                            if code[(x, y)] == qrcode::Color::Dark {
                                image[(x + 4, y + 4)] = egui::Color32::BLACK;
                            }
                        }
                    }
                    self.qr = Some((
                        text.into(),
                        ui.ctx()
                            .load_texture("pairing-qr", image, egui::TextureOptions::NEAREST),
                    ));
                }
                if let Some((_, texture)) = &self.qr {
                    ui.horizontal(|ui| {
                        ui.add_space(((ui.available_width() - 224.) / 2.).max(0.));
                        egui::Frame::new()
                            .fill(egui::Color32::WHITE)
                            .corner_radius(16)
                            .inner_margin(12.)
                            .show(ui, |ui| {
                                ui.image((texture.id(), egui::vec2(200., 200.)));
                            });
                    });
                }
            }
            ui.add_space(6.);
            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "One use · expires in {} seconds",
                        self.seconds_until(&invitation["expiresAt"]).unwrap_or(0)
                    ))
                    .size(12.)
                    .color(p.secondary),
                );
            });
        } else {
            self.qr = None;
        }
        ui.add_space(10.);
        let public = self.snapshot["network"]["addresses"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|a| a["profile"] == "Public" && a["networkKey"].is_string())
            .cloned();
        let approval = public.filter(|a| {
            self.snapshot["network"]["publicGrant"] != a["networkKey"]
                && self.snapshot["network"]["snapshot"]["localAddress"].is_null()
        });
        if let Some(adapter) = &approval {
            Self::card(ui, |ui| {
                ui.strong("Public network approval");
                ui.label(adapter["name"].as_str().unwrap_or("Public network"));
                ui.label("Other devices on this network can reach TapMyPC and try to pair. Commands still require successful pairing. Only approve a network you control.");
                ui.small("Approval ends when connections stop, the app exits, or the network changes. Windows Firewall may separately ask for approval; any firewall rule it creates can persist.");
            });
        }
        let title = if !enabled {
            "Start connections"
        } else if approval.is_some() {
            "Allow this Public network and pair"
        } else if invitation.is_object() {
            "Refresh pairing QR"
        } else if paired {
            "Add another phone"
        } else {
            "Show pairing QR"
        };
        let primary_clicked = ui
            .scope(|ui| {
                theme::primary_style(ui, p);
                ui.add_sized(
                    [ui.available_width(), 40.],
                    egui::Button::new(
                        egui::RichText::new(title)
                            .font(theme::semi(13.))
                            .color(p.accent_foreground),
                    ),
                )
                .clicked()
            })
            .inner;
        if primary_clicked {
            if !enabled {
                let mut options = self.snapshot["network"]["options"].clone();
                options["enabled"] = true.into();
                self.pair_after_start = true;
                self.send(json!({"command":"configureNetwork","options":options}));
            } else if let Some(adapter) = approval {
                self.pair_after_start = true;
                self.send(json!({"command":"approveNetwork","key":adapter["networkKey"]}));
            } else {
                self.send(json!({"command":"openPairing"}));
            }
        }
        ui.add_space(14.);
        ui.label(
            egui::RichText::new(self.feedback())
                .size(12.)
                .color(p.accent_text),
        );
        ui.add_space(8.);
        egui::CollapsingHeader::new("Manual pairing").default_open(self.offline && self.snapshot["_render"]["expandAll"] == true).show(ui,|ui| {Self::card(ui,|ui| {
            ui.label(egui::RichText::new("Enter these details in the phone app. Compare the certificate fingerprint with this PC before pairing.").size(11.5).color(p.secondary));
            ui.small("PAIRING CODE");let code=invitation["code"].as_str().unwrap_or("—");
            ui.label(egui::RichText::new(code).monospace().size(24.).color(p.accent_text));
            if invitation.is_object() && ui.button("Copy code").clicked() {ui.ctx().copy_text(code.into());}
            ui.small("PC ADDRESS");let address=self.snapshot["address"].as_str().or(self.snapshot["network"]["snapshot"]["localAddress"].as_str()).unwrap_or("").to_owned();
            ui.horizontal(|ui| {
                let button_width = ui.painter().layout_no_wrap("Copy".into(), theme::medium(13.), p.text).size().x + 2. * ui.spacing().button_padding.x;
                let input_width = (ui.available_width() - button_width - ui.spacing().item_spacing.x - 20.).max(24.);
                ui.add(theme::input(&mut address.as_str()).desired_width(input_width));
                if ui.button("Copy").clicked(){ui.ctx().copy_text(address);}
            });
            ui.small("CERTIFICATE FINGERPRINT (SHA-256)");
            let fingerprint=self.snapshot["identity"]["fingerprint"].as_str().unwrap_or("").to_owned();
            Self::fingerprint_field(ui, &fingerprint);
            if ui.button("Copy fingerprint").clicked(){ui.ctx().copy_text(fingerprint);}
        });});
    }
    pub(super) fn authorized_phones(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().button_padding = egui::vec2(12., 6.);
        ui.style_mut()
            .text_styles
            .insert(egui::TextStyle::Button, theme::medium(12.));
        let clients = self.snapshot["clients"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if self
            .selected_client
            .as_ref()
            .is_some_and(|id| !clients.iter().any(|c| c["id"].as_str() == Some(id)))
        {
            self.selected_client = None;
            self.rename.clear();
        }
        let p = theme::palette(&self.snapshot["appearance"]);
        egui::Frame::new()
            .fill(p.background)
            .stroke(egui::Stroke::new(1., p.border))
            .inner_margin(8.)
            .show(ui, |ui| {
                ui.set_min_height(40.);
                ui.set_width(ui.available_width());
                let p = theme::palette(&self.snapshot["appearance"]);
                theme::scroller(ui, p);
                egui::ScrollArea::vertical()
                    .id_salt("authorized-phones")
                    .auto_shrink([false, true])
                    .max_height(140.)
                    .show(ui, |ui| {
                        theme::scroll_content(ui, p);
                        for client in &clients {
                            let id = client["id"].as_str().unwrap_or("");
                            if ui
                                .selectable_label(
                                    self.selected_client.as_deref() == Some(id),
                                    client["name"].as_str().unwrap_or("Phone"),
                                )
                                .clicked()
                            {
                                self.selected_client = Some(id.into());
                                self.rename = client["name"].as_str().unwrap_or("").into();
                            }
                        }
                    });
            });
        ui.add_space(4.);
        ui.label(
            egui::RichText::new("Phone name")
                .size(12.)
                .color(p.secondary),
        );
        ui.add(
            theme::input(&mut self.rename)
                .char_limit(60)
                .desired_width(f32::INFINITY),
        );
        let selected = clients
            .iter()
            .find(|c| c["id"].as_str() == self.selected_client.as_deref())
            .cloned();
        ui.add_enabled_ui(selected.is_some(),|ui| {
            let client=selected.unwrap_or(Value::Null);
            if ui.button("Save phone name").clicked() {self.send(json!({"command":"rename","id":client["id"],"name":self.rename}));}
            let mut desktop=client["remoteDesktopEnabled"].as_bool().unwrap_or(false);
            let mut audio=client["remoteDesktopAudioEnabled"].as_bool().unwrap_or(false);
            if theme::checkbox(ui,&mut desktop,"Allow Remote Desktop for this phone").changed() {self.send(json!({"command":"permissions","id":client["id"],"desktop":desktop,"audio":desktop&&audio}));}
            if ui.add_enabled_ui(desktop,|ui|theme::checkbox(ui,&mut audio,"Allow Remote Desktop audio for this phone")).inner.changed() {self.send(json!({"command":"permissions","id":client["id"],"desktop":desktop,"audio":audio}));}
            if ui.button("Revoke selected access").clicked() {self.send(json!({"command":"revoke","id":client["id"]}));}
        });
    }
}

impl Dashboard {
    pub(super) fn seconds_until(&self, value: &Value) -> Option<i64> {
        let due = time::OffsetDateTime::parse(
            value.as_str()?,
            &time::format_description::well_known::Rfc3339,
        )
        .ok()?;
        let now = if self.offline {
            self.snapshot["_render"]["now"]
                .as_str()
                .and_then(|s| {
                    time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339)
                        .ok()
                })
                .unwrap_or_else(time::OffsetDateTime::now_utc)
        } else {
            time::OffsetDateTime::now_utc()
        };
        Some(((due - now).whole_milliseconds() + 999).max(0) as i64 / 1000)
    }
}

impl Dashboard {
    fn drawer_action(
        &self,
        ui: &mut egui::Ui,
        label: &str,
        icon: &str,
        p: theme::Palette,
    ) -> egui::Response {
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 38.), egui::Sense::click());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
        });
        ui.painter().rect_filled(
            rect,
            6.,
            if response.hovered() {
                p.hover
            } else {
                p.elevated
            },
        );
        ui.painter().rect_stroke(
            rect,
            6.,
            egui::Stroke::new(
                1.,
                if response.has_focus() {
                    p.accent_text
                } else {
                    p.control_border
                },
            ),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            egui::pos2(rect.left() + 14., rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            theme::medium(13.),
            p.text,
        );
        ui.painter().text(
            egui::pos2(rect.right() - 14., rect.center().y),
            egui::Align2::RIGHT_CENTER,
            icon,
            theme::symbol(11.),
            p.muted,
        );
        response
    }
}

impl Dashboard {
    fn fingerprint_field(ui: &mut egui::Ui, mut value: &str) {
        let mut layouter = |ui: &egui::Ui, text: &str, width: f32| {
            let mut job = egui::text::LayoutJob::simple(
                text.into(),
                egui::FontId::monospace(11.),
                ui.visuals().text_color(),
                width,
            );
            job.wrap.break_anywhere = true;
            ui.fonts(|fonts| fonts.layout_job(job))
        };
        ui.add(
            egui::TextEdit::multiline(&mut value)
                .font(egui::TextStyle::Monospace)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .layouter(&mut layouter),
        );
    }
}
