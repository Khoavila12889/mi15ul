package vn.dashboard.theme;

import android.app.*;
import android.content.*;
import android.content.pm.*;
import android.net.Uri;
import android.os.*;
import android.provider.Settings;
import android.widget.*;
import java.io.*;
import java.net.*;
import java.security.MessageDigest;
import java.util.regex.*;

/** OTA: kiểm tra version.json trên AWS VPS của chủ app (Tailscale trước, IP public dự phòng),
 *  tải APK, xác minh rồi mới xin cài. Host tạm thời, đổi domain sau chỉ cần sửa OTA_BASES. */
final class Updater {
    static final String[] OTA_BASES = {
        "http://100.93.33.84:8097",
        "http://13.238.115.254:8097"
    };
    private static boolean busy;

    interface Done { void run(String status); }

    static int currentCode(Context c) {
        try { return (int) c.getPackageManager().getPackageInfo(c.getPackageName(), 0).getLongVersionCode(); }
        catch (Exception e) { return 0; }
    }
    static String currentName(Context c) {
        try { return c.getPackageManager().getPackageInfo(c.getPackageName(), 0).versionName; }
        catch (Exception e) { return "?"; }
    }

    /** manual=true: luôn báo kết quả. manual=false: tự kiểm tra khi mở app, tối đa 6 giờ/lần, chỉ báo khi có bản mới. */
    static void check(Main app, boolean manual, Done done) {
        if (busy) { if (done != null) done.run("Đang kiểm tra cập nhật…"); return; }
        SharedPreferences p = Main.prefs(app);
        long now = System.currentTimeMillis();
        if (!manual && now - p.getLong("ota_checked", 0) < 6 * 3600_000L) return;
        busy = true;
        if (done != null) done.run("Đang kiểm tra bản mới…");
        new Thread(() -> {
            String status; String[] info = null;
            try {
                String json = null; String base = null; Exception last = null;
                for (String b : OTA_BASES) {
                    try { json = fetch(b + "/version.json"); base = b; break; }
                    catch (Exception e) { last = e; }
                }
                if (json == null) throw last != null ? last : new IOException("không nối được máy chủ OTA");
                p.edit().putLong("ota_checked", now).apply();
                int code = intField(json, "versionCode");
                String name = strField(json, "versionName");
                String url = strField(json, "apkUrl");
                if (!url.startsWith("http")) url = base + "/" + url;
                String sha = strField(json, "sha256");
                String notes = strField(json, "notes");
                if (code <= 0 || url.isEmpty()) throw new IOException("version.json thiếu versionCode/apkUrl");
                if (code > currentCode(app)) {
                    info = new String[]{String.valueOf(code), name, url, sha, notes};
                    status = "Có bản mới " + name + " (code " + code + ")";
                } else status = "Đang dùng bản mới nhất " + currentName(app);
            } catch (Exception e) {
                status = "Chưa kiểm tra được cập nhật: " + msg(e);
            }
            final String st = status; final String[] inf = info;
            app.runOnUiThread(() -> {
                busy = false;
                if (done != null) done.run(st);
                if (inf != null) {
                    boolean nag = manual || p.getInt("ota_notified", 0) != Integer.parseInt(inf[0]);
                    if (nag) {
                        p.edit().putInt("ota_notified", Integer.parseInt(inf[0])).apply();
                        offer(app, inf, done);
                    }
                } else if (manual) Toast.makeText(app, st, Toast.LENGTH_LONG).show();
            });
        }).start();
    }

    private static void offer(Main app, String[] inf, Done done) {
        String body = "Bản mới: " + inf[1] + " (code " + inf[0] + ") · Đang dùng: " + currentName(app)
            + (inf[4].isEmpty() ? "" : "\n\n" + inf[4])
            + "\n\nApp sẽ tải APK, kiểm tra mã SHA-256, versionCode và chữ ký trùng bản hiện tại, rồi mới mở màn hình cài đặt để anh xác nhận.";
        new AlertDialog.Builder(app)
            .setTitle("Có bản cập nhật mới")
            .setMessage(body)
            .setNegativeButton("Để sau", null)
            .setPositiveButton("Tải và cài đặt", (d, i) -> download(app, inf, done))
            .show();
    }

    private static void download(Main app, String[] inf, Done done) {
        if (!app.getPackageManager().canRequestPackageInstalls()) {
            Toast.makeText(app, "Cho phép Dashboard cài ứng dụng, rồi bấm Kiểm tra bản mới lại.", Toast.LENGTH_LONG).show();
            try {
                app.startActivity(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                    Uri.parse("package:" + app.getPackageName())));
            } catch (Exception ignored) {}
            return;
        }
        busy = true;
        ProgressDialog bar = new ProgressDialog(app);
        bar.setTitle("Đang tải bản " + inf[1]);
        bar.setProgressStyle(ProgressDialog.STYLE_HORIZONTAL);
        bar.setMax(100); bar.setCancelable(false); bar.show();
        new Thread(() -> {
            try {
                File dir = new File(app.getCacheDir(), "updates"); dir.mkdirs();
                File apk = new File(dir, "Dashboard-VietHoa-v" + inf[1] + ".apk");
                HttpURLConnection c = open(inf[2]);
                int total = c.getContentLength();
                try (InputStream in = c.getInputStream(); OutputStream out = new FileOutputStream(apk)) {
                    byte[] buf = new byte[65536]; int n; long got = 0;
                    while ((n = in.read(buf)) > 0) {
                        out.write(buf, 0, n); got += n;
                        if (total > 0) { int pct = (int) (got * 100 / total);
                            app.runOnUiThread(() -> bar.setProgress(pct)); }
                    }
                }
                verify(app, apk, Integer.parseInt(inf[0]), inf[3]);
                app.runOnUiThread(() -> { bar.dismiss(); busy = false;
                    if (done != null) done.run("Đã tải và xác minh bản " + inf[1] + ", chờ xác nhận cài");
                    install(app, apk); });
            } catch (Exception e) {
                app.runOnUiThread(() -> { bar.dismiss(); busy = false;
                    String st = "Cập nhật thất bại: " + msg(e);
                    if (done != null) done.run(st);
                    Toast.makeText(app, st, Toast.LENGTH_LONG).show(); });
            }
        }).start();
    }

    /** Chặn APK sai gói, không mới hơn, sai SHA-256 hoặc khác chữ ký bản đang cài. */
    private static void verify(Context ctx, File apk, int expectCode, String expectSha) throws Exception {
        if (!expectSha.isEmpty()) {
            MessageDigest md = MessageDigest.getInstance("SHA-256");
            try (InputStream in = new FileInputStream(apk)) {
                byte[] buf = new byte[65536]; int n;
                while ((n = in.read(buf)) > 0) md.update(buf, 0, n);
            }
            StringBuilder hex = new StringBuilder();
            for (byte b : md.digest()) hex.append(String.format("%02x", b));
            if (!hex.toString().equalsIgnoreCase(expectSha)) throw new IOException("SHA-256 không khớp, đã hủy");
        }
        PackageManager pm = ctx.getPackageManager();
        PackageInfo next = pm.getPackageArchiveInfo(apk.getAbsolutePath(),
            PackageManager.GET_SIGNING_CERTIFICATES);
        if (next == null) throw new IOException("Tệp APK không đọc được");
        if (!ctx.getPackageName().equals(next.packageName)) throw new IOException("APK sai gói ứng dụng");
        if (next.getLongVersionCode() != expectCode || next.getLongVersionCode() <= currentCode(ctx))
            throw new IOException("versionCode APK không đúng bản mới");
        PackageInfo cur = pm.getPackageInfo(ctx.getPackageName(), PackageManager.GET_SIGNING_CERTIFICATES);
        if (!sameSigner(cur, next)) throw new IOException("Chữ ký APK khác bản đang cài, đã hủy");
    }

    private static boolean sameSigner(PackageInfo a, PackageInfo b) {
        try {
            Signature[] sa = a.signingInfo.getApkContentsSigners();
            Signature[] sb = b.signingInfo.getApkContentsSigners();
            if (sa.length != sb.length) return false;
            for (Signature s : sa) {
                boolean found = false;
                for (Signature t : sb) if (s.equals(t)) found = true;
                if (!found) return false;
            }
            return true;
        } catch (Exception e) { return false; }
    }

    private static void install(Main app, File apk) {
        try {
            PackageInstaller installer = app.getPackageManager().getPackageInstaller();
            PackageInstaller.SessionParams params =
                new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
            params.setAppPackageName(app.getPackageName());
            int id = installer.createSession(params);
            PackageInstaller.Session s = installer.openSession(id);
            try {
                // PackageInstaller bắt đóng hết stream ghi trước commit,
                // commit khi stream còn mở sẽ lỗi "Files still open".
                try (OutputStream out = s.openWrite("update.apk", 0, apk.length());
                     InputStream in = new FileInputStream(apk)) {
                    byte[] buf = new byte[65536]; int n;
                    while ((n = in.read(buf)) > 0) out.write(buf, 0, n);
                    s.fsync(out);
                }
                Intent result = new Intent(app, Main.InstallResult.class);
                PendingIntent pi = PendingIntent.getBroadcast(app, id, result,
                    PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_MUTABLE);
                s.commit(pi.getIntentSender());
            } catch (Exception e) {
                try { s.abandon(); } catch (Exception ignored) {}
                throw e;
            } finally {
                s.close();
            }
        } catch (Exception e) {
            Toast.makeText(app, "Không mở được cài đặt: " + msg(e), Toast.LENGTH_LONG).show();
        }
    }

    static void onInstallResult(Context c, Intent i) {
        int status = i.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            Intent confirm = i.getParcelableExtra(Intent.EXTRA_INTENT);
            if (confirm != null) {
                confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                c.startActivity(confirm);
            }
        } else if (status != PackageInstaller.STATUS_SUCCESS) {
            String m = i.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE);
            Toast.makeText(c, "Cài cập nhật chưa xong" + (m == null ? "" : ": " + m), Toast.LENGTH_LONG).show();
        }
    }

    private static HttpURLConnection open(String url) throws Exception {
        HttpURLConnection c = (HttpURLConnection) new URL(url).openConnection();
        c.setConnectTimeout(15000); c.setReadTimeout(60000);
        c.setInstanceFollowRedirects(true);
        c.setRequestProperty("User-Agent", "DashboardVietHoa-OTA");
        if (c.getResponseCode() != 200) throw new IOException("HTTP " + c.getResponseCode());
        return c;
    }
    private static String fetch(String url) throws Exception {
        try (InputStream in = open(url).getInputStream();
             ByteArrayOutputStream out = new ByteArrayOutputStream()) {
            byte[] buf = new byte[8192]; int n;
            while ((n = in.read(buf)) > 0 && out.size() < 262144) out.write(buf, 0, n);
            return out.toString("UTF-8");
        }
    }
    private static int intField(String json, String key) {
        Matcher m = Pattern.compile("\"" + key + "\"\\s*:\\s*(\\d+)").matcher(json);
        return m.find() ? Integer.parseInt(m.group(1)) : 0;
    }
    private static String strField(String json, String key) {
        Matcher m = Pattern.compile("\"" + key + "\"\\s*:\\s*\"((?:[^\"\\\\]|\\\\.)*)\"").matcher(json);
        if (!m.find()) return "";
        return m.group(1).replace("\\n", "\n").replace("\\\"", "\"").replace("\\\\", "\\");
    }
    private static String msg(Exception e) {
        String m = e.getMessage();
        return m == null || m.isEmpty() ? e.getClass().getSimpleName() : m;
    }
}
