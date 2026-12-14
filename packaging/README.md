# Packaging

One-click installers are built by CI (`.github/workflows/release.yml`) when a `v*` tag is pushed,
and attached to the GitHub Release.

## macOS

```bash
packaging/macos/build.sh            # reads version from Cargo.toml
```

Produces in `dist/`:

- `Agent-Quota-Display-<ver>-macOS.pkg` — double-click installer into `/Applications`.
- `Agent-Quota-Display-<ver>-macOS.zip` — the `.app` for drag-to-Applications.

The binary is **universal** (arm64 + x86_64) when `rustup` is available; otherwise host-arch only.
Signing is ad-hoc (`codesign --sign -`); for Gatekeeper-smooth distribution replace with a
Developer ID certificate and notarize.

## Windows

Built on a Windows runner (Inno Setup 6):

```powershell
cargo build --release
iscc packaging\windows\installer.iss
```

Produces `dist/Agent-Quota-Display-<ver>-Windows-Setup.exe` (optional run-at-login + desktop shortcut).

## Cutting a release

```bash
# bump the version in Cargo.toml and add the release to CHANGELOG.md / CHANGELOG.zh-CN.md first
git tag v<ver> && git push origin v<ver>
```

CI builds both platforms and publishes the Release with all three artifacts.
