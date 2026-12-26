#!/bin/sh
# Build a locally signed, independently identifiable bundle for the prototype.
set -eu
out=$1
bundle="$out/Forge3D GPUI.app"
mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
# Replace the executable without truncating a running build's mapped binary.
staged=$(mktemp "$bundle/Contents/MacOS/.forge3d.XXXXXX")
cp "$out/forge3d-gpui" "$staged"
chmod 755 "$staged"
mv "$staged" "$bundle/Contents/MacOS/forge3d-gpui"
cp crates/desktop/icons/icon.icns "$bundle/Contents/Resources/icon.icns"
cat > "$bundle/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>com.hirozy.forge3d.gpui</string>
  <key>CFBundleName</key><string>Forge3D GPUI</string>
  <key>CFBundleDisplayName</key><string>Forge3D GPUI</string>
  <key>CFBundleExecutable</key><string>forge3d-gpui</string>
  <key>CFBundleIconFile</key><string>icon.icns</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
codesign --force --sign - "$bundle"
codesign --verify --strict "$bundle"
