#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

ARCH="${1:-$(uname -m)}"
case "$ARCH" in
  x86_64|amd64)
    TAR_ARCH="x86_64"
    DEB_ARCH="amd64"
    RPM_ARCH="x86_64"
    TARGET_TRIPLE="x86_64-unknown-linux-gnu"
    ;;
  aarch64|arm64)
    TAR_ARCH="aarch64"
    DEB_ARCH="arm64"
    RPM_ARCH="aarch64"
    TARGET_TRIPLE="aarch64-unknown-linux-gnu"
    ;;
  *)
    echo "Unsupported Linux architecture: $ARCH" >&2
    exit 1
    ;;
esac

VERSION="${2:-}"
VERSION="${VERSION#v}"
if [[ ! "$VERSION" =~ ^[0-9] ]]; then
  VERSION="$(awk -F'"' '/^version = "/ { print $2; exit }' Cargo.toml)"
fi

BIN_PATH="${3:-}"
if [[ -z "$BIN_PATH" ]]; then
  if [[ -f "target/$TARGET_TRIPLE/release/aitoolplus" ]]; then
    BIN_PATH="target/$TARGET_TRIPLE/release/aitoolplus"
  else
    BIN_PATH="target/release/aitoolplus"
  fi
fi

if [[ ! -f "$BIN_PATH" ]]; then
  echo "Error: compiled binary not found at $BIN_PATH" >&2
  exit 1
fi

DIST_DIR="target/dist"
TAR_NAME="aitoolplus-linux-${TAR_ARCH}.tar.gz"
TAR_PATH="$DIST_DIR/$TAR_NAME"
DEB_NAME="aitoolplus-linux-${DEB_ARCH}.deb"
DEB_PATH="$DIST_DIR/$DEB_NAME"
RPM_NAME="aitoolplus-linux-${RPM_ARCH}.rpm"
RPM_PATH="$DIST_DIR/$RPM_NAME"

WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT

mkdir -p "$DIST_DIR"
rm -f "$TAR_PATH" "$TAR_PATH.sha256" "$DEB_PATH" "$DEB_PATH.sha256" "$RPM_PATH" "$RPM_PATH.sha256"
NSH_TAR_NAME="aitoolplus-linux-${TAR_ARCH}-nsh.tar.gz"
NSH_TAR_PATH="$DIST_DIR/$NSH_TAR_NAME"
rm -f "$NSH_TAR_PATH" "$NSH_TAR_PATH.sha256"

echo "Packaging Linux ($TAR_ARCH / $DEB_ARCH / $RPM_ARCH) v$VERSION from $BIN_PATH..."

# 1. Universal .tar.gz archive (binary at root for seamless in-app tar self-update)
TAR_STAGE="$WORK_DIR/tar"
mkdir -p "$TAR_STAGE"
cp "$BIN_PATH" "$TAR_STAGE/aitoolplus"
chmod 755 "$TAR_STAGE/aitoolplus"
cp tools/linux/aitoolplus.desktop "$TAR_STAGE/aitoolplus.desktop"
cp assets/aitoolplus_icon.png "$TAR_STAGE/aitoolplus.png"

cat > "$TAR_STAGE/install.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PREFIX="${HOME}/.local"
mkdir -p "$PREFIX/bin" "$PREFIX/share/applications" "$PREFIX/share/icons/hicolor/256x256/apps"
install -m 755 "$SCRIPT_DIR/aitoolplus" "$PREFIX/bin/aitoolplus"
install -m 644 "$SCRIPT_DIR/aitoolplus.png" "$PREFIX/share/icons/hicolor/256x256/apps/aitoolplus.png"
install -m 644 "$SCRIPT_DIR/aitoolplus.desktop" "$PREFIX/share/applications/aitoolplus.desktop"
update-desktop-database "$PREFIX/share/applications" >/dev/null 2>&1 || true
echo "Installed aitoolplus to $PREFIX/bin/aitoolplus"
EOF
chmod 755 "$TAR_STAGE/install.sh"

tar -czf "$TAR_PATH" -C "$TAR_STAGE" .
sha256sum "$TAR_PATH" | awk '{print tolower($1)}' > "$TAR_PATH.sha256"

# 1b. Single-directory archive for atomic nsh-updater in-app replacement
NSH_STAGE="$WORK_DIR/nsh/aitoolplus"
mkdir -p "$NSH_STAGE"
cp "$BIN_PATH" "$NSH_STAGE/aitoolplus"
chmod 755 "$NSH_STAGE/aitoolplus"
tar -czf "$NSH_TAR_PATH" -C "$WORK_DIR/nsh" aitoolplus
sha256sum "$NSH_TAR_PATH" | awk '{print tolower($1)}' > "$NSH_TAR_PATH.sha256"
echo "Packaged $NSH_TAR_PATH (sha256: $(cat "$NSH_TAR_PATH.sha256"))"

# 2. Debian/Ubuntu .deb package
DEB_STAGE="$WORK_DIR/deb"
mkdir -p \
  "$DEB_STAGE/DEBIAN" \
  "$DEB_STAGE/usr/bin" \
  "$DEB_STAGE/usr/share/applications" \
  "$DEB_STAGE/usr/share/icons/hicolor/256x256/apps"

install -m 755 "$BIN_PATH" "$DEB_STAGE/usr/bin/aitoolplus"
install -m 644 tools/linux/aitoolplus.desktop "$DEB_STAGE/usr/share/applications/aitoolplus.desktop"
install -m 644 assets/aitoolplus_icon.png "$DEB_STAGE/usr/share/icons/hicolor/256x256/apps/aitoolplus.png"

cat > "$DEB_STAGE/DEBIAN/control" <<EOF
Package: aitoolplus
Version: $VERSION
Section: utils
Priority: optional
Architecture: $DEB_ARCH
Maintainer: aitoolplus contributors <https://github.com/821869798/aitoolplus>
Depends: libgtk-4-1, libgraphene-1.0-0, libpango-1.0-0, libpangocairo-1.0-0, libcairo2, libfontconfig1, libzstd1, libssl3 | libssl3t64
Homepage: https://github.com/821869798/aitoolplus
Description: Native desktop AI coding assistant workbench
 Manage Claude Code, Codex, Gemini CLI, Pi, Grok, OpenCode, MCP servers,
 skills, sessions, and Antigravity multi-account quotas in a pure Rust app.
EOF

cat > "$DEB_STAGE/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q /usr/share/applications || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
fi
exit 0
EOF
chmod 755 "$DEB_STAGE/DEBIAN/postinst"

dpkg-deb --root-owner-group --build "$DEB_STAGE" "$DEB_PATH"
sha256sum "$DEB_PATH" | awk '{print tolower($1)}' > "$DEB_PATH.sha256"

echo "Packaged $TAR_PATH (sha256: $(cat "$TAR_PATH.sha256"))"
echo "Packaged $DEB_PATH (sha256: $(cat "$DEB_PATH.sha256"))"

# 3. Fedora/RHEL/openSUSE .rpm package
if command -v rpmbuild >/dev/null 2>&1; then
  RPM_VERSION="${VERSION%%-*}"
  RPM_TOP="$WORK_DIR/rpmbuild"
  mkdir -p "$RPM_TOP/BUILD" "$RPM_TOP/RPMS" "$RPM_TOP/SOURCES" "$RPM_TOP/SPECS" "$RPM_TOP/SRPMS"
  cp "$BIN_PATH" "$RPM_TOP/SOURCES/aitoolplus"
  cp tools/linux/aitoolplus.desktop "$RPM_TOP/SOURCES/aitoolplus.desktop"
  cp assets/aitoolplus_icon.png "$RPM_TOP/SOURCES/aitoolplus.png"

  cat > "$RPM_TOP/SPECS/aitoolplus.spec" <<EOF
%global _build_id_links none
%global debug_package %{nil}

Name:           aitoolplus
Version:        $RPM_VERSION
Release:        1%{?dist}
Summary:        Native desktop AI coding assistant workbench
License:        GPL-3.0-or-later
URL:            https://github.com/821869798/aitoolplus
AutoReqProv:    no

%description
Manage Claude Code, Codex, Gemini CLI, Pi, Grok, OpenCode, MCP servers,
skills, sessions, and Antigravity multi-account quotas in a pure Rust app.

%install
mkdir -p %{buildroot}/usr/bin
mkdir -p %{buildroot}/usr/share/applications
mkdir -p %{buildroot}/usr/share/icons/hicolor/256x256/apps
install -m 755 "$RPM_TOP/SOURCES/aitoolplus" %{buildroot}/usr/bin/aitoolplus
install -m 644 "$RPM_TOP/SOURCES/aitoolplus.desktop" %{buildroot}/usr/share/applications/aitoolplus.desktop
install -m 644 "$RPM_TOP/SOURCES/aitoolplus.png" %{buildroot}/usr/share/icons/hicolor/256x256/apps/aitoolplus.png

%post
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q /usr/share/applications || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
fi

%files
/usr/bin/aitoolplus
/usr/share/applications/aitoolplus.desktop
/usr/share/icons/hicolor/256x256/apps/aitoolplus.png
EOF

  rpmbuild --define "_topdir $RPM_TOP" --target "$RPM_ARCH" -bb "$RPM_TOP/SPECS/aitoolplus.spec"
  BUILT_RPM="$(find "$RPM_TOP/RPMS" -name '*.rpm' -type f | head -n 1)"
  if [[ -z "$BUILT_RPM" || ! -f "$BUILT_RPM" ]]; then
    echo "Error: expected .rpm output not produced by rpmbuild" >&2
    exit 1
  fi
  cp "$BUILT_RPM" "$RPM_PATH"
  sha256sum "$RPM_PATH" | awk '{print tolower($1)}' > "$RPM_PATH.sha256"
  echo "Packaged $RPM_PATH (sha256: $(cat "$RPM_PATH.sha256"))"
elif [[ "${CI:-}" == "true" ]]; then
  echo "Error: rpmbuild not found in CI environment" >&2
  exit 1
else
  echo "Warning: rpmbuild not found; skipping .rpm package." >&2
fi
