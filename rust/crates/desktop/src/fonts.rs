//! The same Inter weights as WPF, plus native system symbol glyphs.
use eframe::egui;
pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "Inter".into(),
        egui::FontData::from_static(include_bytes!(
            "../../../../assets/desktop/fonts/Inter_18pt-Regular.ttf"
        ))
        .into(),
    );
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "Inter".into());
    fonts.font_data.insert(
        "Inter SemiBold".into(),
        egui::FontData::from_static(include_bytes!(
            "../../../../assets/desktop/fonts/Inter_18pt-SemiBold.ttf"
        ))
        .into(),
    );
    fonts.families.insert(
        egui::FontFamily::Name("semibold".into()),
        vec!["Inter SemiBold".into(), "Inter".into()],
    );
    fonts.font_data.insert(
        "Inter Medium".into(),
        egui::FontData::from_static(include_bytes!(
            "../../../../assets/desktop/fonts/Inter_18pt-Medium.ttf"
        ))
        .into(),
    );
    fonts.families.insert(
        egui::FontFamily::Name("medium".into()),
        vec!["Inter Medium".into(), "Inter".into()],
    );
    let symbol_path = std::path::PathBuf::from(
        std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into()),
    )
    .join("Fonts/segmdl2.ttf");
    if let Ok(data) = std::fs::read(&symbol_path) {
        fonts.font_data.insert(
            "Windows symbols".into(),
            egui::FontData::from_owned(data).into(),
        );
        fonts.families.insert(
            egui::FontFamily::Name("symbols".into()),
            vec!["Windows symbols".into(), "Inter".into()],
        );
        fonts
            .families
            .get_mut(&egui::FontFamily::Proportional)
            .unwrap()
            .push("Windows symbols".into());
    } else {
        fonts.families.insert(
            egui::FontFamily::Name("symbols".into()),
            vec!["Inter".into()],
        );
    }
    if fonts.font_data.contains_key("Windows symbols") {
        for family in ["medium", "semibold"] {
            fonts
                .families
                .get_mut(&egui::FontFamily::Name(family.into()))
                .unwrap()
                .push("Windows symbols".into());
        }
    }
    if let Some(root) = symbol_path.parent()
        && let Ok(data) = std::fs::read(root.join("consola.ttf"))
    {
        fonts.font_data.insert(
            "Windows monospace".into(),
            egui::FontData::from_owned(data).into(),
        );
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .insert(0, "Windows monospace".into());
    }
    ctx.set_fonts(fonts);
}
