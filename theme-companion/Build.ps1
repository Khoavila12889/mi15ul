$ErrorActionPreference='Stop'
$themeHash=(Get-FileHash -Algorithm SHA1 -LiteralPath "$PSScriptRoot/assets/MTZVN2027.mtz").Hash
if ($themeHash -ne '32d28914853ba45dd8c268ca70eb004acc180d7f') {
    throw 'Changed MTZ archive. Update Rules.SAMPLES, Guard.ID_2027 and watch.sh together.'
}
$bt=Join-Path $env:ANDROID_HOME 'build-tools/36.0.0'
$lib=Join-Path $env:ANDROID_HOME 'platforms/android-36/android.jar'
$out=Join-Path $PSScriptRoot '../target/theme-companion'
$dest=Join-Path $PSScriptRoot '../target/release/Dashboard-VietHoa.apk'
New-Item -ItemType Directory -Force "$out/classes","$PSScriptRoot/../target/release" | Out-Null
function Assert-BuildSuccess { if ($LASTEXITCODE) { throw "Build failed ($LASTEXITCODE)" } }
Push-Location $out
try {
    & "$bt/aapt.exe" package -f -M "$PSScriptRoot/AndroidManifest.xml" -S "$PSScriptRoot/res" -A "$PSScriptRoot/assets" -I $lib -F raw.apk
    Assert-BuildSuccess
    javac -encoding UTF-8 --release 11 -cp $lib -d classes "$PSScriptRoot/Main.java" "$PSScriptRoot/Guard.java" "$PSScriptRoot/Rules.java" "$PSScriptRoot/Probe.java" "$PSScriptRoot/Dashboard.java" "$PSScriptRoot/Retention.java" "$PSScriptRoot/Updater.java"
    Assert-BuildSuccess
    $files=(Get-ChildItem classes -Filter *.class -Recurse).FullName
    java -cp "$bt/lib/d8.jar" com.android.tools.r8.D8 --lib $lib --min-api 28 --output . $files
    Assert-BuildSuccess
    & "$bt/aapt.exe" add raw.apk classes.dex
    Assert-BuildSuccess
    & "$bt/zipalign.exe" -f 4 raw.apk aligned.apk
    Assert-BuildSuccess
    $key="$env:USERPROFILE/.android/debug.keystore"
    java -jar "$bt/lib/apksigner.jar" sign --ks $key --ks-key-alias androiddebugkey --ks-pass pass:android --out $dest aligned.apk
    Assert-BuildSuccess
    java -jar "$bt/lib/apksigner.jar" verify --verbose $dest
    Assert-BuildSuccess
    & "$bt/aapt.exe" dump badging $dest | Select-String 'package:|launchable-activity:|targetSdkVersion'
} finally { Pop-Location }
