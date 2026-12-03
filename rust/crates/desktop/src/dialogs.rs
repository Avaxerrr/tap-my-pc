//! On-demand presentation; all service, identity and diagnostic work uses owner IPC.
use super::{Dashboard, theme};
use eframe::egui::{self, RichText};
use serde_json::json;
use std::time::{Duration, Instant};
impl Dashboard {
    pub(super) fn show_dialogs(&mut self, ctx: &egui::Context) {
        let p = theme::palette(&self.snapshot["appearance"]);
        if let Some(operation) = self.viewer_pending_operation.clone() {
            egui::Modal::new(egui::Id::new("viewer-password"))
                .frame(egui::Frame::new().fill(p.background).stroke(egui::Stroke::new(1.,p.border)).inner_margin(22.))
                .show(ctx,|ui| {
                    ui.set_width(376.);
                    ui.label(RichText::new("Choose a viewer password").font(theme::semi(18.)));
                    ui.add_space(10.);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Viewer password").font(theme::medium(13.)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui| {
                            if ui.link("Generate password").clicked(){self.send(json!({"command":"generateViewerPassword"}));}
                        });
                    });
                    if ui.add(theme::input(&mut self.viewer_password).password(!self.viewer_reset_confirm).char_limit(8).desired_width(f32::INFINITY)).changed(){self.viewer_generated=false;}
                    theme::checkbox(ui,&mut self.viewer_reset_confirm,"Show password");
                    ui.label(RichText::new("Use 1–8 characters. English letters, numbers, and standard symbols are supported.").size(13.).color(p.secondary));
                    ui.add_space(10.);
                    let valid=(1..=8).contains(&self.viewer_password.len()) && self.viewer_password.bytes().all(|b|(32..=126).contains(&b));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui| {
                        if ui.scope(|ui| {theme::primary_style(ui,p);ui.add_enabled(valid && !self.busy,egui::Button::new(RichText::new("Continue").color(p.accent_foreground)).min_size(egui::vec2(106.,34.))).clicked()}).inner || valid && !self.busy && ui.input(|i|i.key_pressed(egui::Key::Enter)){self.begin_viewer_operation(&operation);self.viewer_pending_operation=None;}
                        if ui.add_sized([82.,34.],egui::Button::new("Cancel")).clicked() || ui.input(|i|i.key_pressed(egui::Key::Escape)){self.viewer_password.clear();self.viewer_pending_operation=None;}
                    });
                });
        }
        if let Some(password) = self.snapshot["viewerSetup"]["generatedPassword"]
            .as_str()
            .map(str::to_owned)
        {
            egui::Modal::new(egui::Id::new("generated-password")).frame(egui::Frame::new().fill(p.background).stroke(egui::Stroke::new(1.,p.border)).inner_margin(22.)).show(ctx,|ui| {
                ui.set_width(376.);
                ui.label(RichText::new("Your viewer password").font(theme::semi(18.)));
                ui.label("Enter it on your phone and select Remember for this PC.");
                ui.add_space(4.);
                ui.horizontal(|ui| {let mut value=password.as_str();ui.add(theme::input(&mut value).font(egui::FontId::monospace(17.)));if ui.button("Copy").clicked(){ui.ctx().copy_text(password.clone());self.viewer_copy_feedback="Password copied.".into();}});
                ui.label(RichText::new(&self.viewer_copy_feedback).color(p.accent_text));
                ui.add_space(4.);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui| {if ui.button("Done").clicked() || ui.input(|i|i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Escape)){self.send(json!({"command":"dismissViewerPassword","id":self.snapshot["viewerSetup"]["id"]}));}});
            });
        }
        if self.diagnostics_open {
            if !self.busy
                && !self.diagnostics_hold
                && self.last_diagnostics.elapsed() >= Duration::from_secs(1)
            {
                self.last_diagnostics = Instant::now();
                self.send(json!({"command":"diagnostics","operation":"report"}));
            }
            ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("connection-diagnostics"),egui::ViewportBuilder::default().with_title("Connection diagnostics").with_inner_size([650.,620.]).with_min_inner_size([440.,360.]),|ctx,_| {
                if ctx.input(|i|i.viewport().close_requested()){self.diagnostics_open=false;}
                egui::CentralPanel::default().frame(egui::Frame::new().fill(p.background).inner_margin(20.)).show(ctx,|ui| {
                    ui.label(RichText::new("Connection diagnostics").font(theme::semi(20.)));
                    ui.add_space(6.);
                    ui.label(self.snapshot["network"]["snapshot"]["localAddress"].as_str().unwrap_or("Connections stopped"));
                    ui.label(RichText::new("If the PC shows no matching request, traffic may have failed before reaching it. Router or guest Wi-Fi isolation can block communication between devices. Check the address, firewall and VPN too; logs alone may not identify the cause.").size(11.).color(p.secondary));
                    let verbose=self.snapshot["diagnostics"]["verbose"]==true;
                    ui.label(RichText::new(if verbose{"Detailed recording is active"}else{"Detailed recording is off"}).color(p.accent_text));
                    if ui.button(if verbose{"Stop detailed recording"}else{"Record polling details for 15 minutes"}).clicked(){self.send(json!({"command":"diagnostics","operation":"toggleVerbose"}));}
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Refresh").clicked(){self.send(json!({"command":"diagnostics","operation":"report"}));}
                        if ui.button("Copy event summary").clicked(){ui.ctx().copy_text(self.diagnostics_report.clone());}
                        if ui.button("Copy full log").clicked(){ui.ctx().copy_text(format!("{}\nConnection state:\n{}",self.diagnostics_report,self.snapshot["network"]));}
                        if ui.button("Clear logs").clicked(){self.diagnostics_report.clear();self.send(json!({"command":"diagnostics","operation":"clear"}));}
                    });
                    ui.label(RichText::new("Live · updates every second").color(p.secondary));
                    let report=self.diagnostics_report.clone();
                    egui::ScrollArea::vertical().show(ui,|ui| {
                        let output=egui::TextEdit::multiline(&mut report.as_str()).font(egui::FontId::monospace(12.)).desired_width(f32::INFINITY).desired_rows(18).show(ui);
                        self.diagnostics_hold=output.response.has_focus() && output.cursor_range.is_some_and(|range|!range.is_empty());
                    });
                });
            });
        }
    }
}
