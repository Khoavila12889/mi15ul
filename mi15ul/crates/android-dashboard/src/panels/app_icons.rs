use eframe::egui;
use std::{
    collections::HashMap,
    io::{Read, Write},
    process::Command,
};

type Entries = HashMap<String, (String, egui::ColorImage)>;
#[derive(Default)]
pub(crate) struct Icons {
    device: Option<String>,
    rx: Option<crossbeam_channel::Receiver<Entries>>,
    entries: Entries,
    textures: HashMap<String, egui::TextureHandle>,
}
impl Icons {
    pub fn update(&mut self, ui: &mut egui::Ui, serial: Option<&str>) {
        if self.device.as_deref() != serial {
            *self = Self::default();
            if let Some(id) = serial {
                self.device = Some(id.into());
                let id = id.to_owned();
                let (tx, rx) = crossbeam_channel::bounded(1);
                self.rx = Some(rx);
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let _ = tx.send(fetch(&id).unwrap_or_default());
                    ctx.request_repaint();
                });
            }
        }
        if let Some(rx) = &self.rx {
            if let Ok(entries) = rx.try_recv() {
                self.entries = entries;
                self.rx = None;
            } else {
                ui.small("Đang tải tên và biểu tượng…");
            }
        }
        if serial.is_some()
            && self.rx.is_none()
            && self.entries.is_empty()
            && ui.button("Không tải được biểu tượng · Thử lại").clicked()
        {
            self.device = None;
        }
    }
    pub fn name(&self, id: &str) -> Option<&str> {
        self.entries
            .get(id)
            .map(|x| x.0.as_str())
            .filter(|s| !s.is_empty())
    }

    pub fn draw(&mut self, ui: &mut egui::Ui, id: &str, group: &str, title: &str) {
        let size = egui::Vec2::splat(32.);
        if let Some((_, img)) = self
            .entries
            .get(id)
            .filter(|(_, img)| img.pixels.iter().any(|pixel| pixel.a() != 0))
        {
            let tex = self
                .textures
                .entry(id.into())
                .or_insert_with(|| ui.ctx().load_texture(id, img.clone(), Default::default()));
            ui.add(egui::Image::new((tex.id(), size)).corner_radius(6));
            return;
        }
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let p = ui.painter();
        let c = rect.center();
        let at = |x, y| c + egui::vec2(x, y);
        use crate::theme::colors;
        let color = match group {
            "Game" => colors::ACCENT_PURPLE,
            "Quảng cáo/Theo dõi" => colors::ACCENT_AMBER,
            _ => colors::ACCENT_CYAN,
        };
        p.rect_filled(rect, 7., color.linear_multiply(0.14));
        let stroke = egui::Stroke::new(2., color);
        match group {
            "Game" => {
                p.rect_filled(rect.shrink2(egui::vec2(5., 9.)), 6., color);
                let ink = ui.visuals().extreme_bg_color;
                for (x, y) in [(3., 0.), (0., 3.)] {
                    p.line_segment(
                        [at(-5. - x, -y), at(-5. + x, y)],
                        egui::Stroke::new(1.8, ink),
                    );
                }
                for (x, y) in [(4., 1.), (7., -2.)] {
                    p.circle_filled(at(x, y), 1.5, ink);
                }
            }
            "Hệ thống" => {
                p.circle_stroke(c, 6., egui::Stroke::new(4., color));
                for n in 0..8 {
                    let dir = egui::Vec2::angled(n as f32 * std::f32::consts::FRAC_PI_4);
                    p.line_segment([c + dir * 7., c + dir * 10.], egui::Stroke::new(3., color));
                }
            }
            "Quảng cáo/Theo dõi" => {
                p.add(egui::Shape::closed_line(
                    vec![at(0., -10.), at(11., 9.), at(-11., 9.)],
                    stroke,
                ));
                p.line_segment([at(0., -4.), at(0., 2.)], stroke);
                p.circle_filled(at(0., 5.), 1.2, color);
            }
            "Tài nguyên" => {
                for y in [-4., 1., 6.] {
                    p.add(egui::Shape::line(
                        vec![at(-10., y), at(0., y + 4.), at(10., y)],
                        stroke,
                    ));
                }
            }
            _ => {
                p.text(
                    c,
                    egui::Align2::CENTER_CENTER,
                    title.chars().take(2).collect::<String>().to_uppercase(),
                    egui::FontId::proportional(14.),
                    color,
                );
            }
        }
    }
}

fn fetch(serial: &str) -> Option<Entries> {
    let bin = adb_client::apk::resolve_adb(None);
    let adb = || {
        let mut c = Command::new(&bin);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x08000000);
        }
        c.args(["-s", serial]);
        c
    };
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    let file = format!("dashboard-icons-{nonce}.jar");
    let local = std::env::temp_dir().join(&file);
    let remote = format!("/data/local/tmp/{file}");
    let mut f = std::fs::File::create_new(&local).ok()?;
    let written = f.write_all(include_bytes!("../../../../themes/app-icons.jar"));
    drop(f);
    let pushed = written.and_then(|_| adb().arg("push").arg(&local).arg(&remote).output());
    let _ = std::fs::remove_file(local);
    if !pushed.ok()?.status.success() {
        return None;
    }
    let script = format!(
        "chmod 444 {remote} && CLASSPATH={remote} timeout 45 app_process /system/bin AppIcons; rm -f {remote}"
    );
    let output = adb().args(["exec-out", &script]).output().ok()?;
    parse(&output.stdout)
}

fn parse(mut data: &[u8]) -> Option<Entries> {
    fn field(data: &mut &[u8]) -> Option<String> {
        let mut len = [0; 2];
        data.read_exact(&mut len).ok()?;
        let bytes = data.split_off(..usize::from(u16::from_be_bytes(len)))?;
        Some(String::from_utf8_lossy(bytes).replace(['\n', '\r'], " "))
    }
    let mut result = Entries::new();
    while !data.is_empty() {
        let id = field(&mut data)?;
        let name = field(&mut data)?;
        let rgba = data.split_off(..6400)?;
        result.insert(
            id,
            (
                name,
                egui::ColorImage::from_rgba_unmultiplied([40, 40], rgba),
            ),
        );
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_label_and_rejects_short_image() {
        let mut data = vec![0, 1, b'x', 0, 3, b'A', b'p', b'p'];
        assert!(parse(&data).is_none());
        data.extend([255; 6400]);
        let icons = Icons {
            entries: parse(&data).unwrap(),
            ..Default::default()
        };
        assert_eq!(icons.name("x"), Some("App"));
    }
    #[test]
    fn reuse_texture_and_reset_on_disconnect() {
        let ctx = egui::Context::default();
        let mut icons = Icons {
            device: Some("test".into()),
            ..Default::default()
        };
        icons.entries.insert(
            "test.app".into(),
            (
                "Tên ứng dụng".into(),
                egui::ColorImage::new([40, 40], egui::Color32::WHITE),
            ),
        );
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for _ in 0..2 {
                    icons.update(ui, Some("test"));
                    icons.draw(ui, "test.app", "Game", "Tên ứng dụng");
                }
                assert_eq!(icons.textures.len(), 1);
                for group in [
                    "Game",
                    "Hệ thống",
                    "Quảng cáo/Theo dõi",
                    "Tài nguyên",
                    "Người dùng",
                ] {
                    icons.draw(ui, "missing", group, "Ví dụ");
                }
                assert_eq!(icons.textures.len(), 1);
                icons.update(ui, None);
                assert!(icons.entries.is_empty() && icons.textures.is_empty());
            });
        });
    }
    #[test]
    #[ignore = "requires a connected Android device"]
    fn device_icons() {
        let entries = fetch(&std::env::var("ANDROID_SERIAL").unwrap()).unwrap();
        assert!(entries.contains_key("android"));
    }
}
