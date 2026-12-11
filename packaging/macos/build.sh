#!/bin/bash
# 构建 macOS 一键安装产物：.app（拖拽用 zip）+ .pkg（双击安装到 /Applications）。
# 用法：packaging/macos/build.sh [版本号]   （默认读 Cargo.toml）
set -euo pipefail
cd "$(dirname "$0")/../.."

VERSION="${1:-}"
if [ -z "$VERSION" ]; then
	VERSION=$(awk -F'"' '/^version/ {print $2; exit}' Cargo.toml)
fi
NAME="Agent-Quota-Display"
DIST="dist"
APP="$DIST/$NAME.app"

echo "==> cargo build --release"
cargo build --release

echo "==> assemble $APP"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp packaging/macos/Info.plist "$APP/Contents/Info.plist"
cp target/release/agent-quota-display "$APP/Contents/MacOS/agent-quota-display"
# 替换 plist 里的版本占位为实际版本
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $VERSION" "$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion $VERSION" "$APP/Contents/Info.plist"

echo "==> codesign (ad-hoc)"
codesign --force --deep --sign - "$APP"

mkdir -p "$DIST"
echo "==> zip (drag-to-Applications)"
(cd "$DIST" && zip -qry "$NAME-$VERSION-macOS.zip" "$NAME.app")

echo "==> pkg (double-click installer)"
pkgbuild --root "$APP" \
	--install-location "/Applications/$NAME.app" \
	--identifier cn.walkcloud.agent-quota-display \
	--version "$VERSION" \
	"$DIST/$NAME-$VERSION-macOS.pkg"

echo "==> done:"
ls -la "$DIST" | grep -E "$VERSION"
