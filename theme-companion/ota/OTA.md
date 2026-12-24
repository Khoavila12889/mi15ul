# Cập nhật OTA Dashboard Việt hoá

## Cơ chế (host tạm AWS VPS từ 24/12/2026)
- App kiểm tra `version.json` trên AWS VPS, thử lần lượt:
  1. `http://100.93.33.84:8097/version.json` (Tailscale — đường chính, điện thoại bật Tailscale)
  2. `http://13.238.115.254:8097/version.json` (IP public dự phòng; hiện AWS Security Group chưa mở 8097 nên chưa dùng được)
- Kiểm tra khi mở app (tối đa 6 giờ/lần) hoặc bấm **Cập nhật ứng dụng → Kiểm tra bản mới**.
- `apkUrl` trong version.json là tên file, app tự ghép với host nào trả lời được.
- Có `versionCode` lớn hơn bản đang cài thì hiện hộp thoại báo bản mới + ghi chú.
  Không tự tải/cài khi chưa bấm **Tải và cài đặt**.
- Trước khi cài, app xác minh: SHA-256 khớp `version.json`, đúng gói `vn.dashboard.theme`,
  `versionCode` đúng và mới hơn, chữ ký trùng bản đang cài. Sai bất kỳ mục nào là hủy.
- Cài qua PackageInstaller, hệ thống hiện màn hình xác nhận. Lần đầu cần cấp quyền
  "Cài ứng dụng không rõ nguồn" cho Dashboard (app tự mở đúng trang cài đặt).
- Manifest bật `usesCleartextTraffic` vì host tạm là HTTP; có domain HTTPS thì tắt đi.

## Hạ tầng VPS
- Thư mục: `/home/ubuntu/dashboard-ota/` (version.json + APK các bản).
- Container Docker `dashboard-ota` (nginx:alpine, `--restart unless-stopped`),
  `-p 0.0.0.0:8097:80 -v /home/ubuntu/dashboard-ota:/usr/share/nginx/html:ro`.
- Thay file trong thư mục là OTA cập nhật ngay, không cần restart container.

## Phát hành bản mới
1. Tăng `versionCode` + `versionName` trong `theme-companion/AndroidManifest.xml`.
2. Build: `bash theme-companion/ota/build-apk.sh <versionName>` (in SHA-256).
3. Cập nhật `theme-companion/ota/version.json`: versionCode, versionName,
   apkUrl = `Dashboard-VietHoa-v<versionName>.apk`, sha256, notes.
4. Upload APK + version.json vào `/home/ubuntu/dashboard-ota/` trên VPS
   (S-remote upload hoặc scp khi có SSH).
5. Verify: `curl http://100.93.33.84:8097/version.json` trả bản mới, APK HEAD 200.
6. Máy đang dùng bản cũ (≥2.2) mở app + bật Tailscale sẽ tự báo bản mới.

## Lưu ý chữ ký
APK ký bằng `~/.android/debug.keystore` của máy build này. Bản OTA sau phải ký cùng khóa,
nếu không app sẽ hủy cập nhật (chữ ký khác) và Android cũng không cho cài đè.
Giữ file keystore này an toàn, không đưa lên Git.
