param([string]$Serial, [switch]$Stop, [switch]$Install, [switch]$Day)
$ErrorActionPreference='Stop'
$adb=Join-Path $PSScriptRoot 'adb.exe'
if (!(Test-Path $adb)) { $adb=(Resolve-Path "$PSScriptRoot/../tools/scrcpy/adb.exe").Path }
if (!$Serial) {
    $online=@(& $adb devices | ForEach-Object { if ($_ -match '^(\S+)\s+device\s*$') { $Matches[1] } })
    if ($online.Count -gt 1) {
        $ids=@(foreach ($link in $online) {
            $id=& $adb -s $link shell getprop ro.serialno
            if ($LASTEXITCODE -or !$id -or $id -eq 'unknown') { throw 'Specify one device with -Serial.' }
            $id.Trim()
        })
        if (@($ids | Select-Object -Unique).Count -ne 1) { throw 'Multiple phones. Specify one with -Serial.' }
    }
    if ($online.Count) { $Serial=$online[0] }
}
if (!$Serial -or $Serial -eq 'unknown') { throw 'Specify one ADB device with -Serial.' }
function Invoke-Phone {
    & $adb -s $Serial @args
    if ($LASTEXITCODE) { throw "ADB failed ($LASTEXITCODE)" }
}
$dir='/data/local/tmp/vn.dashboard.theme'
if ($Stop) {
    Invoke-Phone shell "echo stop > $dir/session"
    Write-Output 'Monitoring stopped. Sleeping process exits within 5 minutes.'
    return
}
if ($Install) {
    $apk=Join-Path $PSScriptRoot 'Dashboard-VietHoa.apk'
    if (!(Test-Path $apk)) { $apk=(Resolve-Path "$PSScriptRoot/../target/release/Dashboard-VietHoa.apk").Path }
    Invoke-Phone install --no-incremental -r $apk
}
if (!(Invoke-Phone shell 'pm path vn.dashboard.theme' | Select-String '^package:')) { throw 'Install Dashboard-VietHoa.apk first.' }
if (!$Day) { Invoke-Phone shell 'am start --user 0 -n vn.dashboard.theme/.Main' }
Invoke-Phone shell "mkdir -p $dir"
Invoke-Phone push "$PSScriptRoot/watch.sh" "$dir/watch.sh"
$token=[guid]::NewGuid().ToString('N')
if ($Day) { $token="day-$token" }
Invoke-Phone shell "echo $token > $dir/session; nohup sh $dir/watch.sh </dev/null >$dir/log 2>&1 &"
for ($i=0;$i -lt 10;$i++) {
    Start-Sleep -Seconds 1
    $result=Invoke-Phone shell "cat $dir/result 2>/dev/null || true"
    if ($result -match "^$token ([0-4])") {
        Write-Output (@('Settings file present','Settings file absent','Settings file changed','Theme unreadable','Check primary locale')[[int]$Matches[1]])
        return
    }
}
Invoke-Phone shell "cat $dir/log"
throw 'No monitor response.'
