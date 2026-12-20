# V9 robustness of the Android Kečup Viewer on the single connected emulator or phone,
# checked through adb and logcat only, without taps:
#   1. a damaged or foreign package, at the start or handed over by another
#      app, is refused with what is wrong and the Viewer keeps running;
#   2. comments made on an earlier export, handed over while the export the
#      author changed since is open, are refused as belonging to another one;
#   3. comments the Viewer keeps survive `am force-stop` and a new start with
#      the same bytes, and open again as saved.
# The Viewer's data on the device are cleared first (pm clear), so run it on
# a test emulator, started without a window:
#   emulator -avd <name> -no-window -gpu host -no-audio -no-boot-anim
# and the Viewer built debuggable, so run-as can read the kept session:
#   scripts\windows\build-android-viewer.ps1 -Abi x86_64 -Debuggable
#   scripts\windows\check-android-viewer-robustness.ps1
[CmdletBinding(PositionalBinding = $false)]
param(
    [string]$Apk = "target\viewer-android\ketchup-viewer-debug.apk",
    [int]$TimeoutSeconds = 60
)
$ErrorActionPreference = "Stop"
$root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
$sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { Join-Path $env:LOCALAPPDATA "Android\Sdk" }
$adb = Join-Path $sdk "platform-tools\adb.exe"
$app = "sk.ketchup.viewer"
$dir = "/sdcard/Android/data/$app/files"
$fixtures = Join-Path $root "crates\ketchup-app\tests\fixtures\viewer_round_trip"
$model = Join-Path $fixtures "model.ketchup-view"
$comments = Join-Path $fixtures "android.ketchup-comments"
$changed = Join-Path $root "crates\ketchup-viewer\tests\fixtures\changed-model.ketchup-view"
$work = Join-Path $root "target\android-robustness"
New-Item $work -ItemType Directory -Force | Out-Null

function Adb {
    # adb reports progress on stderr, which Stop would treat as a failure.
    $ErrorActionPreference = "Continue"
    $out = & $adb @args 2>&1
    if ($LASTEXITCODE -ne 0) { throw "adb $($args -join ' ') failed: $out" }
    $out
}

function Push([string]$Local, [string]$Name) {
    Adb push $Local "$dir/$Name" | Out-Null
}

function Uri([string]$Name) { "file://$dir/$Name" }

# Hands `name` over as another app's "open with" does.
function HandOver([string]$Name) {
    Adb shell am start -W -n "$app/.ViewerActivity" -a android.intent.action.VIEW -d (Uri $Name) | Out-Null
}

function Log { (Adb logcat -d -s "KetchupViewer:*") -join "`n" }

# The first Viewer log line matching `pattern`, waited for.
function WaitFor([string]$Pattern) {
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        $line = (Log) -split "`n" | Where-Object { $_ -match $Pattern } | Select-Object -First 1
        if ($line) { return $line.Trim() }
        Start-Sleep -Milliseconds 500
    }
    throw "No Viewer log line matching '$Pattern' within $TimeoutSeconds s:`n$(Log)"
}

# The Viewer's process id, "" when it does not run (pidof then fails).
function Running { ((Adb shell "pidof $app || true") -join "").Trim() }

# The Viewer still runs, never panicked and Android recorded no crash.
function AssertAlive([string]$Case) {
    if (-not (Running)) { throw "${Case}: the Viewer is not running:`n$(Log)" }
    if ((Log) -match "panicked") { throw "${Case}: the Viewer panicked:`n$(Log)" }
    $crash = (Adb logcat -d -b crash) -join "`n"
    if ($crash -match [regex]::Escape($app)) { throw "${Case}: Android recorded a crash:`n$crash" }
}

function Fresh {
    Adb shell am force-stop $app | Out-Null
    Adb shell pm clear $app | Out-Null
    Adb shell mkdir -p $dir | Out-Null
    Adb logcat -b all -c | Out-Null
}

function Pass([string]$Case, [string]$Line) {
    Write-Output "PASS $Case"
    Write-Output "     $Line"
}

Adb install -r (Join-Path $root $Apk) | Out-Null
if (((Adb shell run-as $app id) -join "") -notmatch "uid=") {
    throw "run-as cannot read the Viewer's data; build it with build-android-viewer.ps1 -Debuggable"
}
$avd = ((Adb shell getprop ro.boot.qemu.avd_name) -join "").Trim()
$release = ((Adb shell getprop ro.build.version.release) -join "").Trim()
$model_name = ((Adb shell getprop ro.product.model) -join "").Trim()
$device = if ($avd) { "emulator $avd" } else { "phone $model_name" }
Write-Output "Device: $device, Android $release"

# Test files made from the round-trip fixtures.
$bytes = [System.IO.File]::ReadAllBytes($model)
$cut = Join-Path $work "cut.ketchup-view"
[System.IO.File]::WriteAllBytes($cut, [byte[]]$bytes[0..([int]($bytes.Length / 2))])
$foreign = Join-Path $root "pic\splash.png"
$notComments = Join-Path $work "other.json"
[System.IO.File]::WriteAllText($notComments, '{"format":"something-else","version":1}')

# 1. Damaged and foreign packages.
Fresh
Push $cut "model.ketchup-view"
Adb shell am start -W -n "$app/.ViewerActivity" | Out-Null
Pass "1a cut-short start package refused" (WaitFor "E KetchupViewer: .*viewer\.package\.invalid at (header|payload)")
AssertAlive "1a"

Fresh
Push $foreign "model.ketchup-view"
Adb shell am start -W -n "$app/.ViewerActivity" | Out-Null
Pass "1b foreign start file (PNG picture) refused" (WaitFor "E KetchupViewer: .*viewer\.package\.invalid")
AssertAlive "1b"

Push $model "model.ketchup-view"
Push $cut "cut.ketchup-view"
Push $notComments "other.json"
HandOver "model.ketchup-view"
WaitFor "Opened .*model\.ketchup-view: \d+ components" | Out-Null
Adb logcat -c | Out-Null
HandOver "cut.ketchup-view"
Pass "1c cut-short package handed over refused" (WaitFor "E KetchupViewer: .*files: .*viewer\.package\.invalid at (header|payload)")
AssertAlive "1c"
Adb logcat -c | Out-Null
HandOver "other.json"
Pass "1d foreign JSON handed over refused" (WaitFor "E KetchupViewer: .*files: ")
AssertAlive "1d"
if ((Log) -match "Opened ") { throw "1c/1d: a refused file replaced the open model:`n$(Log)" }

# 2. Comments of the earlier export on the changed one.
Fresh
Push $changed "changed-model.ketchup-view"
Push $comments "android.ketchup-comments"
HandOver "changed-model.ketchup-view"
WaitFor "Opened .*changed-model\.ketchup-view: \d+ components, \d+ scenes, 0 comments" | Out-Null
HandOver "android.ketchup-comments"
Pass "2 comments of another export refused" (WaitFor "E KetchupViewer: .*comments\.export: These comments belong to a different export")
AssertAlive "2"
if ((Log) -match "Opened .*android\.ketchup-comments") { throw "2: the comments opened on the changed export:`n$(Log)" }

# 3. Kept comments across force-stop and a new start.
Fresh
Push $model "model.ketchup-view"
Push $comments "android.ketchup-comments"
HandOver "model.ketchup-view"
WaitFor "Opened .*model\.ketchup-view: \d+ components" | Out-Null
HandOver "android.ketchup-comments"
$opened = WaitFor "Opened .*android\.ketchup-comments: \d+ components, \d+ scenes, 1 comments"
$kept = "files/session.ketchup-comments"
# The SHA-256 of the comments the Viewer keeps in its private storage, or "".
function KeptDigest { (((Adb shell run-as $app "sha256sum $kept 2>/dev/null || true") -join "") -split "\s+")[0] }
$deadline = (Get-Date).AddSeconds($TimeoutSeconds)
$before = KeptDigest
while ($before -notmatch "^[0-9a-f]{64}$" -and (Get-Date) -lt $deadline) {
    Start-Sleep -Milliseconds 500
    $before = KeptDigest
}
if ($before -notmatch "^[0-9a-f]{64}$") { throw "3: the Viewer kept no comments within $TimeoutSeconds s:`n$(Log)" }
& cmd /c "`"$adb`" exec-out run-as $app cat $kept > `"$(Join-Path $work 'kept-before.ketchup-comments')`""
$handed = (Get-FileHash $comments -Algorithm SHA256).Hash.ToLower()
Adb shell am force-stop $app | Out-Null
if (Running) { throw "3: the Viewer still runs after am force-stop" }
Adb logcat -b all -c | Out-Null
Adb shell am start -W -n "$app/.ViewerActivity" | Out-Null
$restored = WaitFor "Opened the kept session: \d+ components, \d+ scenes, 1 comments, unsaved false"
AssertAlive "3"
$after = KeptDigest
& cmd /c "`"$adb`" exec-out run-as $app cat $kept > `"$(Join-Path $work 'kept-after.ketchup-comments')`""
if ($after -ne $before) { throw "3: the kept comments changed across the restart: $before before, $after after" }
Pass "3 kept comment survives force-stop and restart" $restored
Write-Output "     handed over: $opened"
Write-Output "     kept SHA-256 before force-stop $before, after restart $after"
if ($before -eq $handed) {
    Write-Output "     the same bytes as the handed-over android.ketchup-comments"
} else {
    Write-Output "     handed-over file SHA-256 $handed (the Viewer writes the comments it keeps itself)"
}
Write-Output "ALL PASSED"
