$ErrorActionPreference='Stop'
$release=Join-Path $PSScriptRoot '../target/release'
$dest=Join-Path $release 'Dashboard-VietHoa'
New-Item -ItemType Directory -Force $dest | Out-Null
New-Item -ItemType Directory -Force "$dest/themes" | Out-Null
Copy-Item "$PSScriptRoot/../themes/*.mtz","$PSScriptRoot/../themes/metadata_template.json","$PSScriptRoot/../themes/theme.toml" -Destination "$dest/themes"
Copy-Item "$release/android-dashboard.exe","$release/Dashboard-VietHoa.apk","$PSScriptRoot/Monitor.ps1","$PSScriptRoot/README.md","$PSScriptRoot/../LICENSE" -Destination $dest
$tools="$PSScriptRoot/../tools/scrcpy"
Copy-Item "$tools/adb.exe","$tools/AdbWinApi.dll","$tools/AdbWinUsbApi.dll" -Destination $dest
[IO.File]::WriteAllText("$dest/watch.sh",[IO.File]::ReadAllText("$PSScriptRoot/watch.sh").Replace("`r`n","`n"))
foreach ($entry in @{'Cai-dat'='-Install';'Theo-doi'='';'Dung'='-Stop'}.GetEnumerator()) {
    @('@echo off',('powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0Monitor.ps1" '+$entry.Value),'pause') | Set-Content "$dest/$($entry.Key).cmd" -Encoding Ascii
}
Compress-Archive -LiteralPath $dest -DestinationPath "$release/Dashboard-VietHoa-Windows.zip" -Force
