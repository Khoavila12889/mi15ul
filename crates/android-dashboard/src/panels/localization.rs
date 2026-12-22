use super::advanced_tools::{command, reports_dir};
use crossbeam_channel::{Receiver, TryRecvError, bounded};
use eframe::egui;
use std::{path::PathBuf, process::Stdio};

enum Event {
    Picked(Option<PathBuf>),
    Done(String),
}

pub(super) struct Panel {
    apk: String,
    cli: String,
    theme: String,
    jar: String,
    check: bool,
    task: Option<Receiver<Event>>,
    status: String,
}

impl Default for Panel {
    fn default() -> Self {
        let root = std::env::current_exe()
            .ok()
            .and_then(|exe| {
                exe.ancestors()
                    .find(|p| p.ends_with("target"))
                    .and_then(|p| p.parent())
                    .map(PathBuf::from)
            })
            .unwrap_or_default();
        let local =
            root.join("tools/craft-anything-0.7.0-windows-x64-portable/craft-anything-cli.exe");
        let jar = std::env::var_os("JADX_MCP_JAR")
            .map(PathBuf::from)
            .or_else(|| {
                root.parent()
                    .map(|p| p.join("jadx-headless-mcp/build/libs/jadx-headless-mcp-0.8.0-all.jar"))
            })
            .unwrap_or_default();
        let theme = adb_client::hyperos::resolve_themes_dir().join("MTZOS4.mtz");
        let theme = if theme.is_file() {
            theme
        } else {
            root.join("themes/MTZOS4.mtz")
        };
        Self {
            apk: String::new(),
            cli: if root.is_absolute() && local.is_file() {
                local.display().to_string()
            } else {
                "craft-anything-cli".into()
            },
            theme: theme.display().to_string(),
            jar: jar.display().to_string(),
            check: jar.is_file(),
            task: None,
            status: String::new(),
        }
    }
}

impl Panel {
    fn start(&mut self, ctx: &egui::Context, job: impl FnOnce() -> Event + Send + 'static) {
        let (tx, rx) = bounded(1);
        self.task = Some(rx);
        self.status.clear();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if let Some(rx) = &self.task {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => (),
                result => {
                    self.task = None;
                    match result {
                        Ok(Event::Picked(Some(file))) => self.apk = file.display().to_string(),
                        Ok(Event::Picked(None)) => (),
                        Ok(Event::Done(text)) => self.status = text,
                        Err(_) => self.status = "Tác vụ đã dừng.".into(),
                    }
                }
            }
        }
        ui.strong("Việt hóa APK · Craft Anything");
        ui.label("Đọc chuỗi cục bộ, so với theme ban ngày và xuất JSON. Không cần kết nối ADB.");
        ui.add_enabled_ui(self.task.is_none(), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("APK");
                ui.text_edit_singleline(&mut self.apk);
                #[cfg(windows)]
                if ui.button("Chọn APK…").clicked() {
                    self.start(ctx, || {
                        Event::Picked(
                            super::apk_installer::native_pick_apk_files()
                                .into_iter()
                                .next(),
                        )
                    });
                }
            });
            ui.collapsing("Đường dẫn công cụ và theme", |ui| {
                for (label, field) in [
                    ("Craft Anything CLI", &mut self.cli),
                    ("MTZ (tùy chọn)", &mut self.theme),
                    ("JADX MCP (.jar)", &mut self.jar),
                ] {
                    ui.label(label);
                    ui.add(egui::TextEdit::singleline(field).desired_width(f32::INFINITY));
                }
            });
            ui.checkbox(
                &mut self.check,
                "Đối chiếu bằng JADX MCP (tối đa 5.000 chuỗi)",
            );
            if ui
                .add_enabled(
                    !self.apk.trim().is_empty(),
                    egui::Button::new("Phân tích và lưu JSON"),
                )
                .clicked()
            {
                let args = [
                    self.cli.clone(),
                    self.apk.trim().trim_matches('"').to_owned(),
                    self.theme.clone(),
                    if self.check {
                        self.jar.clone()
                    } else {
                        String::new()
                    },
                ];
                self.start(ctx, move || {
                    Event::Done(analyze(args).unwrap_or_else(|e| format!("Lỗi: {e}")))
                });
            }
        });
        if self.task.is_some() {
            ui.spinner();
        }
        if !self.status.is_empty() {
            ui.add(egui::Label::new(&self.status).selectable(true).wrap());
            if ui.button("Sao chép kết quả").clicked() {
                ctx.copy_text(self.status.clone());
            }
        }
    }
}

fn analyze(args: [String; 4]) -> Result<String, String> {
    let dir = reports_dir();
    analyze_in(args, dir)
}

fn analyze_in(args: [String; 4], dir: PathBuf) -> Result<String, String> {
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let output = dir.join(format!(
        "apk-{}.json",
        chrono::Local::now().format("%Y%m%d-%H%M%S-%f")
    ));
    let run = command(if cfg!(windows) {
        "python.exe"
    } else {
        "python3"
    })
    .args(["-I", "-X", "utf8", "-c", include_str!("localization.py")])
    .args(args)
    .arg(output)
    .stdin(Stdio::null())
    .output()
    .map_err(|e| format!("Python 3: {e}"))?;
    if !run.status.success() {
        return Err(String::from_utf8_lossy(&run.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&run.stdout).into_owned())
}

#[test]
#[ignore = "Requires a local APK, Craft Anything CLI, Java and JADX MCP"]
fn localization_smoke() {
    let panel = Panel::default();
    assert!(std::path::Path::new(&panel.theme).is_file());
    let result = analyze_in(
        [
            panel.cli,
            std::env::var("TEST_APK").unwrap(),
            panel.theme,
            panel.jar,
        ],
        std::env::temp_dir(),
    )
    .unwrap();
    println!("{result}");
    assert!(result.contains("JADX MCP: ") && result.contains("khớp bảng mặc định"));
    let file = std::fs::read(result.lines().last().unwrap()).unwrap();
    let report: serde_json::Value = serde_json::from_slice(&file).unwrap();
    assert!(report["default_count"].as_u64().unwrap() > 0);
    assert!(report["jadx"]["matched"].as_u64().unwrap() > 0);
}
