#!/usr/bin/env bash
# Build Dashboard Việt hoá APK (Linux). Dùng: bash theme-companion/ota/build-apk.sh <versionName>
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
VER="${1:?Thiếu versionName, ví dụ 1.9}"
JAVA_HOME="${JAVA_HOME:-$HOME/workspace/tools/jdk}"
ANDROID_HOME="${ANDROID_HOME:-$HOME/workspace/tools/android-sdk}"
BT="$ANDROID_HOME/build-tools/36.0.0"
LIB="$ANDROID_HOME/platforms/android-36/android.jar"
KEYSTORE="${KEYSTORE:-$HOME/.android/debug.keystore}"
OUT="$ROOT/target/theme-companion"
DEST="$ROOT/target/release/Dashboard-VietHoa-v$VER.apk"
mkdir -p "$OUT/classes" "$ROOT/target/release"
# .mtz nhị phân không đẩy qua GitHub connector: clone về thì dựng lại từ MTZOS4.mtz
if [ ! -f "$ROOT/theme-companion/assets/MTZVN2027.mtz" ]; then
  python3 "$ROOT/themes/build_mtzvn2027.py"
  cp "$ROOT/themes/MTZVN2027.mtz" "$ROOT/theme-companion/assets/MTZVN2027.mtz"
fi
"$BT/aapt" package -f -M "$ROOT/theme-companion/AndroidManifest.xml" \
  -S "$ROOT/theme-companion/res" -A "$ROOT/theme-companion/assets" -I "$LIB" -F "$OUT/raw.apk"
"$JAVA_HOME/bin/javac" -encoding UTF-8 --release 11 -cp "$LIB:$ROOT/theme-companion/libs/shizuku-api.jar:$ROOT/theme-companion/libs/shizuku-provider.jar" -d "$OUT/classes" \
  "$ROOT"/theme-companion/Main.java "$ROOT"/theme-companion/Guard.java \
  "$ROOT"/theme-companion/Rules.java "$ROOT"/theme-companion/Probe.java \
  "$ROOT"/theme-companion/Dashboard.java "$ROOT"/theme-companion/Retention.java \
  "$ROOT"/theme-companion/Updater.java "$ROOT"/theme-companion/Unlock.java
cd "$OUT"
"$JAVA_HOME/bin/java" -cp "$BT/lib/d8.jar" com.android.tools.r8.D8 --lib "$LIB" --min-api 28 \
  --output . $(find classes -name '*.class') "$ROOT/theme-companion/libs/shizuku-api.jar" "$ROOT/theme-companion/libs/shizuku-provider.jar"
"$BT/aapt" add raw.apk classes.dex >/dev/null
"$BT/zipalign" -f 4 raw.apk aligned.apk
"$JAVA_HOME/bin/java" -jar "$BT/lib/apksigner.jar" sign --ks "$KEYSTORE" \
  --ks-key-alias androiddebugkey --ks-pass pass:android --out "$DEST" aligned.apk
"$JAVA_HOME/bin/java" -jar "$BT/lib/apksigner.jar" verify "$DEST"
echo "APK: $DEST"
"$BT/aapt" dump badging "$DEST" | head -2
sha256sum "$DEST"
