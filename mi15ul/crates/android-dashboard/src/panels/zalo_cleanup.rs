//! Explicit, device-bound cleanup of dated Zalo media; never clears app data.
use super::advanced_tools::{reports_dir, run_report, run_report_stdin};
use chrono::{Duration as ChronoDuration, FixedOffset, Months, NaiveDate, TimeZone, Utc};
use crossbeam_channel::{Receiver, Sender};
use eframe::egui;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const ROOT: &str = "/sdcard/Android/data/com.zing.zalo";
const DELETE_BATCH_SIZE: usize = 500;
const STAT_BATCH_SIZE: usize = 200;
const AGE_LABELS: [&str; 5] = [
    "≤ 30 ngày",
    "31–60 ngày",
    "61–90 ngày",
    "91–180 ngày",
    "> 180 ngày",
];
const PRESET_DAYS: [(i64, &str); 4] = [
    (30, "30 ngày"),
    (60, "60 ngày"),
    (90, "90 ngày"),
    (180, "6 tháng"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MediaKind {
    Image,
    Video,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Filter {
    date: String,
    images: bool,
    videos: bool,
    bucket: Option<String>,
}
impl Default for Filter {
    fn default() -> Self {
        Self {
            date: Utc::now()
                .with_timezone(&zone())
                .date_naive()
                .checked_sub_months(Months::new(6))
                .unwrap()
                .to_string(),
            images: true,
            videos: true,
            bucket: None,
        }
    }
}
fn zone() -> FixedOffset {
    FixedOffset::east_opt(7 * 3600).unwrap()
}
fn days_ago_date(days: i64) -> String {
    let today = Utc::now().with_timezone(&zone()).date_naive();
    (today - ChronoDuration::days(days)).to_string()
}
fn cutoff(date: &str) -> Result<i64, String> {
    let d = NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map_err(|_| "Nhập ngày hợp lệ dạng YYYY-MM-DD.".to_string())?;
    if d.to_string() != date || d > Utc::now().with_timezone(&zone()).date_naive() {
        return Err("Mốc ngày không được nằm trong tương lai.".into());
    }
    Ok(zone()
        .from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap())
        .single()
        .unwrap()
        .timestamp())
}
fn fmt_size(bytes: u64) -> String {
    const GIB: f64 = 1_073_741_824.0;
    const MIB: f64 = 1_048_576.0;
    if bytes as f64 >= GIB {
        format!("{:.2} GB", bytes as f64 / GIB)
    } else {
        format!("{:.1} MB", bytes as f64 / MIB)
    }
}
fn classify_ext(path: &str) -> Option<MediaKind> {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if matches!(
        ext.as_str(),
        "jpg" | "jpeg" | "png" | "webp" | "heic" | "heif" | "gif" | "jxl" | "avif" | "bmp"
    ) {
        Some(MediaKind::Image)
    } else if matches!(
        ext.as_str(),
        "mp4" | "mkv" | "mov" | "3gp" | "webm" | "avi" | "m4v"
    ) {
        Some(MediaKind::Video)
    } else {
        None
    }
}
fn media_kind_allowed(kind: MediaKind, filter: &Filter) -> bool {
    match kind {
        MediaKind::Image => filter.images,
        MediaKind::Video => filter.videos,
    }
}
fn bucket_of(root: &str, path: &str) -> String {
    let rel = path
        .strip_prefix(root)
        .unwrap_or(path)
        .trim_start_matches('/');
    let rel = rel.strip_prefix("files/zalo/").unwrap_or(rel);
    let parts: Vec<&str> = rel.split('/').collect();
    match parts.as_slice() {
        ["picture", "group", gid, ..] => format!("picture/group/{gid}"),
        ["picture", ..] => "picture/(root)".into(),
        ["video", sub, ..] => format!("video/{sub}"),
        [first, ..] if !first.is_empty() => (*first).into(),
        _ => "(khác)".into(),
    }
}
fn age_index(now_ts: i64, modified: i64) -> usize {
    let age_days = (now_ts.saturating_sub(modified)) / 86_400;
    if age_days <= 30 {
        0
    } else if age_days <= 60 {
        1
    } else if age_days <= 90 {
        2
    } else if age_days <= 180 {
        3
    } else {
        4
    }
}

#[derive(Clone, Debug)]
struct Media {
    path: String,
    modified: i64,
    bytes: u64,
    kind: MediaKind,
    bucket: String,
}
#[derive(Clone, Copy, Debug, Default)]
struct BucketStats {
    img_count: usize,
    img_bytes: u64,
    vid_count: usize,
    vid_bytes: u64,
}
impl BucketStats {
    fn add(&mut self, kind: MediaKind, bytes: u64) {
        match kind {
            MediaKind::Image => {
                self.img_count += 1;
                self.img_bytes += bytes;
            }
            MediaKind::Video => {
                self.vid_count += 1;
                self.vid_bytes += bytes;
            }
        }
    }
    fn total_count(&self) -> usize {
        self.img_count + self.vid_count
    }
    fn total_bytes(&self) -> u64 {
        self.img_bytes + self.vid_bytes
    }
}
#[derive(Clone, Debug)]
struct FolderStat {
    bucket: String,
    total_count: usize,
    total_bytes: u64,
    img_bytes: u64,
    vid_bytes: u64,
    old_count: usize,
    old_bytes: u64,
}
#[derive(Clone)]
struct Inventory {
    serial: String,
    adb: String,
    root: String,
    media: Vec<Media>,
    other_count: usize,
    other_bytes: u64,
    age_buckets: [BucketStats; 5],
}
impl Inventory {
    fn build_preview(&self, filter: &Filter) -> Result<Preview, String> {
        let time = cutoff(&filter.date)?;
        let mut files: Vec<Media> = self
            .media
            .iter()
            .filter(|f| {
                media_kind_allowed(f.kind, filter)
                    && filter.bucket.as_deref().is_none_or(|b| f.bucket == b)
                    && f.modified > 0
                    && f.modified < time
            })
            .cloned()
            .collect();
        files.sort_by_key(|f| f.modified);
        let img_count = files.iter().filter(|f| f.kind == MediaKind::Image).count();
        let img_bytes = files
            .iter()
            .filter(|f| f.kind == MediaKind::Image)
            .map(|f| f.bytes)
            .sum();
        let vid_count = files.iter().filter(|f| f.kind == MediaKind::Video).count();
        let vid_bytes = files
            .iter()
            .filter(|f| f.kind == MediaKind::Video)
            .map(|f| f.bytes)
            .sum();
        Ok(Preview {
            serial: self.serial.clone(),
            adb: self.adb.clone(),
            filter: filter.clone(),
            root: self.root.clone(),
            files,
            img_count,
            img_bytes,
            vid_count,
            vid_bytes,
        })
    }
    fn folder_stats(&self, cutoff_ts: Option<i64>, filter: &Filter) -> Vec<FolderStat> {
        let mut map: HashMap<&str, FolderStat> = HashMap::new();
        for m in &self.media {
            let e = map.entry(&m.bucket).or_insert_with(|| FolderStat {
                bucket: m.bucket.clone(),
                total_count: 0,
                total_bytes: 0,
                img_bytes: 0,
                vid_bytes: 0,
                old_count: 0,
                old_bytes: 0,
            });
            e.total_count += 1;
            e.total_bytes += m.bytes;
            match m.kind {
                MediaKind::Image => e.img_bytes += m.bytes,
                MediaKind::Video => e.vid_bytes += m.bytes,
            }
            if let Some(c) = cutoff_ts {
                if media_kind_allowed(m.kind, filter) && m.modified > 0 && m.modified < c {
                    e.old_count += 1;
                    e.old_bytes += m.bytes;
                }
            }
        }
        let mut rows: Vec<FolderStat> = map.into_values().collect();
        rows.sort_by(|a, b| b.total_bytes.cmp(&a.total_bytes));
        rows
    }
    fn total_stats(&self) -> BucketStats {
        let mut total = BucketStats::default();
        for b in &self.age_buckets {
            total.img_count += b.img_count;
            total.img_bytes += b.img_bytes;
            total.vid_count += b.vid_count;
            total.vid_bytes += b.vid_bytes;
        }
        total
    }
}
#[derive(Clone)]
struct Preview {
    serial: String,
    adb: String,
    filter: Filter,
    root: String,
    files: Vec<Media>,
    img_count: usize,
    img_bytes: u64,
    vid_count: usize,
    vid_bytes: u64,
}
impl Preview {
    fn total_bytes(&self) -> u64 {
        self.img_bytes + self.vid_bytes
    }
}
enum Finished {
    Scan(Inventory),
    Deleted(String),
}
#[derive(Default)]
pub struct ZaloCleanup {
    filter: Filter,
    inventory: Option<Inventory>,
    folder_cache: Vec<FolderStat>,
    folder_cache_key: Option<Filter>,
    preview: Option<Preview>,
    worker: Option<Receiver<Result<Finished, String>>>,
    message: String,
    confirmed: bool,
    progress: Option<Receiver<String>>,
    cancel: Arc<AtomicBool>,
    deleting: bool,
}
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}
fn safe_path(root: &str, path: &str) -> bool {
    path.strip_prefix(root)
        .is_some_and(|p| p.starts_with('/') && p.len() > 1)
        && !path.chars().any(char::is_control)
        && !path
            .split('/')
            .any(|p| p == ".." || p == "." || p.is_empty())
}
fn valid_path(root: &str, path: &str) -> bool {
    path.starts_with('/') && safe_path(root.trim_start_matches('/'), path.trim_start_matches('/'))
}
fn report(adb: &str, serial: &str, script: String, name: &str) -> Result<String, String> {
    fs::create_dir_all(reports_dir()).map_err(|e| e.to_string())?;
    let path = reports_dir().join(format!(
        "zalo-{name}-{}-{}.txt",
        Utc::now().format("%Y%m%d-%H%M%S-%f"),
        std::process::id()
    ));
    run_report(
        adb,
        serial,
        &["shell".into(), script],
        Duration::from_secs(600),
        &path,
    )
    .map_err(|_| {
        format!(
            "Không hoàn tất thao tác {name}. Kiểm tra kết nối/quyền đọc và quét lại. Chi tiết: {}",
            path.display()
        )
    })?;
    fs::read_to_string(path).map_err(|e| e.to_string())
}
fn report_stdin(adb: &str, serial: &str, script: &str, name: &str) -> Result<String, String> {
    fs::create_dir_all(reports_dir()).map_err(|e| e.to_string())?;
    let stamp = format!(
        "{}-{}",
        Utc::now().format("%Y%m%d-%H%M%S-%f"),
        std::process::id()
    );
    let stdin_path = reports_dir().join(format!("zalo-{name}-in-{stamp}.sh"));
    let out_path = reports_dir().join(format!("zalo-{name}-{stamp}.txt"));
    fs::write(&stdin_path, script.as_bytes()).map_err(|e| e.to_string())?;
    let res = run_report_stdin(
        adb,
        serial,
        &["shell".into(), "sh".into()],
        &stdin_path,
        Duration::from_secs(600),
        &out_path,
    );
    let _ = fs::remove_file(&stdin_path);
    res.map_err(|_| {
        format!(
            "Không hoàn tất thao tác {name}. Kiểm tra kết nối/quyền đọc và quét lại. Chi tiết: {}",
            out_path.display()
        )
    })?;
    fs::read_to_string(out_path).map_err(|e| e.to_string())
}
fn parse_inventory(
    text: &str,
    serial: &str,
    adb: &str,
    now_ts: i64,
) -> Result<Inventory, String> {
    let mut lines = text.lines();
    let root = lines
        .next()
        .and_then(|l| l.strip_prefix("ROOT|"))
        .ok_or("Không đọc được thư mục Zalo; kiểm tra quyền truy cập và hồ sơ người dùng.")?
        .to_string();
    if !root.starts_with("/storage/")
        || !root.ends_with("/Android/data/com.zing.zalo")
        || root.contains("..")
        || root.chars().any(char::is_control)
    {
        return Err("Thư mục Zalo không hợp lệ.".into());
    }
    let mut media = Vec::new();
    let mut other_count = 0usize;
    let mut other_bytes = 0u64;
    let mut age_buckets = [BucketStats::default(); 5];
    for line in lines {
        let mut parts = line.splitn(3, '|');
        let modified: i64 = parts
            .next()
            .unwrap_or("")
            .parse()
            .map_err(|_| "Không thể đọc đầy đủ ngày tệp; chưa cho phép xóa.")?;
        let bytes: u64 = parts
            .next()
            .unwrap_or("")
            .parse()
            .map_err(|_| "Không đọc được dung lượng tệp.")?;
        let path = parts.next().ok_or("Thiếu đường dẫn tệp.")?;
        if !valid_path(&root, path) {
            return Err("Có đường dẫn không an toàn; dừng quét.".into());
        }
        if let Some(kind) = classify_ext(path) {
            let idx = age_index(now_ts, modified);
            age_buckets[idx].add(kind, bytes);
            media.push(Media {
                bucket: bucket_of(&root, path),
                path: path.into(),
                modified,
                bytes,
                kind,
            });
        } else {
            other_count += 1;
            other_bytes += bytes;
        }
    }
    Ok(Inventory {
        serial: serial.into(),
        adb: adb.into(),
        root,
        media,
        other_count,
        other_bytes,
        age_buckets,
    })
}
fn scan(adb: &str, serial: &str) -> Result<Inventory, String> {
    let script = format!(
        "r=$(readlink -f {}); [ -d \"$r\" ] && [ -r \"$r\" ] || exit 1; printf 'ROOT|%s\\n' \"$r\"; find \"$r\" -type f -print0 | xargs -0 -r -n {STAT_BATCH_SIZE} stat -c '%Y|%s|%n'",
        quote(ROOT)
    );
    let now_ts = Utc::now().timestamp();
    parse_inventory(&report(adb, serial, script, "scan")?, serial, adb, now_ts)
}
fn delete_script(preview: &Preview, files: &[Media]) -> Result<String, String> {
    let time = cutoff(&preview.filter.date)?;
    let mut script = format!(
        "root=$(readlink -f {}); [ \"$root\" = {} ] || exit 1;\n",
        quote(ROOT),
        quote(&preview.root)
    );
    // Group by parent directory to check canonical directory once per dir, then batch stat + rm.
    let mut by_dir: BTreeMap<&str, Vec<&Media>> = BTreeMap::new();
    for f in files {
        let Some(kind) = classify_ext(&f.path) else {
            return Err("Danh sách xóa có tệp không phải ảnh/video. Hãy quét lại.".into());
        };
        if !valid_path(&preview.root, &f.path)
            || !media_kind_allowed(kind, &preview.filter)
            || f.modified <= 0
            || f.modified >= time
        {
            return Err("Danh sách xóa không hợp lệ. Hãy quét lại.".into());
        }
        let parent = f
            .path
            .rsplit_once('/')
            .map(|(d, _)| d)
            .ok_or("Đường dẫn tệp không hợp lệ.")?;
        by_dir.entry(parent).or_default().push(f);
    }
    for (dir, entries) in by_dir {
        script.push_str(&format!(
            "d={}; if [ ! -L \"$d\" ] && [ -d \"$d\" ] && [ \"$(readlink -f \"$d\")\" = \"$d\" ]; then\n",
            quote(dir)
        ));
        for sub in entries.chunks(STAT_BATCH_SIZE) {
            script.push_str(
                "  exp_f=$(mktemp /data/local/tmp/zalo_exp.XXXXXX) || exit 1\n",
            );
            script.push_str(
                "  ok_f=$(mktemp /data/local/tmp/zalo_ok.XXXXXX) || { rm -f -- \"$exp_f\"; exit 1; }\n",
            );
            script.push_str("  cat <<'__ZALO_EXP__' > \"$exp_f\"\n");
            for f in sub {
                script.push_str(&format!("{}|{}|{}\n", f.modified, f.bytes, f.path));
            }
            script.push_str("__ZALO_EXP__\n");
            script.push_str("  stat -c '%F|%Y|%s|%n' --");
            for f in sub {
                script.push(' ');
                script.push_str(&quote(&f.path));
            }
            script.push_str(
                " 2>/dev/null | awk -F'|' 'NR==FNR{k=$3; for(i=4;i<=NF;i++) k=k\"|\"$i; exp_k[k]=$1\"|\"$2; next} {p=$4; for(i=5;i<=NF;i++) p=p\"|\"$i; if($1==\"regular file\" && (p in exp_k) && exp_k[p]==($2\"|\"$3)){ok[p]=1; print p}} END{for(k in exp_k) if(!(k in ok)) print \"__SKIP__\"}' \"$exp_f\" - > \"$ok_f\"\n",
            );
            script.push_str("  awk '$0==\"__SKIP__\"{print \"SKIPPED\"}' \"$ok_f\"\n");
            script.push_str("  awk '$0!=\"__SKIP__\"' \"$ok_f\" > \"${ok_f}.p\"\n");
            script.push_str("  if [ -s \"${ok_f}.p\" ]; then\n");
            script.push_str("    n_ok=$(wc -l < \"${ok_f}.p\")\n");
            script.push_str(
                "    if tr '\\n' '\\0' < \"${ok_f}.p\" | xargs -0 -r rm -- 2>/dev/null; then\n",
            );
            script.push_str(
                "      i=0; while [ \"$i\" -lt \"$n_ok\" ]; do echo DELETED; i=$((i+1)); done\n",
            );
            script.push_str("    else\n");
            script.push_str(
                "      while IFS= read -r p; do if [ ! -L \"$p\" ] && [ -f \"$p\" ] && rm -- \"$p\" 2>/dev/null; then echo DELETED; else echo FAILED; fi; done < \"${ok_f}.p\"\n",
            );
            script.push_str("    fi\n  fi\n");
            script.push_str("  rm -f -- \"$exp_f\" \"$ok_f\" \"${ok_f}.p\"\n");
        }
        script.push_str("else\n");
        for _ in &entries {
            script.push_str("  echo SKIPPED\n");
        }
        script.push_str("fi\n");
    }
    Ok(script)
}
fn delete(
    preview: Preview,
    progress: Sender<String>,
    cancel: Arc<AtomicBool>,
) -> Result<String, String> {
    let (mut deleted, mut skipped, mut failed) = (0usize, 0usize, 0usize);
    let mut freed_bytes = 0u64;
    let total = preview.files.len();
    for chunk in preview.files.chunks(DELETE_BATCH_SIZE) {
        if cancel.load(Ordering::Relaxed) {
            crate::audit::record(
                &preview.serial,
                None,
                "zalo.cleanup",
                ROOT,
                &format!(
                    "deleted={deleted} skipped={skipped} failed={failed} freed={freed_bytes} total={total} reports={}",
                    reports_dir().display()
                ),
                false,
                "Người dùng dừng giữa chừng",
            );
            return Ok(format!(
                "Đã dừng trên {}: xóa {deleted} tệp ({}), bỏ qua {skipped}, lỗi {failed}. Hãy quét lại trước khi tiếp tục.",
                preview.serial,
                fmt_size(freed_bytes)
            ));
        }
        let script = delete_script(&preview, chunk)?;
        let output = report_stdin(&preview.adb, &preview.serial, &script, "delete").map_err(
            |e| {
                format!(
                    "Đã xóa {deleted} tệp ({}) trước khi gặp lỗi. Quét lại trước khi tiếp tục. {e}",
                    fmt_size(freed_bytes)
                )
            },
        )?;
        // Match output counts strictly against chunk length.
        let mut accounted = 0usize;
        let chunk_bytes: u64 = chunk.iter().map(|f| f.bytes).sum();
        let mut chunk_deleted = 0usize;
        for line in output.lines() {
            match line {
                "DELETED" => {
                    deleted += 1;
                    chunk_deleted += 1;
                    accounted += 1;
                }
                "SKIPPED" => {
                    skipped += 1;
                    accounted += 1;
                }
                "FAILED" => {
                    failed += 1;
                    accounted += 1;
                }
                _ => {}
            }
        }
        if accounted != chunk.len() {
            return Err(format!(
                "Kết quả không đầy đủ ({accounted}/{}). Đã xác nhận xóa {deleted} tệp. Hãy quét lại.",
                chunk.len()
            ));
        }
        if chunk_deleted == chunk.len() {
            freed_bytes += chunk_bytes;
        } else if chunk_deleted > 0 {
            freed_bytes += (chunk_bytes as u128 * chunk_deleted as u128 / chunk.len() as u128) as u64;
        }
        let _ = progress.send(format!(
            "{}: xử lý {}/{total} · đã xóa {deleted} (~{}) · bỏ qua {skipped} · lỗi {failed}",
            preview.serial,
            deleted + skipped + failed,
            fmt_size(freed_bytes),
        ));
    }
    crate::audit::record(
        &preview.serial,
        None,
        "zalo.cleanup",
        ROOT,
        &format!(
            "deleted={deleted} skipped={skipped} failed={failed} freed={freed_bytes} total={total} cutoff={} bucket={} reports={}",
            preview.filter.date,
            preview.filter.bucket.as_deref().unwrap_or("*"),
            reports_dir().display()
        ),
        failed == 0,
        "",
    );
    Ok(format!(
        "Thiết bị {}: đã xóa {deleted} tệp (~{}); bỏ qua {skipped}; lỗi {failed}. Tin nhắn và tài liệu được giữ nguyên.",
        preview.serial,
        fmt_size(freed_bytes)
    ))
}
impl ZaloCleanup {
    fn launch(
        &mut self,
        job: impl FnOnce(Sender<String>, Arc<AtomicBool>) -> Result<Finished, String> + Send + 'static,
    ) {
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.worker = Some(rx);
        self.confirmed = false;
        let (progress_tx, progress_rx) = crossbeam_channel::unbounded();
        self.progress = Some(progress_rx);
        self.cancel = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job(progress_tx, cancel));
        });
    }
    fn refresh_preview(&mut self) {
        self.confirmed = false;
        let Some(inv) = &self.inventory else {
            self.preview = None;
            self.folder_cache.clear();
            self.folder_cache_key = None;
            return;
        };
        let cutoff_ts = cutoff(&self.filter.date).ok();
        if self.folder_cache_key.as_ref() != Some(&self.filter) {
            self.folder_cache = inv.folder_stats(cutoff_ts, &self.filter);
            self.folder_cache_key = Some(self.filter.clone());
        }
        self.preview = if self.filter.images || self.filter.videos {
            inv.build_preview(&self.filter).ok()
        } else {
            None
        };
    }
    pub fn show(&mut self, ui: &mut egui::Ui, serial: Option<&str>, adb: &str) {
        if let Some(progress) = &self.progress {
            if let Some(message) = progress.try_iter().last() {
                self.message = message;
            }
        }
        if let Some(rx) = &self.worker {
            match rx.try_recv() {
                Ok(result) => {
                    self.worker = None;
                    self.progress = None;
                    match result {
                        Ok(Finished::Scan(inv))
                            if Some(inv.serial.as_str()) == serial && inv.adb == adb =>
                        {
                            self.inventory = Some(inv);
                            self.folder_cache_key = None;
                            self.refresh_preview();
                            self.message =
                                "Quét xong. Chọn mốc thời gian / nhóm rồi kiểm tra trước khi xóa."
                                    .into();
                        }
                        Ok(Finished::Scan(_)) => {
                            self.message = "Thiết bị hoặc đường dẫn ADB đã đổi. Hãy quét lại.".into()
                        }
                        Ok(Finished::Deleted(s)) => {
                            self.inventory = None;
                            self.preview = None;
                            self.folder_cache.clear();
                            self.folder_cache_key = None;
                            self.message = s;
                        }
                        Err(e) => self.message = e,
                    }
                }
                Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    self.worker = None;
                    self.progress = None;
                    self.message = "Tác vụ bị ngắt. Hãy quét lại.".into();
                }
                _ => ui.ctx().request_repaint_after(Duration::from_millis(200)),
            }
        }
        if self
            .inventory
            .as_ref()
            .is_some_and(|inv| Some(inv.serial.as_str()) != serial || inv.adb != adb)
        {
            self.inventory = None;
            self.preview = None;
            self.folder_cache.clear();
            self.folder_cache_key = None;
            self.confirmed = false;
        }
        ui.collapsing("Dọn dữ liệu Zalo theo ngày", |ui| {
            ui.label("Giữ tin nhắn và tài liệu (file_resource, DB). Chỉ xóa ảnh/video cũ trong thư mục Zalo của hồ sơ hiện tại.");
            ui.small("Quét 1 lần để phân tích Ảnh / Video / Dung lượng theo các mốc thời gian. Xóa theo lô 500 tệp/lệnh qua stdin để tăng tốc.");
            let before = self.filter.clone();
            ui.add_enabled_ui(self.worker.is_none(), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Giữ từ ngày:");
                    ui.add(egui::TextEdit::singleline(&mut self.filter.date).desired_width(105.0));
                    for (days, label) in PRESET_DAYS {
                        if ui.button(label).clicked() {
                            self.filter.date = days_ago_date(days);
                        }
                    }
                    ui.checkbox(&mut self.filter.images, "Ảnh");
                    ui.checkbox(&mut self.filter.videos, "Video");
                });
                if self.filter.bucket.is_some() {
                    ui.horizontal(|ui| {
                        ui.colored_label(
                            egui::Color32::LIGHT_BLUE,
                            format!(
                                "Đang lọc riêng: {}",
                                self.filter.bucket.as_deref().unwrap_or("")
                            ),
                        );
                        if ui.small_button("Bỏ lọc (Tất cả)").clicked() {
                            self.filter.bucket = None;
                        }
                    });
                }
            });
            if before != self.filter {
                self.refresh_preview();
            }
            let date_ok = cutoff(&self.filter.date);
            if let Err(e) = &date_ok {
                ui.colored_label(egui::Color32::YELLOW, e);
            }
            if ui
                .add_enabled(
                    serial.is_some() && self.worker.is_none(),
                    egui::Button::new("Quét & phân tích"),
                )
                .clicked()
            {
                let (adb, serial) = (adb.to_string(), serial.unwrap().to_string());
                self.inventory = None;
                self.preview = None;
                self.folder_cache.clear();
                self.folder_cache_key = None;
                self.message = format!("Đang quét thiết bị {serial}…");
                self.deleting = false;
                self.launch(move |_, _| scan(&adb, &serial).map(Finished::Scan));
            }
            if self.worker.is_some() {
                ui.spinner();
                ui.label("Đang xử lý; thư mục lớn có thể mất 1–2 phút.");
            }
            if self.worker.is_some() && self.deleting {
                if ui
                    .add_enabled(
                        !self.cancel.load(Ordering::Relaxed),
                        egui::Button::new("Dừng sau đợt hiện tại"),
                    )
                    .clicked()
                {
                    self.cancel.store(true, Ordering::Relaxed);
                }
                if self.cancel.load(Ordering::Relaxed) {
                    ui.label("Đang dừng; các tệp đã xóa không được khôi phục.");
                }
            }
            if let Some(inv) = &self.inventory {
                let total = inv.total_stats();
                ui.separator();
                ui.strong(format!(
                    "Tổng quan {} — Ảnh: {} ({}) · Video: {} ({}) · Khác (giữ an toàn): {} ({})",
                    inv.serial,
                    total.img_count,
                    fmt_size(total.img_bytes),
                    total.vid_count,
                    fmt_size(total.vid_bytes),
                    inv.other_count,
                    fmt_size(inv.other_bytes),
                ));
                egui::Grid::new("zalo_age_grid")
                    .striped(true)
                    .min_col_width(90.0)
                    .show(ui, |ui| {
                        ui.strong("Khoảng tuổi");
                        ui.strong("Ảnh (tệp / size)");
                        ui.strong("Video (tệp / size)");
                        ui.strong("Tổng");
                        ui.end_row();
                        for (label, b) in AGE_LABELS.iter().zip(inv.age_buckets.iter()) {
                            ui.label(*label);
                            ui.label(format!("{} / {}", b.img_count, fmt_size(b.img_bytes)));
                            ui.label(format!("{} / {}", b.vid_count, fmt_size(b.vid_bytes)));
                            ui.label(format!("{} / {}", b.total_count(), fmt_size(b.total_bytes())));
                            ui.end_row();
                        }
                    });
                if !self.folder_cache.is_empty() {
                    let mut picked: Option<Option<String>> = None;
                    ui.collapsing("Top nhóm / thư mục chiếm nhiều dung lượng", |ui| {
                        egui::Grid::new("zalo_folder_grid")
                            .striped(true)
                            .show(ui, |ui| {
                                ui.strong("Thư mục");
                                ui.strong("Tổng size");
                                ui.strong("Ảnh");
                                ui.strong("Video");
                                ui.strong("Sẽ xóa (theo lọc)");
                                ui.strong("Chọn");
                                ui.end_row();
                                for row in self.folder_cache.iter().take(15) {
                                    ui.label(&row.bucket);
                                    ui.label(format!(
                                        "{} ({})",
                                        fmt_size(row.total_bytes),
                                        row.total_count
                                    ));
                                    ui.label(fmt_size(row.img_bytes));
                                    ui.label(fmt_size(row.vid_bytes));
                                    ui.label(format!(
                                        "{} ({})",
                                        fmt_size(row.old_bytes),
                                        row.old_count
                                    ));
                                    let is_selected =
                                        self.filter.bucket.as_deref() == Some(row.bucket.as_str());
                                    if ui
                                        .small_button(if is_selected { "Đang chọn" } else { "Lọc" })
                                        .clicked()
                                    {
                                        picked = Some(if is_selected {
                                            None
                                        } else {
                                            Some(row.bucket.clone())
                                        });
                                    }
                                    ui.end_row();
                                }
                            });
                    });
                    if let Some(sel) = picked {
                        self.filter.bucket = sel;
                        self.refresh_preview();
                    }
                }
            }
            if let Some(p) = &self.preview {
                ui.separator();
                ui.strong(format!(
                    "Xem trước xóa ({}): {} tệp · {} [Ảnh: {} ({}) · Video: {} ({})]",
                    p.filter.bucket.as_deref().unwrap_or("Tất cả"),
                    p.files.len(),
                    fmt_size(p.total_bytes()),
                    p.img_count,
                    fmt_size(p.img_bytes),
                    p.vid_count,
                    fmt_size(p.vid_bytes),
                ));
                if p.files.is_empty() {
                    ui.label("Không có ảnh/video cũ hơn mốc và bộ lọc đã chọn.");
                }
                egui::ScrollArea::vertical()
                    .id_salt("zalo_preview")
                    .max_height(200.0)
                    .show_rows(ui, 22.0, p.files.len(), |ui, range| {
                        for f in &p.files[range] {
                            let date = chrono::DateTime::from_timestamp(f.modified, 0)
                                .map(|d| d.with_timezone(&zone()).format("%d/%m/%Y").to_string())
                                .unwrap_or_default();
                            ui.horizontal(|ui| {
                                ui.label(date);
                                ui.label(fmt_size(f.bytes));
                                ui.add(
                                    egui::Label::new(
                                        f.path.strip_prefix(&p.root).unwrap_or(&f.path),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&f.path);
                            });
                        }
                    });
                ui.small("Ảnh/video đã xóa có thể không tải lại được từ tin nhắn. Không có thùng rác.");
                ui.checkbox(
                    &mut self.confirmed,
                    "Tôi xác nhận xóa các tệp cũ trong danh sách trên",
                );
                if ui
                    .add_enabled(
                        self.confirmed && !p.files.is_empty() && self.worker.is_none() && date_ok.is_ok(),
                        egui::Button::new("Xóa tệp đã xem trước"),
                    )
                    .clicked()
                {
                    let p = self.preview.take().unwrap();
                    self.message = format!("Đang xóa {} tệp cũ trên {}…", p.files.len(), p.serial);
                    self.deleting = true;
                    self.launch(move |progress, cancel| {
                        delete(p, progress, cancel).map(Finished::Deleted)
                    });
                }
            }
            if !self.message.is_empty() {
                ui.label(&self.message);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn filter() -> Filter {
        Filter {
            date: "2026-05-17".into(),
            images: true,
            videos: true,
            bucket: None,
        }
    }
    #[test]
    fn cutoff_boundary_types_and_buckets() {
        let t = cutoff("2026-05-17").unwrap();
        let r = "/storage/emulated/0/Android/data/com.zing.zalo";
        let text = format!(
            "ROOT|{r}\n{}|50|{r}/files/zalo/picture/group/group_1/old.JPG\n{t}|60|{r}/files/zalo/video/chat_msg/keep.mp4\n{}|70|{r}/messages.db\n",
            t - 1,
            t - 1
        );
        let inv = parse_inventory(&text, "phone-a", "adb", t + 86_400 * 40).unwrap();
        assert_eq!(inv.media.len(), 2);
        assert_eq!(inv.other_count, 1);
        assert_eq!(inv.other_bytes, 70);
        let p = inv.build_preview(&filter()).unwrap();
        assert_eq!(p.files.len(), 1);
        assert_eq!(p.img_count, 1);
        assert_eq!(p.vid_count, 0);
        assert!(p.files[0].path.ends_with("old.JPG"));
        let mut only_video = filter();
        only_video.images = false;
        assert_eq!(inv.build_preview(&only_video).unwrap().files.len(), 0);
        let mut group_filter = filter();
        group_filter.bucket = Some("picture/group/group_1".into());
        assert_eq!(inv.build_preview(&group_filter).unwrap().files.len(), 1);
        group_filter.bucket = Some("picture/group/other".into());
        assert_eq!(inv.build_preview(&group_filter).unwrap().files.len(), 0);
        assert!(cutoff("2026-02-30").is_err());
        assert_eq!(classify_ext("photo.JXL"), Some(MediaKind::Image));
        assert_eq!(classify_ext("clip.MP4"), Some(MediaKind::Video));
        assert_eq!(classify_ext("doc.pdf"), None);
    }
    #[test]
    fn rejects_escape_and_partial_scan() {
        let r = "/storage/emulated/0/Android/data/com.zing.zalo";
        for path in [
            format!("{r}/../other/a.jpg"),
            format!("{r}-other/a.jpg"),
            "/data/data/com.zing.zalo/a.jpg".into(),
        ] {
            assert!(!valid_path(r, &path));
        }
        assert!(
            parse_inventory(&format!("ROOT|{r}\nfind: Permission denied"), "a", "adb", 0).is_err()
        );
        assert!(valid_path(r, &format!("{r}/file with ' quote.jpg")));
        assert_eq!(quote("a'b"), "'a'\"'\"'b'");
    }
    #[test]
    fn deletion_rejects_new_files_and_database() {
        let r = "/storage/emulated/0/Android/data/com.zing.zalo";
        let inv = parse_inventory(&format!("ROOT|{r}\n1|20|{r}/old.mp4"), "a", "adb", 100).unwrap();
        let p = inv.build_preview(&filter()).unwrap();
        let script = delete_script(&p, &p.files).unwrap();
        assert!(script.contains("readlink -f"));
        assert!(script.contains("regular file"));
        assert!(script.contains("stat -c '%F|%Y|%s|%n'"));
        let mut f = p.files[0].clone();
        f.modified = cutoff(&p.filter.date).unwrap();
        assert!(delete_script(&p, &[f]).is_err());
        let mut f = p.files[0].clone();
        f.path = format!("{r}/messages.db");
        assert!(delete_script(&p, &[f]).is_err());
    }
    #[test]
    fn age_bucket_classification() {
        let now = 1_800_000_000;
        assert_eq!(age_index(now, now - 10 * 86_400), 0);
        assert_eq!(age_index(now, now - 45 * 86_400), 1);
        assert_eq!(age_index(now, now - 75 * 86_400), 2);
        assert_eq!(age_index(now, now - 120 * 86_400), 3);
        assert_eq!(age_index(now, now - 200 * 86_400), 4);
    }
    #[test]
    fn cancellation_does_not_start_adb() {
        let root = "/storage/emulated/0/Android/data/com.zing.zalo";
        let inv =
            parse_inventory(&format!("ROOT|{root}\n1|20|{root}/old.mp4"), "phone", "nonexistent-adb", 100)
                .unwrap();
        let p = inv.build_preview(&filter()).unwrap();
        let (tx, _rx) = crossbeam_channel::unbounded();
        let result = delete(p, tx, Arc::new(AtomicBool::new(true))).unwrap();
        assert!(result.contains("Đã dừng"));
        assert!(result.contains("xóa 0 tệp"));
    }

    #[test]
    #[ignore = "Read-only scan of connected phone; requires ZALO_TEST_ADB and ZALO_TEST_SERIAL"]
    fn device_scan_read_only() {
        let adb = std::env::var("ZALO_TEST_ADB").unwrap();
        let serial = std::env::var("ZALO_TEST_SERIAL").unwrap();
        let inv = scan(&adb, &serial).unwrap();
        let p = inv.build_preview(&Filter::default()).unwrap();
        println!(
            "Scanned media: {}; old media: {}; old bytes: {}",
            inv.media.len(),
            p.files.len(),
            p.total_bytes()
        );
    }

    #[test]
    #[ignore = "Requires ZALO_TEST_ADB and ZALO_TEST_SERIAL; uses isolated temporary files only"]
    fn device_deletion_guards() {
        let adb = std::env::var("ZALO_TEST_ADB").unwrap();
        let serial = std::env::var("ZALO_TEST_SERIAL").unwrap();
        let root = report(
            &adb,
            &serial,
            "mktemp -d /data/local/tmp/dashboard-zalo-test.XXXXXX".into(),
            "test-setup",
        )
        .unwrap()
        .trim()
        .to_string();
        assert!(root.starts_with("/data/local/tmp/dashboard-zalo-test."));
        let setup = format!(
            "cd {} || exit 1; printf old > old.jpg; printf old > changed.mp4; printf old > target.jpg; ln -s target.jpg link.jpg; touch -t 202001010000 old.jpg changed.mp4 target.jpg; stat -c '%Y|%s|%n' old.jpg",
            quote(&root)
        );
        let result = report(&adb, &serial, setup, "test-setup").unwrap();
        let modified: i64 = result.split('|').next().unwrap().parse().unwrap();
        let files: Vec<_> = [
            ("old.jpg", MediaKind::Image),
            ("changed.mp4", MediaKind::Video),
            ("link.jpg", MediaKind::Image),
        ]
        .iter()
        .map(|(name, kind)| Media {
            path: format!("{root}/{name}"),
            modified,
            bytes: 3,
            kind: *kind,
            bucket: "(test)".into(),
        })
        .collect();
        let p = Preview {
            serial: serial.clone(),
            adb: adb.clone(),
            filter: filter(),
            root: root.clone(),
            files,
            img_count: 2,
            img_bytes: 6,
            vid_count: 1,
            vid_bytes: 3,
        };
        report(
            &adb,
            &serial,
            format!("printf altered > {}/changed.mp4", quote(&root)),
            "test-change",
        )
        .unwrap();
        let script = delete_script(&p, &p.files)
            .unwrap()
            .replace(&quote(ROOT), &quote(&root));
        let result = report_stdin(&adb, &serial, &script, "test-delete").unwrap();
        let verify = report(&adb, &serial, format!("cd {} || exit 1; [ ! -e old.jpg ] && [ -f changed.mp4 ] && [ -L link.jpg ] && [ -f target.jpg ] && echo VERIFIED; rm -f -- old.jpg changed.mp4 link.jpg target.jpg; cd /; rmdir {}", quote(&root), quote(&root)), "test-verify").unwrap();
        assert_eq!(result.lines().filter(|s| *s == "DELETED").count(), 1);
        assert_eq!(result.lines().filter(|s| *s == "SKIPPED").count(), 2);
        assert!(verify.contains("VERIFIED"));
    }
}
