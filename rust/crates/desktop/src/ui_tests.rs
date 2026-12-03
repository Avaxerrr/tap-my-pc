use super::*;
fn dashboard() -> (egui::Context, Dashboard) {
    let ctx = egui::Context::default();
    let mut app = Dashboard::new(
        r"\\.\pipe\TapMyPC-rust-headless-test".into(),
        ctx.clone(),
        None,
        None,
        json!({"host":{"version":"0.20.0+58"},"appearance":{"Theme":"Plum","Accent":"Amber"},"clients":[],"network":{"options":{"enabled":true,"port":45831,"selected":"auto","tailscale":true,"bluetooth":true},"snapshot":{"localAddress":"https://192.0.2.10:45831"}},"startup":{"enabled":false},"preferences":{"ShowNotifications":true},"activity":[]}),
    );
    app.offline = true;
    (ctx, app)
}
#[test]
fn first_pass_uses_saved_appearance_and_inter_fonts_without_a_warmup_frame() {
    use egui::{Color32, FontFamily, FontId, TextStyle};
    for (theme, background) in [
        ("Dark", Color32::from_rgb(11, 12, 14)),
        ("Light", Color32::from_rgb(238, 241, 246)),
        ("Midnight", Color32::from_rgb(11, 19, 37)),
        ("Forest", Color32::from_rgb(12, 24, 19)),
        ("Plum", Color32::from_rgb(26, 16, 32)),
    ] {
        let ctx = egui::Context::default();
        let mut app = Dashboard::new(
            r"\\.\pipe\TapMyPC-rust-headless-test".into(),
            ctx.clone(),
            None,
            None,
            json!({"appearance":{"Theme":theme,"Accent":"Amber"},"clients":[]}),
        );
        app.offline = true;
        let first = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(680., 640.),
                )),
                ..Default::default()
            },
            |ctx| {
                let style = ctx.style();
                assert_eq!(style.visuals.panel_fill, background, "first {theme} pass");
                assert_eq!(
                    style.text_styles[&TextStyle::Body],
                    FontId::proportional(13.)
                );
                assert_eq!(style.text_styles[&TextStyle::Button], theme::medium(13.));
                assert_eq!(style.text_styles[&TextStyle::Heading], theme::semi(19.));
                ctx.fonts(|fonts| {
                    let definitions = fonts.lock().fonts.definitions().clone();
                    for (family, face) in [
                        (FontFamily::Proportional, "Inter"),
                        (FontFamily::Name("medium".into()), "Inter Medium"),
                        (FontFamily::Name("semibold".into()), "Inter SemiBold"),
                    ] {
                        assert_eq!(definitions.families[&family][0], face);
                        assert!(fonts.has_glyphs(&FontId::new(13., family), "TapMyPC · Configure"));
                    }
                    if definitions.font_data.contains_key("Windows symbols") {
                        assert!(fonts.has_glyphs(&theme::symbol(10.), "\u{e70d}\u{e70e}"));
                    }
                });
                app.render_shell(ctx);
            },
        );
        assert_eq!(surface_color(&first, egui::pos2(20., 610.)), background);
    }
}
fn render(ctx: &egui::Context, app: &mut Dashboard, events: Vec<egui::Event>) {
    let _ = ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(680., 640.),
            )),
            events,
            ..Default::default()
        },
        |ctx| app.render_shell(ctx),
    );
}
fn click(ctx: &egui::Context, app: &mut Dashboard, pos: egui::Pos2) {
    render(ctx, app, vec![egui::Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        render(
            ctx,
            app,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            }],
        );
    }
}
#[test]
fn connection_button_sends_owner_command_and_preserves_other_choices() {
    let (ctx, mut app) = dashboard();
    render(&ctx, &mut app, vec![]);
    click(&ctx, &mut app, egui::pos2(550., 160.));
    let command = app
        .sent
        .iter()
        .find(|c| c["command"] == "configureNetwork")
        .expect("connection button must dispatch");
    assert_eq!(command["options"]["enabled"], false);
    assert_eq!(command["options"]["port"], 45831);
    assert_eq!(command["options"]["tailscale"], true);
    assert_eq!(command["options"]["bluetooth"], true);
}
#[test]
fn drawer_blocks_background_controls_and_backdrop_dismisses() {
    let (ctx, mut app) = dashboard();
    render(&ctx, &mut app, vec![]);
    click(&ctx, &mut app, egui::pos2(480., 26.));
    assert_eq!(app.page, 3);
    render(&ctx, &mut app, vec![]);
    app.sent.clear();
    // The underlying Start/Stop button occupies this point behind Configure.
    click(&ctx, &mut app, egui::pos2(550., 160.));
    assert!(!app.sent.iter().any(|c| c["command"] == "configureNetwork"));
    click(&ctx, &mut app, egui::pos2(100., 300.));
    assert_eq!(app.page, 0);
}
#[test]
fn about_escape_returns_to_configure_before_closing_drawer() {
    let (ctx, mut app) = dashboard();
    app.page = 4;
    let escape = || egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    };
    render(&ctx, &mut app, vec![escape()]);
    assert_eq!(app.page, 3);
    render(
        &ctx,
        &mut app,
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Default::default(),
        }],
    );
    render(&ctx, &mut app, vec![escape()]);
    assert_eq!(app.page, 0);
}

#[test]
fn about_details_escape_returns_to_overview() {
    let (ctx, mut app) = dashboard();
    app.page = 4;
    app.about_detail = Some("Setup guide");
    render(
        &ctx,
        &mut app,
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }],
    );
    assert_eq!(app.page, 4);
    assert_eq!(app.about_detail, None);
}

#[test]
fn activity_phase_pill_keeps_the_complete_phase_on_one_line() {
    let (ctx, mut app) = dashboard();
    ctx.set_pixels_per_point(1.25);
    app.page = 2;
    app.snapshot["activity"] = json!([{"message":"Volume set to 50%.","phase":"Succeeded"}]);
    render(&ctx, &mut app, vec![]);
    let output = ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(680., 640.),
            )),
            ..Default::default()
        },
        |ctx| app.render_shell(ctx),
    );
    let phases: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == "Succeeded" => {
                Some(text.galley.rows.len())
            }
            _ => None,
        })
        .collect();
    assert_eq!(phases, vec![1]);
}

fn output(ctx: &egui::Context, app: &mut Dashboard, dialogs: bool) -> egui::FullOutput {
    ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(680., 640.),
            )),
            ..Default::default()
        },
        |ctx| {
            app.render_shell(ctx);
            if dialogs {
                app.show_dialogs(ctx);
            }
        },
    )
}
fn text_position(output: &egui::FullOutput, label: &str) -> egui::Pos2 {
    output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == label => {
                Some(text.pos + text.galley.size() / 2.)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("Visible label missing: {label}"))
}
#[test]
fn generated_password_modal_paints_above_configure() {
    let (ctx, mut app) = dashboard();
    app.page = 3;
    app.snapshot["viewerSetup"] =
        json!({"generatedPassword":"Preview1","id":"00000000-0000-0000-0000-000000000001"});
    let _ = output(&ctx, &mut app, true);
    let result = output(&ctx, &mut app, true);
    let index = |label: &str| {
        result.shapes.iter().position(|shape|matches!(&shape.shape,egui::Shape::Text(text) if text.galley.job.text==label)).expect("modal and drawer must both render")
    };
    assert!(index("Your viewer password") > index("Configure"));
}
#[test]
fn appearance_dropdown_can_select_a_theme_above_the_drawer() {
    let (ctx, mut app) = dashboard();
    app.page = 3;
    let _ = output(&ctx, &mut app, false);
    let result = output(&ctx, &mut app, false);
    click(&ctx, &mut app, text_position(&result, "Plum"));
    let result = output(&ctx, &mut app, false);
    click(&ctx, &mut app, text_position(&result, "Forest"));
    assert!(
        app.sent
            .iter()
            .any(|c| c["command"] == "appearance" && c["value"]["Theme"] == "Forest")
    );
}

#[test]
fn remote_card_preserves_csharp_service_and_viewer_statuses() {
    let (_, mut app) = dashboard();
    app.remote_desktop = json!({"configured":true,"running":true,"hasLocalListener":true});
    assert_eq!(app.remote_summary(), "Ready · No viewer");
    app.remote_desktop["running"] = false.into();
    assert_eq!(app.remote_summary(), "Service stopped");
    app.remote_desktop["running"] = true.into();
    app.remote_desktop["hasLocalListener"] = false.into();
    assert_eq!(app.remote_summary(), "Capture service unavailable");
    app.remote_desktop["hasLocalListener"] = true.into();
    app.snapshot["network"]["snapshot"] = Value::Null;
    assert_eq!(app.remote_summary(), "TapMyPC connections unavailable");
    app.snapshot["remoteDesktopViewer"] = "Preview phone".into();
    assert_eq!(app.remote_summary(), "Connected · Preview phone");
    app.remote_desktop["configured"] = false.into();
    assert_eq!(
        app.remote_summary(),
        "View and control this PC from your phone"
    );
}

#[test]
fn mouse_wheel_scrolls_each_overflowing_drawer() {
    for page in [1, 2, 3, 4] {
        let (ctx, mut app) = dashboard();
        app.page = page;
        app.message = "Connection detail requiring additional scrolling. ".repeat(16);
        app.snapshot["invitation"] = json!({"code":"123456"});
        app.snapshot["pairingQr"] = "tapmypc://test".into();
        app.snapshot["activity"] = json!(
            (0..30)
                .map(|index| json!({"message":format!("Remote command {index}"), "phase":"Succeeded"}))
                .collect::<Vec<_>>()
        );
        if page == 4 {
            app.about_detail = Some("Third-party licenses");
            app.notices.text = "License details\n".repeat(100);
        }
        for _ in 0..3 {
            render(&ctx, &mut app, vec![]);
        }
        let before = output(&ctx, &mut app, false);
        let label = match page {
            1 => "Pair a Phone".to_owned(),
            2 => "Remote command 3".to_owned(),
            3 => "Configure".to_owned(),
            _ => app.notices.text.clone(),
        };
        // The dashboard has buttons with the same titles: inspect the drawer's last match.
        let position = |out: &egui::FullOutput| {
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == label => Some(t.pos.y),
                    _ => None,
                })
                .next_back()
                .unwrap_or_else(|| panic!("Missing drawer text for page {page}"))
        };
        let before_y = position(&before);
        render(
            &ctx,
            &mut app,
            vec![
                egui::Event::PointerMoved(egui::pos2(580., 350.)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0., -16.),
                    modifiers: Default::default(),
                },
            ],
        );
        let after = output(&ctx, &mut app, false);
        let after_y = position(&after);
        assert!(
            after_y < before_y - 1.,
            "drawer {page} ignored wheel: {before_y} -> {after_y}"
        );
    }
}

#[test]
fn expanded_settings_and_pairing_stay_inside_the_drawer_width() {
    for width in [330., 370., 390.] {
        for section in [
            "connections",
            "shortcuts",
            "advanced",
            "pairing",
            "remote",
            "phones",
            "appearance",
            "hardware",
        ] {
            let (ctx, mut app) = dashboard();
            ctx.memory_mut(|m| m.set_everything_is_visible(true));
            ctx.style_mut(|s| s.animation_time = 0.);
            app.snapshot["identity"] = json!({"fingerprint":"ABCDEF0123456789".repeat(4)});
            app.snapshot["address"] = "https://192.168.100.100:45831".into();
            app.snapshot["network"]["options"]["enabled"] = false.into();
            app.remote_desktop = json!({"installed":true,"configured":true,"running":true});
            app.snapshot["viewerSetup"] = json!({"available":true});
            let mut actual = 0.;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 2000.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            match section {
                                "connections" => app.connections(ui),
                                "shortcuts" => Dashboard::card(ui, |ui| app.shortcuts(ui)),
                                "advanced" => Dashboard::card(ui, |ui| app.advanced(ui)),
                                "pairing" => app.pairing(ui),
                                "remote" => Dashboard::card(ui, |ui| app.remote_settings(ui)),
                                "phones" => Dashboard::card(ui, |ui| app.authorized_phones(ui)),
                                "appearance" => Dashboard::card(ui, |ui| app.appearance(ui)),
                                _ => Dashboard::card(ui, |ui| app.hardware_monitoring(ui)),
                            }
                            actual = ui.min_rect().width();
                        });
                },
            );
            assert!(
                actual <= width + 1.,
                "{section} expanded {width} to {actual}"
            );
        }
    }
}

fn surface_color(output: &egui::FullOutput, pos: egui::Pos2) -> egui::Color32 {
    fn collect(shape: &egui::Shape, pos: egui::Pos2, found: &mut Vec<(f32, egui::Color32)>) {
        match shape {
            egui::Shape::Rect(r)
                if r.rect.contains(pos) && r.fill != egui::Color32::TRANSPARENT =>
            {
                found.push((r.rect.area(), r.fill))
            }
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, pos, found);
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    for shape in &output.shapes {
        collect(&shape.shape, pos, &mut found);
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.first().expect("control surface").1
}
#[test]
fn primary_header_and_quick_card_change_color_on_hover_without_dispatching() {
    for target in ["primary", "header", "quick"] {
        let (ctx, mut app) = dashboard();
        render(&ctx, &mut app, vec![]);
        let before = output(&ctx, &mut app, false);
        let pos = match target {
            "primary" => egui::pos2(550., 160.),
            "header" => egui::pos2(480., 26.),
            _ => text_position(&before, "Pair a Phone"),
        };
        let base = surface_color(&before, pos);
        render(&ctx, &mut app, vec![egui::Event::PointerMoved(pos)]);
        let after = output(&ctx, &mut app, false);
        assert_ne!(
            base,
            surface_color(&after, pos),
            "{target} missing hover feedback"
        );
        assert!(app.sent.is_empty(), "hover must not dispatch a command");
    }
}
#[test]
fn shared_fields_match_button_height_and_compact_corner_radius() {
    let (ctx, _) = dashboard();
    let mut value = String::new();
    let mut field = egui::Rect::NOTHING;
    let mut button = egui::Rect::NOTHING;
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                field = ui
                    .scope(|ui| {
                        ui.add(theme::input(&mut value).desired_width(100.));
                    })
                    .response
                    .rect;
                button = ui.button("Add URL").rect;
            });
            assert_eq!(
                ui.visuals().widgets.inactive.corner_radius,
                egui::CornerRadius::same(4)
            );
        });
    });
    assert!(
        (field.height() - button.height()).abs() <= 1.,
        "field {field:?}, button {button:?}"
    );
    assert!((field.center().y - button.center().y).abs() <= 1.);
}
#[test]
fn expanded_cards_keep_a_gutter_before_the_scrollbar() {
    let (ctx, mut app) = dashboard();
    app.page = 3;
    app.snapshot["_render"] = json!({"expandAll":true});
    for _ in 0..4 {
        render(&ctx, &mut app, vec![]);
    }
    let out = output(&ctx, &mut app, false);
    let mut card_right = 0.0_f32;
    let mut bar_left = f32::INFINITY;
    for shape in &out.shapes {
        if let egui::Shape::Rect(r) = &shape.shape {
            if r.rect.left() > 250.
                && r.rect.width() > 300.
                && r.rect.width() < 400.
                && r.fill == theme::palette(&app.snapshot["appearance"]).card
            {
                card_right = card_right.max(r.rect.right());
            }
            if r.rect.width() <= 6.1 && r.rect.left() > 600. && r.rect.height() > 20. {
                bar_left = bar_left.min(r.rect.left());
            }
        }
    }
    assert!(
        card_right > 0. && bar_left.is_finite(),
        "missing expanded card or scrollbar"
    );
    assert!(
        bar_left - card_right >= 12.,
        "card {card_right}, scrollbar {bar_left}"
    );
}

#[test]
fn selected_header_uses_the_subtle_accent_surface() {
    let (ctx, mut app) = dashboard();
    app.page = 3;
    render(&ctx, &mut app, vec![]);
    let out = output(&ctx, &mut app, false);
    assert_eq!(
        surface_color(&out, egui::pos2(480., 26.)),
        theme::palette(&app.snapshot["appearance"]).accent_soft
    );
}

#[test]
fn adapter_port_and_refresh_share_the_same_vertical_center() {
    let (ctx, mut app) = dashboard();
    app.snapshot["_render"] = json!({"expandAll":true});
    app.snapshot["network"]["options"]["enabled"] = false.into();
    let result = ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(390., 1000.),
            )),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.connections(ui));
        },
    );
    let adapter = text_position(&result, "Automatic (recommended)").y;
    let port = text_position(&result, "45831").y;
    let refresh = text_position(&result, "Refresh").y;
    assert!(
        (adapter - port).abs() <= 1. && (port - refresh).abs() <= 1.,
        "adapter={adapter}, port={port}, refresh={refresh}"
    );
}

#[test]
fn all_window_caption_buttons_have_the_csharp_hover_surface() {
    for icon in ["\u{e921}", "\u{e922}", "\u{e8bb}"] {
        let (ctx, mut app) = dashboard();
        render(&ctx, &mut app, vec![]);
        let before = output(&ctx, &mut app, false);
        let pos = text_position(&before, icon);
        let base = surface_color(&before, pos);
        render(&ctx, &mut app, vec![egui::Event::PointerMoved(pos)]);
        let after = output(&ctx, &mut app, false);
        let expected = theme::palette(&app.snapshot["appearance"]).subtle;
        assert_eq!(
            surface_color(&after, pos),
            expected,
            "caption {icon} missing hover"
        );
        assert_ne!(base, expected);
        assert!(app.sent.is_empty());
    }
}

#[test]
fn firewall_status_uses_the_native_report_names() {
    for (coverage, label) in [
        ("Allowed", "Firewall access is ready"),
        ("Blocked", "Windows Firewall is blocking this connection"),
        ("Missing", "Firewall access needs setup"),
    ] {
        let (ctx, mut app) = dashboard();
        app.snapshot["firewall"] = json!({"available":true,"report":{"coverage":coverage}});
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(390., 1000.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.connections(ui));
            },
        );
        let _ = text_position(&out, label);
    }
}
#[test]
fn fixture_dashboard_explicitly_warns_that_native_controls_are_disabled() {
    let (ctx, mut app) = dashboard();
    app.snapshot["host"]["fixture"] = true.into();
    let out = output(&ctx, &mut app, false);
    let _ = text_position(
        &out,
        "Preview only · PC controls are disabled. Open the installed app to control this PC.",
    );
}
