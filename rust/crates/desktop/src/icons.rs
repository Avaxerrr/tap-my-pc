//! The same alpha-mask artwork as the WPF application, loaded only by the GUI.
use eframe::egui;
pub fn app_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../../../../assets/desktop/TapMyPC.ico");
    let count = u16::from_le_bytes(bytes.get(4..6)?.try_into().ok()?);
    for index in (0..count as usize).rev() {
        let record = bytes.get(6 + 16 * index..22 + 16 * index)?;
        let size = u32::from_le_bytes(record[8..12].try_into().ok()?) as usize;
        let offset = u32::from_le_bytes(record[12..16].try_into().ok()?) as usize;
        let Some(data) = bytes.get(offset..offset.checked_add(size)?) else {
            continue;
        };
        if !data.starts_with(b"\x89PNG") {
            continue;
        }
        let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().ok()?;
        let mut buffer = vec![0; reader.output_buffer_size()?];
        let info = reader.next_frame(&mut buffer).ok()?;
        if info.color_type == png::ColorType::Rgba {
            buffer.truncate(info.buffer_size());
            return Some(egui::IconData {
                rgba: buffer,
                width: info.width,
                height: info.height,
            });
        }
    }
    None
}
pub fn load(ctx: &egui::Context) -> std::collections::HashMap<&'static str, egui::TextureHandle> {
    let mut icons = std::collections::HashMap::new();
    for (name, bytes) in [
        (
            "Authorized phones",
            include_bytes!("../../../../assets/desktop/icons/authorized-phones.png").as_slice(),
        ),
        (
            "Connections",
            include_bytes!("../../../../assets/desktop/icons/connections.png").as_slice(),
        ),
        (
            "Remote Desktop",
            include_bytes!("../../../../assets/desktop/icons/remote-desktop.png").as_slice(),
        ),
        (
            "Quick launch shortcuts",
            include_bytes!("../../../../assets/desktop/icons/quick-launch-shortcuts.png")
                .as_slice(),
        ),
        (
            "Hardware monitoring",
            include_bytes!("../../../../assets/desktop/icons/hardware-monitoring.png").as_slice(),
        ),
        (
            "Tailscale",
            include_bytes!("../../../../assets/desktop/icons/Tailscale.png").as_slice(),
        ),
        (
            "Ethernet",
            include_bytes!("../../../../assets/desktop/icons/Ethernet.png").as_slice(),
        ),
    ] {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let Ok(mut reader) = decoder.read_info() else {
            continue;
        };
        let Some(size) = reader.output_buffer_size() else {
            continue;
        };
        let mut buffer = vec![0; size];
        let Ok(info) = reader.next_frame(&mut buffer) else {
            continue;
        };
        let channels = info.color_type.samples();
        let pixels = buffer[..info.buffer_size()]
            .chunks_exact(channels)
            .map(|p| {
                let alpha = match info.color_type {
                    png::ColorType::Rgba => p[3],
                    png::ColorType::GrayscaleAlpha => p[1],
                    _ => 255,
                };
                egui::Color32::from_rgba_unmultiplied(255, 255, 255, alpha)
            })
            .collect();
        icons.insert(
            name,
            ctx.load_texture(
                name,
                egui::ColorImage {
                    size: [info.width as usize, info.height as usize],
                    pixels,
                },
                egui::TextureOptions::LINEAR,
            ),
        );
    }
    icons
}
