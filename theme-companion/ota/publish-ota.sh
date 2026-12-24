#!/usr/bin/env bash
# Phát hành OTA Dashboard Việt hoá lên GitHub (repo Khoavila12889/mi15ul).
# Dùng: bash theme-companion/ota/publish-ota.sh <versionName> <versionCode> "<ghi chú>"
# Yêu cầu: đã tăng versionCode/versionName trong AndroidManifest.xml, gh đã đăng nhập (gh auth login).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
VER="${1:?Thiếu versionName}"; CODE="${2:?Thiếu versionCode}"; NOTES="${3:-Bản cập nhật $VER}"
APK="$ROOT/target/release/Dashboard-VietHoa-v$VER.apk"
bash "$ROOT/theme-companion/ota/build-apk.sh" "$VER"
SHA="$(sha256sum "$APK" | cut -d' ' -f1)"
cat > "$ROOT/theme-companion/ota/version.json" <<EOF
{
  "versionCode": $CODE,
  "versionName": "$VER",
  "apkUrl": "https://github.com/Khoavila12889/mi15ul/releases/download/dashboard-v$VER/Dashboard-VietHoa-v$VER.apk",
  "sha256": "$SHA",
  "notes": "$NOTES"
}
EOF
cd "$ROOT"
git add theme-companion/ota/version.json theme-companion/AndroidManifest.xml
git commit -m "Dashboard Việt hoá $VER (code $CODE) + OTA version.json" || true
git push
gh release create "dashboard-v$VER" "$APK" --repo Khoavila12889/mi15ul \
  --title "Dashboard Việt hoá $VER" --notes "$NOTES" \
  || gh release upload "dashboard-v$VER" "$APK" --repo Khoavila12889/mi15ul --clobber
echo "Đã phát hành OTA $VER. App bản cũ mở lên sẽ tự báo bản mới (tối đa 6 giờ/lần) hoặc bấm Kiểm tra bản mới."
