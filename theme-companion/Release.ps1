$ErrorActionPreference='Stop'
& "$PSScriptRoot/Build.ps1"
$release=Join-Path $PSScriptRoot '../target/release'
$dest=Join-Path $release 'Dashboard-1.5'
New-Item -ItemType Directory -Force $dest | Out-Null
$tools=Join-Path $PSScriptRoot '../tools/scrcpy'
Copy-Item "$release/Dashboard-VietHoa.apk","$PSScriptRoot/Monitor.ps1","$PSScriptRoot/README.md","$tools/adb.exe","$tools/AdbWinApi.dll","$tools/AdbWinUsbApi.dll" -Destination $dest
[IO.File]::WriteAllText("$dest/watch.sh",[IO.File]::ReadAllText("$PSScriptRoot/watch.sh").Replace("`r`n","`n"))
foreach ($entry in @{'Cai-dat'='-Install';'Theo-doi'='';'Dung'='-Stop'}.GetEnumerator()) {
    @('@echo off',('powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0Monitor.ps1" '+$entry.Value),'pause') | Set-Content "$dest/$($entry.Key).cmd" -Encoding Ascii
}
Compress-Archive -LiteralPath $dest -DestinationPath "$dest.zip" -Force
