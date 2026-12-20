# V9 customer steps in the Android Kečup Viewer on the single connected
# emulator or phone, by touch through adb: the author's export opens with its
# scene, dimension and the board's notes, a comment with an arrow onto the board
# is saved through Android's save dialog, and the author's Kečup opens it with
# the customer's view, board and arrow (viewer/android/tests/customer_steps.py).
# Builds a debuggable debug Viewer with -UiProbe for the device's ABI first.
# The Viewer's data on the device are cleared, so run it on a test emulator
# started without a window, or on a phone that is unlocked:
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
        $sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { Join-Path $env:LOCALAPPDATA "Android\Sdk" }
        $abi = ((& (Join-Path $sdk "platform-tools\adb.exe") shell getprop ro.product.cpu.abi) -join "").Trim()
        if ($LASTEXITCODE -ne 0 -or -not $abi) { throw "No connected device or emulator (adb devices)" }
        # Debuggable: on a phone in another language the steps set the Viewer's own language through run-as.
        & (Join-Path $PSScriptRoot "build-android-viewer.ps1") -Abi $abi -UiProbe -Debuggable -Output $Apk
    }
    $env:KETCHUP_VIEWER_APK = (Resolve-Path $Apk).Path
    & python viewer\android\tests\customer_steps.py $Out
    exit $LASTEXITCODE
} finally {
    Pop-Location
}
