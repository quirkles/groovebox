#!/usr/bin/env bash
# Builds Groovebox.app for both Apple silicon and Intel Macs, and zips it into dist/.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
targets=(aarch64-apple-darwin x86_64-apple-darwin)
# The oldest macOS the app promises to run on (Big Sur). Apple silicon Macs all shipped with it.
export MACOSX_DEPLOYMENT_TARGET=11.0

for target in "${targets[@]}"; do
  rustup target add "$target"
  cargo build --release --locked --target "$target"
done

app=dist/Groovebox.app
rm -rf dist
mkdir -p "$app/Contents/MacOS"
# One executable holding both builds; macOS picks the right one.
lipo -create -output "$app/Contents/MacOS/groovebox" \
  "target/aarch64-apple-darwin/release/groovebox" "target/x86_64-apple-darwin/release/groovebox"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Groovebox</string>
  <key>CFBundleDisplayName</key><string>Groovebox</string>
  <key>CFBundleExecutable</key><string>groovebox</string>
  <key>CFBundleIdentifier</key><string>io.github.quirkles.groovebox</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${version}</string>
  <key>CFBundleVersion</key><string>${version}</string>
  <key>LSMinimumSystemVersion</key><string>${MACOSX_DEPLOYMENT_TARGET}</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.music</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

# Not signed with an Apple developer account, but an ad-hoc signature is what lets Apple silicon
# run it at all; without one, macOS calls a downloaded app "damaged" instead of offering Open Anyway.
codesign --force --sign - "$app"
codesign --verify --strict "$app"

ditto -c -k --keepParent "$app" "dist/Groovebox-${version}-macos.zip"
echo "dist/Groovebox-${version}-macos.zip"
