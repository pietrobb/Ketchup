# V9 customer steps in the Android Kečup Viewer on the single connected
# emulator, by touch through adb: the author's export opens with its scene,
# dimension and the board's notes, a comment with an arrow onto the board is
# saved through Android's save dialog, and the author's Kečup opens it with the
# customer's view, board and arrow (viewer/android/tests/customer_steps.py).
# Builds a debug x86_64 Viewer with -UiProbe first. The Viewer's data on the
# device are cleared, so run it on a test emulator started without a window:
#   emulator -avd <name> -no-window -gpu host -no-audio -no-boot-anim
#   scripts\windows\check-android-viewer-workflow.ps1
[CmdletBinding(PositionalBinding = $false)]
param(
    [string]$Apk = "target\viewer-android\ketchup-viewer-probe.apk",
    # Screenshots and the saved comments file.
    [string]$Out = "target\android-steps",
    # Uses an APK built earlier with -UiProbe.
    [switch]$NoBuild
)
$ErrorActionPreference = "Stop"
$root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
Push-Location $root
try {
    if (-not $NoBuild) {
        & (Join-Path $PSScriptRoot "build-android-viewer.ps1") -Abi x86_64 -UiProbe -Output $Apk
    }
    $env:KETCHUP_VIEWER_APK = (Resolve-Path $Apk).Path
    & python viewer\android\tests\customer_steps.py $Out
    exit $LASTEXITCODE
} finally {
    Pop-Location
}
