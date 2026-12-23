#!/bin/sh
# Builds Geoshift.app for Intel and Apple silicon. / Собирает Geoshift.app для Intel и Apple silicon.
set -eu
version=$1
app=dist/Geoshift.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" dist/icon.iconset
lipo -create -output "$app/Contents/MacOS/geoshift" \
  target/x86_64-apple-darwin/release/geoshift target/aarch64-apple-darwin/release/geoshift
for size in 16 32 128 256 512; do
  sips -z $size $size packaging/macos/icon.png --out "dist/icon.iconset/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  sips -z $double $double packaging/macos/icon.png --out "dist/icon.iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns dist/icon.iconset -o "$app/Contents/Resources/icon.icns"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Geoshift</string>
<key>CFBundleIdentifier</key><string>app.geoshift.mac</string>
<key>CFBundleExecutable</key><string>geoshift</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>11.0</string>
<key>LSUIElement</key><true/>
</dict></plist>
PLIST
codesign --force --sign - "$app"
ditto -c -k --keepParent "$app" "dist/Geoshift-$version-macos.zip"
