#!/bin/bash
# Builds "Ketchup Viewer.app" for the iPhone simulator, unsigned for devices
# (ad-hoc signed, as the simulator needs), registered for .ketchup-view and
# .ketchup-comments and with its Documents folder shown in the Files app.
#
#   scripts/macos/build-viewer-ios.sh [--output DIR] [--run DEVICE] [--benchmark]
#
# --run boots the simulator DEVICE (a name or UDID from `xcrun simctl list
# devices`) without the Simulator window, installs the app, puts the sample
# package in its Documents folder, starts it and saves a screenshot beside the
# app. A real iPhone needs a signing identity and a provisioning profile; this
# script makes neither. --benchmark builds a Viewer that measures a package put
# in its Library/Caches (benchmark-viewer-ios.sh); never for customers.
set -euo pipefail

repo="$(cd "$(dirname "$0")/../.." && pwd)"
version="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$repo/Cargo.toml")"
source "$repo/scripts/macos/bundle-version.sh"
versions="$(bundle_versions "$version")"
read -r short_version bundle_version <<<"$versions"
output="$repo/artifacts/ios-viewer/$version"
device=""
features=()
while [ $# -gt 0 ]; do
    case "$1" in
        --output) output="$2"; shift 2 ;;
        --run) device="$2"; shift 2 ;;
        --benchmark) features=(--features benchmark); shift ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
done

name="Ketchup Viewer"
identifier="sk.ketchup.viewer"
app="$output/$name.app"
target=aarch64-apple-ios-sim

cd "$repo"
rustup target add "$target" >/dev/null
cargo build --locked --release -p ketchup-viewer-ios --target "$target" ${features[@]+"${features[@]}"}

rm -rf "$app"
mkdir -p "$app"
cp "target/$target/release/ketchup-viewer-ios" "$app/ketchup-viewer"

# The app icon is the bottle from the splash picture, as on the Mac.
sips -c 560 560 --cropOffset 375 570 pic/splash.png --out "$app/AppIcon60x60@2x.png" >/dev/null
sips -z 120 120 "$app/AppIcon60x60@2x.png" >/dev/null
sips -c 560 560 --cropOffset 375 570 pic/splash.png --out "$app/AppIcon60x60@3x.png" >/dev/null
sips -z 180 180 "$app/AppIcon60x60@3x.png" >/dev/null

cat > "$app/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>$name</string>
    <key>CFBundleDisplayName</key><string>$name</string>
    <key>CFBundleIdentifier</key><string>$identifier</string>
    <key>CFBundleExecutable</key><string>ketchup-viewer</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$short_version</string>
    <key>CFBundleVersion</key><string>$bundle_version</string>
    <key>CFBundleSupportedPlatforms</key><array><string>iPhoneSimulator</string></array>
    <key>CFBundleIcons</key>
    <dict>
        <key>CFBundlePrimaryIcon</key>
        <dict><key>CFBundleIconFiles</key><array><string>AppIcon60x60</string></array></dict>
    </dict>
    <key>LSRequiresIPhoneOS</key><true/>
    <key>MinimumOSVersion</key><string>15.0</string>
    <key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
    <!-- Without a launch screen iOS letterboxes the app to an old iPhone size. -->
    <key>UILaunchScreen</key><dict/>
    <key>UISupportedInterfaceOrientations</key>
    <array>
        <string>UIInterfaceOrientationPortrait</string>
        <string>UIInterfaceOrientationLandscapeLeft</string>
        <string>UIInterfaceOrientationLandscapeRight</string>
    </array>
    <!-- Documents shows in the Files app; "Open in" copies a file into the
         app's tmp, which the Viewer moves to Documents/Inbox, where it is
         found (viewer/ios/src/open_in.rs, documents.rs). -->
    <key>UIFileSharingEnabled</key><true/>
    <key>LSSupportsOpeningDocumentsInPlace</key><false/>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key><string>Ketchup Viewer Package</string>
            <key>CFBundleTypeRole</key><string>Viewer</string>
            <key>LSHandlerRank</key><string>Owner</string>
            <key>LSItemContentTypes</key><array><string>sk.ketchup.view-package</string></array>
        </dict>
        <dict>
            <key>CFBundleTypeName</key><string>Ketchup Viewer Comments</string>
            <key>CFBundleTypeRole</key><string>Viewer</string>
            <key>LSHandlerRank</key><string>Owner</string>
            <key>LSItemContentTypes</key><array><string>sk.ketchup.view-comments</string></array>
        </dict>
    </array>
    <key>UTExportedTypeDeclarations</key>
    <array>
        <dict>
            <key>UTTypeIdentifier</key><string>sk.ketchup.view-package</string>
            <key>UTTypeDescription</key><string>Ketchup Viewer Package</string>
            <key>UTTypeConformsTo</key><array><string>public.data</string><string>public.content</string></array>
            <key>UTTypeTagSpecification</key>
            <dict><key>public.filename-extension</key><array><string>ketchup-view</string></array></dict>
        </dict>
        <dict>
            <key>UTTypeIdentifier</key><string>sk.ketchup.view-comments</string>
            <key>UTTypeDescription</key><string>Ketchup Viewer Comments</string>
            <key>UTTypeConformsTo</key><array><string>public.data</string><string>public.content</string></array>
            <key>UTTypeTagSpecification</key>
            <dict><key>public.filename-extension</key><array><string>ketchup-comments</string></array></dict>
        </dict>
    </array>
</dict>
</plist>
PLIST
plutil -lint "$app/Info.plist" >/dev/null
codesign --force --sign - "$app"
echo "Built $app"

if [ -n "$device" ]; then
    # Booted without Simulator.app, so no window opens.
    xcrun simctl boot "$device" 2>/dev/null || true
    xcrun simctl bootstatus "$device" -b >/dev/null
    xcrun simctl install "$device" "$app"
    documents="$(xcrun simctl get_app_container "$device" "$identifier" data)/Documents"
    mkdir -p "$documents"
    cp viewer/samples/kitchen.ketchup-view "$documents/"
    xcrun simctl terminate "$device" "$identifier" 2>/dev/null || true
    xcrun simctl launch "$device" "$identifier"
    # The first frame shows "loading" until the package is read.
    for _ in $(seq 1 30); do
        grep -q "Opened\|failed" "$(dirname "$documents")/Library/Caches/viewer.log" 2>/dev/null && break
        sleep 1
    done
    xcrun simctl io "$device" screenshot "$output/simulator.png"
    echo "Screenshot $output/simulator.png"
fi
