#!/bin/sh
# Package the workspace binary without modifying a running app's executable.
set -eu
out=$1
app="$out/Forge3D.app"
tmp=$(mktemp -d "$out/.forge3d.XXXXXX")
trap 'rm -rf "$tmp"' EXIT

if [ "${2:-}" = "--archives" ]; then
    codesign --verify --strict "$app"
    version=$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")
    case $(lipo -archs "$app/Contents/MacOS/forge3d") in
        arm64) arch=aarch64 ;;
        x86_64) arch=x64 ;;
        *) arch=universal ;;
    esac
    stem="Forge3D_${version}_$arch"
    mkdir -p "$out/bundle/zip" "$out/bundle/dmg" "$tmp/volume"
    ditto -c -k --sequesterRsrc --keepParent "$app" "$tmp/$stem.zip"
    ditto "$app" "$tmp/volume/Forge3D.app"
    ln -s /Applications "$tmp/volume/Applications"
    hdiutil create -volname Forge3D -srcfolder "$tmp/volume" -fs HFS+ -format UDZO "$tmp/$stem.dmg"
    mv "$tmp/$stem.zip" "$out/bundle/zip/"
    mv "$tmp/$stem.dmg" "$out/bundle/dmg/"
    printf '%s\n' "$out/bundle/zip/$stem.zip" "$out/bundle/dmg/$stem.dmg"
    exit 0
fi

pkg=$("${CARGO:-cargo}" pkgid --locked -p forge3d)
version=${pkg##*@}
bundle="$tmp/Forge3D.app"
mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
install -m 755 "$out/forge3d" "$bundle/Contents/MacOS/forge3d"
cp crates/desktop/icons/icon.icns "$bundle/Contents/Resources/icon.icns"
cat > "$bundle/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>com.hirozy.forge3d</string>
  <key>CFBundleName</key><string>Forge3D</string>
  <key>CFBundleDisplayName</key><string>Forge3D</string>
  <key>CFBundleExecutable</key><string>forge3d</string>
  <key>CFBundleIconFile</key><string>icon.icns</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
codesign --force --sign "${APPLE_SIGNING_IDENTITY:--}" "$bundle"
codesign --verify --strict "$bundle"
if [ -e "$app" ]; then
    mv "$app" "$tmp/previous.app"
fi
if ! mv "$bundle" "$app"; then
    if [ -d "$tmp/previous.app" ]; then mv "$tmp/previous.app" "$app"; fi
    exit 1
fi
printf '%s\n' "$app"
