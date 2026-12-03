//! WPF-equivalent presentation. Commands go through the owner IPC client.
use super::{
    Dashboard,
    theme::{self, Palette},
};
use eframe::egui::{self, Align, Align2, Color32, Layout, Rect, RichText, Sense, Stroke, Ui, Vec2};
use serde_json::{Value, json};

fn text(ui: &mut Ui, value: impl Into<String>, size: f32, color: Color32) {
    ui.add(egui::Label::new(RichText::new(value).size(size).color(color)).wrap());
}
fn glyph(ui: &mut Ui, value: &str, size: f32, color: Color32) {
    ui.label(RichText::new(value).font(theme::symbol(size)).color(color));
}
fn frame(p: Palette, padding: Vec2, radius: u8) -> egui::Frame {
    egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1., p.border))
        .corner_radius(radius)
        .inner_margin(padding)
}
pub fn switch(ui: &mut Ui, value: &mut bool, p: Palette) -> egui::Response {
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(42., 24.), Sense::click());
    response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *value, "")
    });
    ui.painter().rect_filled(
        rect,
        12.,
        if response.hovered() {
            if *value { p.accent_hover } else { p.hover }
        } else if *value {
            p.accent
        } else {
            p.switch_track
        },
    );
    ui.painter().circle_filled(
        egui::pos2(
            if *value {
                rect.right() - 12.
            } else {
                rect.left() + 12.
            },
            rect.center().y,
        ),
        10.,
        if *value {
            p.accent_foreground
        } else {
            Color32::WHITE
        },
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(3.),
            14.,
            Stroke::new(2., p.accent_text),
            egui::StrokeKind::Outside,
        );
    }
    response
}
impl Dashboard {
    pub(super) fn open_drawer(&mut self, page: usize) {
        self.page = if self.page == page { 0 } else { page };
        if self.page == 3 {
            self.send(json!({"command":"remoteDesktopStatus"}));
        }
    }
    pub(super) fn render_shell(&mut self, ctx: &egui::Context) {
        let p = theme::palette(&self.snapshot["appearance"]);
        if ctx.input(|i| i.key_pressed(egui::Key::Escape))
            && !ctx.memory(|m| m.any_popup_open())
            && self.viewer_pending_operation.is_none()
            && self.snapshot["viewerSetup"]["generatedPassword"].is_null()
        {
            if self.page == 4 && self.about_detail.is_some() {
                self.about_detail = None;
            } else {
                self.page = if self.page == 4 { 3 } else { 0 };
            }
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.background).corner_radius(16)).show(ctx,|ui| {
            let full=ui.max_rect();
            let header=Rect::from_min_size(full.min,egui::vec2(full.width(),52.));
            self.caption(ui,header,p);
            ui.painter().hline(full.x_range(),header.bottom(),Stroke::new(1.,p.background.gamma_multiply(0.65)));
            let body=Rect::from_min_max(egui::pos2(full.left(),header.bottom()),full.max);
            let mut canvas=ui.new_child(egui::UiBuilder::new().max_rect(body).layout(Layout::top_down(Align::Min)));
            canvas.spacing_mut().item_spacing.y=0.;
            theme::scroller(&mut canvas,p);
            canvas.style_mut().visuals.extreme_bg_color=p.background;
            if self.page!=0{canvas.disable();}
            egui::ScrollArea::vertical().id_salt("dashboard-scroll").auto_shrink([false,false]).show(&mut canvas,|ui| {
                theme::scroll_content(ui,p);
                ui.spacing_mut().item_spacing.y=0.;
                let layout_width=ui.available_width();
                let max_width=(layout_width-64.).min(1100.);
                let pending=self.snapshot["scheduler"]["pending"].is_object();
                let active=self.snapshot["clients"].as_array().into_iter().flatten().filter(|c|c["transport"].is_string()).count();
                let extra=if active>0{31.+(active-1) as f32*65.}else{0.};
                let estimated=if full.width()>=1120. {376.} else {516.}+extra+if pending {76.}else{0.};
                let gap=((body.height()-36.-estimated)/2.).max(0.);
                ui.add_space(8.+gap);
                if self.snapshot["host"]["fixture"]==true {
                    ui.horizontal(|ui| {ui.add_space(32.); text(ui,"Preview only · PC controls are disabled. Open the installed app to control this PC.",12.,p.accent_text);});
                    ui.add_space(12.);
                }
                ui.horizontal_top(|ui| {
                    ui.add_space(((layout_width-max_width)/2.).max(32.));
                    ui.allocate_ui_with_layout(egui::vec2(max_width,0.),Layout::top_down(Align::Min),|ui| {
                        ui.spacing_mut().item_spacing=egui::vec2(12.,8.);
                        if full.width()>=1120. {
                            let left=(max_width-24.)*1.4/2.4;
                            ui.horizontal_top(|ui| {
                                ui.allocate_ui_with_layout(egui::vec2(left,0.),Layout::top_down(Align::Min),|ui|self.dashboard_cards(ui,p));
                                ui.add_space(16.);
                                ui.allocate_ui_with_layout(egui::vec2(max_width-left-24.,0.),Layout::top_down(Align::Min),|ui|self.preferences(ui,p));
                            });
                        } else {self.dashboard_cards(ui,p);self.preferences(ui,p);}
                        ui.add_space(14.);
                        ui.vertical_centered(|ui|text(ui,"Closing this window keeps your remote quietly running in the system tray.",11.5,p.muted));
                    });
                });
                ui.add_space(28.);
            });
            let opening=self.page!=0;
            if opening{self.last_drawer=self.page;}
            let opacity=ctx.animate_bool_with_time_and_easing(egui::Id::new("drawer-motion"),opening,if opening{0.18}else{0.14},if opening{egui::emath::easing::cubic_out}else{egui::emath::easing::cubic_in});
            if opacity>0. {self.drawer(ui,body,p,self.last_drawer,opacity,opening);}
            resize_grip(ctx,full);
        });
    }
    fn caption(&mut self, ui: &mut Ui, rect: Rect, p: Palette) {
        let controls_width = 340.;
        let drag = Rect::from_min_max(
            rect.min,
            egui::pos2(rect.right() - controls_width, rect.bottom()),
        );
        let response = ui.interact(drag, ui.id().with("title-drag"), Sense::click_and_drag());
        if response.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if response.double_clicked() {
            let maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        }
        let connected = self.snapshot["clients"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|c| c["transport"].is_string());
        ui.painter().circle_filled(
            egui::pos2(rect.left() + 36., rect.center().y),
            3.5,
            if connected { p.accent } else { p.muted },
        );
        let version = self.version();
        let version = version
            .split_once('+')
            .map_or_else(|| version.to_owned(), |(v, b)| format!("v{v} (build {b})"));
        ui.painter().text(
            egui::pos2(rect.left() + 48., rect.center().y),
            Align2::LEFT_CENTER,
            format!("TAPMYPC   {version}"),
            theme::medium(12.5),
            p.secondary,
        );
        let mut tools = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_max(
                    egui::pos2(rect.right() - controls_width, rect.top() + 10.),
                    egui::pos2(rect.right() - 12., rect.bottom() - 10.),
                ))
                .layout(Layout::left_to_right(Align::Center)),
        );
        tools.spacing_mut().item_spacing.x = 8.;
        tools.spacing_mut().button_padding = egui::vec2(12., 6.);
        tools.visuals_mut().widgets.inactive.weak_bg_fill = p.card;
        tools.visuals_mut().widgets.hovered.weak_bg_fill = p.subtle;
        tools.visuals_mut().selection.bg_fill = p.accent_soft;
        for (page, icon, title) in [(2, "\u{e81c}", "Activity"), (3, "\u{e713}", "Configure")] {
            let button =
                egui::Button::new(RichText::new(format!("{icon}  {title}")).size(12.5).color(
                    if self.page == page {
                        p.text
                    } else {
                        p.secondary
                    },
                ))
                .selected(self.page == page)
                .stroke(Stroke::new(1., p.border))
                .corner_radius(6);
            if tools.add(button).clicked() {
                self.open_drawer(page);
            }
        }
        tools.add_space(14.);
        for (icon, tip, command) in [
            ("\u{e921}", "Minimize", 0),
            ("\u{e922}", "Maximize or restore", 1),
            ("\u{e8bb}", "Hide to tray", 2),
        ] {
            if theme::caption_button(&mut tools, icon, tip, p).clicked() {
                let command = match command {
                    0 => egui::ViewportCommand::Minimized(true),
                    1 => egui::ViewportCommand::Maximized(
                        !ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false)),
                    ),
                    _ => egui::ViewportCommand::Close,
                };
                ui.ctx().send_viewport_cmd(command);
            }
        }
    }
    fn dashboard_cards(&mut self, ui: &mut Ui, p: Palette) {
        let width = ui.available_width();
        frame(p,egui::vec2(26.,22.),10).stroke(Stroke::new(1.,p.accent_border)).show(ui,|ui| {
            ui.set_width(width-52.-2.);
            let start=ui.cursor().min;
            let left=ui.available_width()-169.;
            let mut column=ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(start,egui::vec2(left,1000.))).layout(Layout::top_down(Align::Min)));
            column.spacing_mut().item_spacing.y=4.;
            let active:Vec<Value>=self.snapshot["clients"].as_array().into_iter().flatten().filter(|c|c["transport"].is_string()).cloned().collect();
            if active.is_empty() {
                frame(p,egui::vec2(10.,4.),6).fill(p.elevated).show(&mut column,|ui| {ui.spacing_mut().interact_size.y=0.;ui.horizontal(|ui| {glyph(ui,"\u{f384}",12.,p.text);ui.label(RichText::new("No phone connected").font(theme::semi(11.)));});});
                column.add_space(4.);
            } else {
                for client in active {
                    let route=match client["transport"].as_str() {Some("Bluetooth")=>"Bluetooth",Some("Tailscale")=>"Tailscale",_=>if self.snapshot["network"]["snapshot"]["localAdapterKind"]=="Ethernet"{"PC · Ethernet"}else{"PC · Wi-Fi"}};
                    let light=self.snapshot["appearance"]["Theme"]=="Light";
                    let (fill,border)=match route {
                        "Bluetooth"=>(if light{0xE5EFFF}else{0x14263B},if light{0x7D9FCB}else{0x344F71}),
                        "Tailscale"=>(if light{0xF0E9FC}else{0x29223A},if light{0xA894C6}else{0x53426D}),
                        _=>(if light{0xDFF2E7}else{0x182C24},if light{0x79A890}else{0x365647}),
                    };
                    let color=|rgb|Color32::from_rgb((rgb>>16) as u8,(rgb>>8) as u8,rgb as u8);
                    frame(p,egui::vec2(10.,4.),6).fill(color(fill)).stroke(Stroke::new(1.,color(border))).show(&mut column,|ui| {ui.spacing_mut().interact_size.y=0.;ui.horizontal(|ui| {
                        if let Some(icon)=self.icons.get(if route=="Tailscale"{"Tailscale"}else{"Ethernet"}).filter(|_|route=="Tailscale" || route=="PC · Ethernet") {ui.add(egui::Image::new((icon.id(),egui::vec2(12.,12.))).tint(p.text));}
                        else{glyph(ui,if route=="Bluetooth"{"\u{e702}"}else{"\u{e701}"},12.,p.text);}
                        ui.label(RichText::new(route).font(theme::semi(11.)));
                    });});
                    column.label(RichText::new(client["name"].as_str().unwrap_or("Phone")).font(theme::semi(24.)));
                }
            }
            let network=&self.snapshot["network"]["snapshot"];
            let address=network["localAddress"].as_str();
            let enabled=self.snapshot["network"]["options"]["enabled"].as_bool().unwrap_or(false);
            let network_text=if let Some(address)=address {format!("Local network ready · {} · {} · {address}",network["localAdapterKind"].as_str().unwrap_or("Wi-Fi"),self.local_profile(address))} else if enabled {"Waiting for an approved network".into()} else {"Connections stopped".into()};
            text(&mut column,network_text,13.,p.secondary);
            text(&mut column,network["tailscaleAddress"].as_str().map_or("Tailscale not connected".into(),|a|format!("Tailscale ready · {a}")),11.5,p.secondary);
            text(&mut column,self.snapshot["bluetoothConnection"]["message"].as_str().unwrap_or("Bluetooth not connected"),11.5,p.secondary);
            column.add_space(1.);
            let message=if self.message=="Connected to the background host" || self.message=="Done" {if enabled {"Ready. Automatic on your phone tries local network, Tailscale, then Bluetooth."} else {"Start connections to pair or reconnect a phone."}} else {&self.message};
            text(&mut column,message,11.5,p.accent_text);
            let height=(column.min_rect().height()-1.).max(90.);
            let button_rect=Rect::from_min_size(egui::pos2(start.x+left+16.,start.y+(height-40.)/2.),egui::vec2(153.,40.));
            let button=egui::Button::new(RichText::new(if enabled {"Stop connections"} else {"Start connections"}).font(theme::semi(13.)).color(p.accent_foreground)).corner_radius(6).stroke(Stroke::NONE);
            let mut button_ui=ui.new_child(egui::UiBuilder::new().max_rect(button_rect));
            theme::primary_style(&mut button_ui, p);
            if button_ui.add_sized(button_rect.size(),button).clicked() {
                let mut options=self.snapshot["network"]["options"].clone();options["enabled"]=(!enabled).into();self.send(json!({"command":"configureNetwork","options":options}));
            }
            ui.allocate_space(egui::vec2(width-54.,height));
        });
        ui.add_space(8.);
        if self.snapshot["scheduler"]["pending"].is_object() {
            let pending = self.snapshot["scheduler"]["pending"].clone();
            frame(p, egui::vec2(18., 12.), 8)
                .fill(p.accent_soft)
                .stroke(Stroke::new(1., p.accent_border))
                .show(ui, |ui| {
                    ui.set_width(width - 38.);
                    ui.horizontal(|ui| {
                        let left = ui.available_width() - 100.;
                        ui.allocate_ui_with_layout(
                            egui::vec2(left, 0.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_min_width(left);
                                ui.spacing_mut().item_spacing.y = 4.;
                                ui.label(
                                    RichText::new("SCHEDULED ACTION")
                                        .font(theme::semi(10.))
                                        .color(p.accent_text),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{} in {} seconds",
                                        pending["action"].as_str().unwrap_or("Power action"),
                                        self.seconds_until(&pending["dueAt"]).unwrap_or(0)
                                    ))
                                    .font(theme::semi(15.)),
                                );
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("Cancel").clicked() {
                                self.send(json!({"command":"cancelTimer","id":pending["id"]}));
                            }
                        });
                    });
                });
            ui.add_space(8.);
        }
        ui.columns(2, |columns| {
            if self.quick_action(
                &mut columns[0],
                p,
                "\u{e8ea}",
                "Pair a Phone",
                "Scan QR or enter code",
            ) {
                self.open_drawer(1);
            }
            if self.quick_action(
                &mut columns[1],
                p,
                "\u{e71d}",
                "App Shortcuts",
                "Apps, URLs & devices",
            ) {
                self.open_drawer(3);
                self.open_section = Some("Quick launch shortcuts".into());
            }
        });
        ui.add_space(12.);
        let response = frame(p, egui::vec2(18., 12.), 8).show(ui, |ui| {
            ui.set_width(width - 38.);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.;
                self.icon_tile(ui, p, "\u{e7f4}");
                let text_width = (ui.available_width() - 96.).max(80.);
                ui.allocate_ui_with_layout(
                    egui::vec2(text_width, 36.),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_min_width(text_width);
                        ui.spacing_mut().item_spacing.y = 2.;
                        ui.label(RichText::new("Remote Desktop").font(theme::medium(13.5)));
                        text(ui, self.remote_summary(), 11.5, p.secondary);
                    },
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button(if self.remote_desktop["configured"] == true {
                            "Settings"
                        } else {
                            "Set up"
                        })
                        .clicked()
                    {
                        self.open_drawer(3);
                        self.open_section = Some("Remote Desktop".into());
                    }
                });
            });
        });
        let _ = response;
        ui.add_space(8.);
    }
    fn preferences(&mut self, ui: &mut Ui, p: Palette) {
        ui.add(egui::Label::new(
            RichText::new("ESSENTIAL PREFERENCES")
                .font(theme::semi(11.))
                .color(p.muted),
        ));
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 120.), Sense::hover());
        ui.painter().rect_filled(rect, 8., p.card);
        ui.painter().rect_stroke(
            rect,
            8.,
            Stroke::new(1., p.border),
            egui::StrokeKind::Inside,
        );
        ui.painter().hline(
            rect.left() + 18. ..=rect.right() - 18.,
            rect.top() + 60.,
            Stroke::new(1., p.border),
        );
        let mut startup = self.snapshot["startup"]["enabled"]
            .as_bool()
            .unwrap_or(false);
        let mut preferences = self.snapshot["preferences"].clone();
        let mut notifications = preferences["ShowNotifications"].as_bool().unwrap_or(true);
        for (index, title, detail, value) in [
            (
                0,
                "Start automatically at sign-in",
                "Launch in the tray; keep stopped connections paused",
                &mut startup,
            ),
            (
                1,
                "Show command notifications",
                "Display a subtle banner when your phone triggers an action",
                &mut notifications,
            ),
        ] {
            let start = egui::pos2(rect.left() + 18., rect.top() + 14. + index as f32 * 60.);
            ui.painter()
                .text(start, Align2::LEFT_TOP, title, theme::medium(13.5), p.text);
            ui.painter().text(
                start + egui::vec2(0., 18.),
                Align2::LEFT_TOP,
                detail,
                egui::FontId::proportional(11.5),
                p.secondary,
            );
            let toggle = Rect::from_min_size(
                egui::pos2(rect.right() - 60., start.y + 4.),
                egui::vec2(42., 24.),
            );
            let mut control = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("preference", index))
                    .max_rect(toggle),
            );
            if switch(&mut control, value, p).changed() {
                if index == 0 {
                    self.send(json!({"command":"setStartup","enabled":*value}));
                } else {
                    preferences["ShowNotifications"] = (*value).into();
                    self.send(json!({"command":"preferences","value":preferences}));
                }
            }
        }
    }
    fn quick_action(
        &self,
        ui: &mut Ui,
        p: Palette,
        icon: &str,
        title: &str,
        subtitle: &str,
    ) -> bool {
        let width = ui.available_width();
        let mut card = frame(p, egui::vec2(18., 14.), 8).begin(ui);
        {
            let ui = &mut card.content_ui;
            ui.set_width(width - 38.);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.;
                self.icon_tile(ui, p, icon);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.;
                    ui.label(RichText::new(title).font(theme::semi(13.5)));
                    text(ui, subtitle, 11.5, p.secondary);
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    glyph(ui, "\u{e76c}", 11., p.muted)
                });
            });
        }
        let response = card.allocate_space(ui);
        let response = ui
            .interact(response.rect, response.id, Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.hovered() {
            card.frame.fill = p.elevated;
            card.frame.stroke.color = p.control_border;
        }
        card.paint(ui);
        response.clicked()
    }
    pub(super) fn icon_tile(&self, ui: &mut Ui, p: Palette, icon: &str) {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(36., 36.), Sense::hover());
        ui.painter().rect_filled(rect, 6., p.subtle);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            icon,
            theme::symbol(16.),
            p.text,
        );
    }
    fn local_profile(&self, address: &str) -> &str {
        let host = address
            .trim_start_matches("https://")
            .split(':')
            .next()
            .unwrap_or("");
        self.snapshot["network"]["addresses"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|a| a["address"] == host)
            .and_then(|a| a["profile"].as_str())
            .unwrap_or("Private")
    }
    fn drawer(
        &mut self,
        ui: &mut Ui,
        body: Rect,
        p: Palette,
        page: usize,
        opacity: f32,
        interactive: bool,
    ) {
        let width = match page {
            1 => 390.0_f32,
            2 => 400.,
            _ => 450.,
        }
        .min(body.width());
        let backdrop =
            Rect::from_min_max(body.min, egui::pos2(body.right() - width, body.bottom()));
        // Register an Area so wheel hit testing sees the same layer as the widgets.
        // Foreground remains reserved for dropdowns and password modals.
        egui::Area::new(egui::Id::new("drawer-layer"))
            .order(egui::Order::Middle)
            .fixed_pos(body.min)
            .default_size(body.size())
            .constrain(false)
            .movable(false)
            .fade_in(false)
            .sense(Sense::hover())
            .show(ui.ctx(), |overlay| {
                overlay.set_min_size(body.size());
                if !interactive {
                    overlay.disable();
                }
                overlay.set_opacity(opacity);
                overlay.painter().rect_filled(body, 0., p.backdrop);
                overlay.interact(
                    body,
                    egui::Id::new("block-dashboard"),
                    Sense::click_and_drag(),
                );
                if overlay
                    .interact(backdrop, egui::Id::new("dismiss-drawer"), Sense::click())
                    .clicked()
                {
                    self.page = 0;
                    return;
                }
                let panel =
                    Rect::from_min_max(egui::pos2(body.right() - width, body.top()), body.max)
                        .translate(egui::vec2(40. * (1. - opacity), 0.));
                overlay.painter().rect_filled(
                    panel,
                    egui::CornerRadius {
                        nw: 16,
                        ne: 0,
                        sw: 16,
                        se: 0,
                    },
                    p.card,
                );
                let padding = if page == 2 { 26. } else { 28. };
                let content_rect = panel.shrink2(egui::vec2(padding, padding));
                let mut content = overlay.new_child(
                    egui::UiBuilder::new()
                        .max_rect(content_rect)
                        .layout(Layout::top_down(Align::Min)),
                );
                theme::scroller(&mut content, p);
                if matches!(page, 1 | 3) {
                    egui::ScrollArea::vertical()
                        .id_salt(("drawer-scroll", page))
                        .auto_shrink([false, false])
                        .show(&mut content, |ui| {
                            theme::scroll_content(ui, p);
                            // Keep a separate gutter between cards and the scrollbar.
                            ui.set_width((ui.available_width() - 12.).max(100.));
                            self.drawer_heading(ui, p, page);
                            if page == 1 {
                                self.pairing(ui);
                            } else {
                                self.configure(ui);
                            }
                        });
                } else {
                    self.drawer_heading(&mut content, p, page);
                    egui::ScrollArea::vertical()
                        .id_salt(("drawer-scroll", page))
                        .auto_shrink([false, false])
                        .show(&mut content, |ui| {
                            theme::scroll_content(ui, p);
                            // Keep a separate gutter between cards and the scrollbar.
                            ui.set_width((ui.available_width() - 12.).max(100.));
                            if page == 2 {
                                self.activity(ui, p);
                            } else {
                                self.about(ui);
                            }
                        });
                }
            });
    }
    fn drawer_heading(&mut self, content: &mut Ui, p: Palette, page: usize) {
        let title = match page {
            1 => "Pair a Phone",
            2 => "Activity Log",
            4 => "About TapMyPC",
            _ => "Configure",
        };
        content.horizontal(|ui| {
            if page == 4 {
                if ui
                    .scope(|ui| {
                        ui.spacing_mut().button_padding = egui::vec2(10., 5.);
                        ui.button(if self.about_detail.is_some() {
                            "‹  About TapMyPC"
                        } else {
                            "‹  Configure"
                        })
                        .clicked()
                    })
                    .inner
                {
                    if self.about_detail.is_some() {
                        self.about_detail = None;
                    } else {
                        self.page = 3;
                    }
                }
            } else {
                ui.label(RichText::new(title).font(theme::semi(19.)));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_sized(
                        [30., 30.],
                        egui::Button::new(RichText::new("\u{e8bb}").font(theme::symbol(10.)))
                            .frame(false),
                    )
                    .on_hover_text("Close panel")
                    .clicked()
                {
                    self.page = 0;
                }
            });
        });
        if page == 4 {
            content.add_space(2.);
            content.label(
                RichText::new(self.about_detail.unwrap_or("About TapMyPC")).font(theme::semi(19.)),
            );
        }
        content.add_space(if page == 2 { 2. } else { 14. });
        if page == 2 {
            text(
                content,
                "Real-time history of remote commands",
                12.,
                p.secondary,
            );
            content.add_space(14.);
        }
    }
    fn activity(&mut self, ui: &mut Ui, p: Palette) {
        let events = self.snapshot["activity"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if events.is_empty() {
            ui.add_space(55.);
            ui.vertical_centered(|ui| {
                glyph(ui, "\u{e81c}", 28., p.muted);
                ui.add_space(12.);
                ui.label(RichText::new("No recent commands").font(theme::semi(14.)));
                text(
                    ui,
                    "Commands triggered from your phone will be logged here.",
                    12.,
                    p.secondary,
                );
            });
        }
        for event in events {
            frame(p, egui::vec2(14., 12.), 8)
                .fill(p.elevated)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let phase = event["phase"].as_str().unwrap_or("");
                        let phase_width = ui
                            .painter()
                            .layout_no_wrap(
                                phase.into(),
                                egui::FontId::proportional(10.5),
                                p.secondary,
                            )
                            .size()
                            .x
                            + 18.;
                        let width =
                            ui.available_width() - phase_width - ui.spacing().item_spacing.x;
                        ui.allocate_ui_with_layout(
                            egui::vec2(width, 0.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_min_width(width);
                                ui.label(
                                    RichText::new(event["message"].as_str().unwrap_or(""))
                                        .font(theme::medium(13.)),
                                );
                            },
                        );
                        frame(p, egui::vec2(8., 3.), 6)
                            .fill(p.subtle)
                            .show(ui, |ui| {
                                ui.set_min_width(phase_width - 18.);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(phase).size(10.5).color(p.secondary),
                                    )
                                    .wrap_mode(egui::TextWrapMode::Extend),
                                );
                            });
                    });
                });
            ui.add_space(8.);
        }
    }
}

fn resize_grip(ctx: &egui::Context, rect: Rect) {
    use egui::ResizeDirection::*;
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let Some(pos) = ctx.pointer_hover_pos().filter(|pos| rect.contains(*pos)) else {
        return;
    };
    let left = pos.x < rect.left() + 6.;
    let right = pos.x > rect.right() - 6.;
    let top = pos.y < rect.top() + 6.;
    let bottom = pos.y > rect.bottom() - 6.;
    let direction = match (left, right, top, bottom) {
        (true, _, true, _) => Some(NorthWest),
        (true, _, _, true) => Some(SouthWest),
        (_, true, true, _) => Some(NorthEast),
        (_, true, _, true) => Some(SouthEast),
        (true, _, _, _) => Some(West),
        (_, true, _, _) => Some(East),
        (_, _, true, _) => Some(North),
        (_, _, _, true) => Some(South),
        _ => None,
    };
    if let Some(direction) = direction {
        ctx.set_cursor_icon(match direction {
            North | South => egui::CursorIcon::ResizeVertical,
            East | West => egui::CursorIcon::ResizeHorizontal,
            NorthEast | SouthWest => egui::CursorIcon::ResizeNeSw,
            _ => egui::CursorIcon::ResizeNwSe,
        });
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
        }
    }
}

impl Dashboard {
    pub(super) fn local_summary(&self) -> String {
        let network = &self.snapshot["network"]["snapshot"];
        if let Some(address) = network["localAddress"].as_str() {
            format!(
                "Local network ready · {} · {} · {address}",
                network["localAdapterKind"].as_str().unwrap_or("Wi-Fi"),
                self.local_profile(address)
            )
        } else if self.snapshot["network"]["options"]["enabled"] == true {
            "Waiting for an approved network".into()
        } else {
            "Connections stopped".into()
        }
    }
}

impl Dashboard {
    pub(super) fn remote_summary(&self) -> String {
        let service = &self.remote_desktop;
        if service["configured"] != true {
            "View and control this PC from your phone".into()
        } else if let Some(viewer) = self.snapshot["remoteDesktopViewer"].as_str() {
            format!("Connected · {viewer}")
        } else if service["running"] == false {
            "Service stopped".into()
        } else if service["hasLocalListener"] == false {
            "Capture service unavailable".into()
        } else if self.snapshot["network"]["snapshot"]["localAddress"].is_null()
            && self.snapshot["network"]["snapshot"]["tailscaleAddress"].is_null()
        {
            "TapMyPC connections unavailable".into()
        } else {
            "Ready · No viewer".into()
        }
    }
}
