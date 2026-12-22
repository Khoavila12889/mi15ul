use eframe::egui;
use std::{
    collections::HashMap,
    io::{Read, Write},
    process::Command,
};

type Entries = HashMap<String, (String, egui::ColorImage)>;
#[derive(Default)]
pub(super) struct Icons {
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
    pub fn draw(&mut self, ui: &mut egui::Ui, id: &str) {
        let size = egui::Vec2::splat(34.);
        if let Some((_, img)) = self.entries.get(id) {
            let tex = self
                .textures
                .entry(id.into())
                .or_insert_with(|| ui.ctx().load_texture(id, img.clone(), Default::default()));
            ui.image((tex.id(), size));
        } else {
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            ui.painter()
                .rect_filled(rect, 8., ui.visuals().faint_bg_color);
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                id.rsplit('.')
                    .next()
                    .unwrap_or(id)
                    .chars()
                    .take(2)
                    .collect::<String>()
                    .to_uppercase(),
                egui::FontId::proportional(14.),
                ui.visuals().text_color(),
            );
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
    #[ignore = "requires a connected Android device"]
    fn device_icons() {
        let entries = fetch(&std::env::var("ANDROID_SERIAL").unwrap()).unwrap();
        assert!(entries.contains_key("android"));
    }
}
