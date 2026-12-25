package vn.dashboard.theme;

import android.app.AlertDialog;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.Uri;
import java.io.BufferedReader;
import java.io.InputStreamReader;
import rikka.shizuku.Shizuku;

// Mo khoa Tro nang khong can PC, theo co che Pro Max: Pro Max khong dung
// AccessibilityService, no dung Shizuku (ghep Wireless debugging ngay tren
// dien thoai) de co quyen shell. Dashboard dung Shizuku de chay dung lenh
// ADB mo khoa Restricted Settings + bat Guard, khong can PC.
final class Unlock {
    private static final int REQ = 1001;
    private static boolean listenerAdded;

    static void run(Main app, Runnable done) {
        boolean alive;
        try { alive = Shizuku.pingBinder(); } catch (Throwable t) { alive = false; }
        if (!alive) { guide(app); return; }
        if (Shizuku.checkSelfPermission() == PackageManager.PERMISSION_GRANTED) {
            exec(app, done); return;
        }
        if (!listenerAdded) {
            listenerAdded = true;
            Shizuku.addRequestPermissionResultListener((code, result) -> {
                if (code == REQ && result == PackageManager.PERMISSION_GRANTED)
                    app.runOnUiThread(() -> exec(app, done));
                else app.runOnUiThread(() -> dialog(app, "Chưa cấp quyền Shizuku",
                    "Anh bấm Cho phép trong hộp thoại Shizuku rồi thử lại."));
            });
        }
        try { Shizuku.requestPermission(REQ); }
        catch (Throwable t) { guide(app); }
    }

    private static void exec(Main app, Runnable done) {
        new Thread(() -> {
            String svc = "vn.dashboard.theme/vn.dashboard.theme.Guard";
            String cmd = "appops set --uid vn.dashboard.theme ACCESS_RESTRICTED_SETTINGS allow; "
                + "cur=$(settings get secure enabled_accessibility_services); "
                + "case \"$cur\" in *\"" + svc + "\"*) ;; null|\"\") settings put secure enabled_accessibility_services " + svc + ";; "
                + "*) settings put secure enabled_accessibility_services \"$cur:" + svc + "\";; esac; "
                + "settings put secure accessibility_enabled 1; echo OK";
            String out = "";
            try {
                Process p = Shizuku.newProcess(new String[]{"sh", "-c", cmd}, null, null);
                BufferedReader r = new BufferedReader(new InputStreamReader(p.getInputStream()));
                String line; StringBuilder sb = new StringBuilder();
                while ((line = r.readLine()) != null) sb.append(line).append('\n');
                p.waitFor(); out = sb.toString().trim();
            } catch (Throwable t) { out = "Lỗi: " + t.getMessage(); }
            final String result = out;
            app.runOnUiThread(() -> {
                Guard.audit(app);
                if (done != null) done.run();
                dialog(app, result.contains("OK") ? "Đã mở khoá Trợ năng" : "Chưa mở khoá được",
                    result.contains("OK")
                        ? "Đã chạy lệnh mở khoá qua Shizuku, không cần PC. Kiểm tra dòng Quyền Trợ năng: phải hiện Đã kết nối."
                        : "Shizuku trả về: " + result + "\nAnh mở Shizuku, chắc chắn đang chạy (Started) rồi thử lại.");
            });
        }).start();
    }

    private static void guide(Main app) {
        new AlertDialog.Builder(app)
            .setTitle("Mở khoá Trợ năng không cần PC")
            .setMessage("Dashboard cài ngoài CH Play nên Android/HyperOS khoá Trợ năng (Restricted Settings), "
                + "bật tay không được và HyperOS ẩn menu Allow restricted settings.\n\n"
                + "Cách Pro Max dùng: Shizuku ghép Wireless debugging ngay trên điện thoại, không cần PC.\n\n"
                + "1. Cài Shizuku (nút Tải Shizuku).\n"
                + "2. Mở Shizuku → Start via Wireless debugging → Pairing, nhập mã ghép nối trong "
                + "Cài đặt → Tuỳ chọn nhà phát triển → Gỡ lỗi không dây → Ghép nối bằng mã.\n"
                + "3. Bấm Start trong Shizuku, quay lại đây bấm lại dòng này và Cho phép.")
            .setPositiveButton("Mở Shizuku", (d, w) -> open(app, "moe.shizuku.privileged.api"))
            .setNeutralButton("Tải Shizuku", (d, w) -> {
                try { app.startActivity(new Intent(Intent.ACTION_VIEW,
                    Uri.parse("market://details?id=moe.shizuku.privileged.api"))); }
                catch (Throwable t) { dialog(app, "Không mở được CH Play", "Anh tìm Shizuku trong CH Play."); }
            })
            .setNegativeButton("Đóng", null).show();
    }

    private static void open(Main app, String pkg) {
        Intent i = app.getPackageManager().getLaunchIntentForPackage(pkg);
        if (i != null) app.startActivity(i);
        else dialog(app, "Chưa cài Shizuku", "Anh bấm Tải Shizuku trước.");
    }

    private static void dialog(Main app, String title, String msg) {
        new AlertDialog.Builder(app).setTitle(title).setMessage(msg)
            .setPositiveButton("Đã hiểu", null).show();
    }
}
