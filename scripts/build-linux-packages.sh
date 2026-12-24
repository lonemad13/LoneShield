#!/usr/bin/env bash
# Packages LoneShield for Linux x86_64 into:
#   1. LoneShield_<VERSION>_amd64.deb      (Debian/Ubuntu package with setcap CAP_NET_ADMIN in postinst)
#   2. LoneShield_<VERSION>_x86_64.AppImage (Universal portable AppImage)
#   3. LoneShield_<VERSION>_linux-x86_64.tar.gz (Portable tarball + install.sh for Arch/Fedora/other distros)
# Plus .sha256 checksum files for every package.
set -euo pipefail

VERSION="${1:-}"
if [[ -z "${VERSION}" ]]; then
  VERSION="$(sed -n 's/^version[[:space:]]*=[[:space:]]*"\([^"]*\)"/\1/p' Cargo.toml | head -n 1)"
fi
if [[ -z "${VERSION}" ]]; then
  echo "Could not determine version from Cargo.toml" >&2
  exit 1
fi

BINARY="${2:-target/release/loneshield}"
SINGBOX="${3:-dist/bin/sing-box}"
OUT_DIR="${4:-dist}"

if [[ ! -f "${BINARY}" ]]; then
  echo "Release binary not found: ${BINARY}" >&2
  exit 1
fi
if [[ ! -f "${SINGBOX}" ]]; then
  echo "sing-box binary not found: ${SINGBOX}" >&2
  exit 1
fi

mkdir -p "${OUT_DIR}"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "${WORK_DIR}"' EXIT

DEB_VERSION="${VERSION//-/\~}"
DESKTOP_ENTRY="[Desktop Entry]
Type=Application
Name=LoneShield
GenericName=Smart Proxy Manager
Comment=Fast native smart proxy manager powered by sing-box
Exec=/usr/bin/loneshield
Icon=loneshield
Terminal=false
Categories=Network;Utility;
Keywords=vpn;proxy;sing-box;vless;clash;iran;
StartupWMClass=loneshield
"

# ─── 1. Debian / Ubuntu Package (.deb) ───
echo "Building LoneShield_${VERSION}_amd64.deb ..."
DEB_ROOT="${WORK_DIR}/deb"
mkdir -p \
  "${DEB_ROOT}/DEBIAN" \
  "${DEB_ROOT}/usr/bin" \
  "${DEB_ROOT}/usr/lib/loneshield/bin" \
  "${DEB_ROOT}/usr/share/applications" \
  "${DEB_ROOT}/usr/share/icons/hicolor/256x256/apps" \
  "${DEB_ROOT}/usr/share/doc/loneshield"

install -m 0755 "${BINARY}" "${DEB_ROOT}/usr/bin/loneshield"
install -m 0755 "${SINGBOX}" "${DEB_ROOT}/usr/lib/loneshield/bin/sing-box"
install -m 0644 assets/window.png "${DEB_ROOT}/usr/share/icons/hicolor/256x256/apps/loneshield.png"
install -m 0644 LICENSE "${DEB_ROOT}/usr/share/doc/loneshield/LICENSE"
install -m 0644 THIRD_PARTY_LICENSES.md "${DEB_ROOT}/usr/share/doc/loneshield/THIRD_PARTY_LICENSES.md"
printf '%s' "${DESKTOP_ENTRY}" > "${DEB_ROOT}/usr/share/applications/loneshield.desktop"
chmod 0644 "${DEB_ROOT}/usr/share/applications/loneshield.desktop"

INSTALLED_KB="$(du -sk "${DEB_ROOT}/usr" | awk '{print $1}')"

cat > "${DEB_ROOT}/DEBIAN/control" <<EOF
Package: loneshield
Version: ${DEB_VERSION}
Section: net
Priority: optional
Architecture: amd64
Installed-Size: ${INSTALLED_KB}
Maintainer: Emad Hosseini <lonemad13@users.noreply.github.com>
Homepage: https://github.com/lonemad13/LoneShield
Depends: libc6, libgcc-s1, libfontconfig1, libx11-6, libxkbcommon0, libxkbcommon-x11-0
Recommends: nftables, libcap2-bin, policykit-1 | pkexec, libwayland-client0
Description: Fast native smart proxy manager powered by sing-box
 LoneShield is a lightweight native desktop proxy client written in Rust
 with automatic Smart Iran routing, VPN TUN, Gaming, and Local Proxy modes,
 nftables Kill Switch, LAN sharing, and bilingual English/Persian (RTL) UI.
EOF

cat > "${DEB_ROOT}/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if command -v setcap >/dev/null 2>&1; then
  setcap cap_net_admin,cap_net_raw,cap_net_bind_service=+ep /usr/lib/loneshield/bin/sing-box || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database /usr/share/applications >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor >/dev/null 2>&1 || true
fi
exit 0
EOF
chmod 0755 "${DEB_ROOT}/DEBIAN/postinst"

cat > "${DEB_ROOT}/DEBIAN/prerm" <<'EOF'
#!/bin/sh
set -e
if [ -x /usr/bin/loneshield ]; then
  /usr/bin/loneshield --cleanup-network >/dev/null 2>&1 || true
fi
exit 0
EOF
chmod 0755 "${DEB_ROOT}/DEBIAN/prerm"

DEB_FILE="LoneShield_${VERSION}_amd64.deb"
dpkg-deb --build --root-owner-group "${DEB_ROOT}" "${OUT_DIR}/${DEB_FILE}"

# ─── 2. Universal Portable AppImage (.AppImage) ───
echo "Building LoneShield_${VERSION}_x86_64.AppImage ..."
APPDIR="${WORK_DIR}/LoneShield.AppDir"
mkdir -p \
  "${APPDIR}/usr/bin/bin" \
  "${APPDIR}/usr/share/applications" \
  "${APPDIR}/usr/share/icons/hicolor/256x256/apps" \
  "${APPDIR}/usr/share/doc/loneshield"

install -m 0755 "${BINARY}" "${APPDIR}/usr/bin/loneshield"
install -m 0755 "${SINGBOX}" "${APPDIR}/usr/bin/bin/sing-box"
install -m 0644 assets/window.png "${APPDIR}/loneshield.png"
install -m 0644 assets/window.png "${APPDIR}/.DirIcon"
install -m 0644 assets/window.png "${APPDIR}/usr/share/icons/hicolor/256x256/apps/loneshield.png"
install -m 0644 LICENSE "${APPDIR}/usr/share/doc/loneshield/LICENSE"
install -m 0644 THIRD_PARTY_LICENSES.md "${APPDIR}/usr/share/doc/loneshield/THIRD_PARTY_LICENSES.md"

cat > "${APPDIR}/loneshield.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=LoneShield
GenericName=Smart Proxy Manager
Comment=Fast native smart proxy manager powered by sing-box
Exec=loneshield
Icon=loneshield
Terminal=false
Categories=Network;Utility;
StartupWMClass=loneshield
EOF
cp "${APPDIR}/loneshield.desktop" "${APPDIR}/usr/share/applications/loneshield.desktop"

cat > "${APPDIR}/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/loneshield" "$@"
EOF
chmod 0755 "${APPDIR}/AppRun"

APPIMAGETOOL="${WORK_DIR}/appimagetool-x86_64.AppImage"
curl -fLsS --retry 3 --retry-delay 2 \
  -o "${APPIMAGETOOL}" \
  "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"
chmod +x "${APPIMAGETOOL}"

APPIMAGE_FILE="LoneShield_${VERSION}_x86_64.AppImage"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "${APPIMAGETOOL}" --no-appstream "${APPDIR}" "${OUT_DIR}/${APPIMAGE_FILE}"
chmod 0755 "${OUT_DIR}/${APPIMAGE_FILE}"

# ─── 3. Portable Tarball (.tar.gz) with install.sh for Arch/Fedora/openSUSE ───
echo "Building LoneShield_${VERSION}_linux-x86_64.tar.gz ..."
TAR_STAGE="${WORK_DIR}/LoneShield-${VERSION}-linux-x86_64"
mkdir -p "${TAR_STAGE}/bin"

install -m 0755 "${BINARY}" "${TAR_STAGE}/loneshield"
install -m 0755 "${SINGBOX}" "${TAR_STAGE}/bin/sing-box"
install -m 0644 assets/window.png "${TAR_STAGE}/loneshield.png"
install -m 0644 LICENSE "${TAR_STAGE}/LICENSE"
install -m 0644 THIRD_PARTY_LICENSES.md "${TAR_STAGE}/THIRD_PARTY_LICENSES.md"

cat > "${TAR_STAGE}/install.sh" <<'EOF'
#!/usr/bin/env bash
# Installs LoneShield system-wide and grants CAP_NET_ADMIN to sing-box so TUN mode works without root GUI.
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

if [[ "${EUID}" -ne 0 ]]; then
  exec sudo "$0" "$@"
fi

install -Dm0755 "${SCRIPT_DIR}/loneshield" /usr/local/bin/loneshield
install -Dm0755 "${SCRIPT_DIR}/bin/sing-box" /usr/lib/loneshield/bin/sing-box
install -Dm0644 "${SCRIPT_DIR}/loneshield.png" /usr/share/icons/hicolor/256x256/apps/loneshield.png
install -Dm0644 "${SCRIPT_DIR}/LICENSE" /usr/share/doc/loneshield/LICENSE
install -Dm0644 "${SCRIPT_DIR}/THIRD_PARTY_LICENSES.md" /usr/share/doc/loneshield/THIRD_PARTY_LICENSES.md

cat > /usr/share/applications/loneshield.desktop <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=LoneShield
GenericName=Smart Proxy Manager
Comment=Fast native smart proxy manager powered by sing-box
Exec=/usr/local/bin/loneshield
Icon=loneshield
Terminal=false
Categories=Network;Utility;
Keywords=vpn;proxy;sing-box;vless;clash;iran;
StartupWMClass=loneshield
DESKTOP
chmod 0644 /usr/share/applications/loneshield.desktop

if command -v setcap >/dev/null 2>&1; then
  setcap cap_net_admin,cap_net_raw,cap_net_bind_service=+ep /usr/lib/loneshield/bin/sing-box || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database /usr/share/applications >/dev/null 2>&1 || true
fi

echo "LoneShield installed! Launch from your app menu or run: loneshield"
EOF
chmod 0755 "${TAR_STAGE}/install.sh"

TAR_FILE="LoneShield_${VERSION}_linux-x86_64.tar.gz"
tar -C "${WORK_DIR}" -czf "${OUT_DIR}/${TAR_FILE}" "LoneShield-${VERSION}-linux-x86_64"

# ─── 4. Generate SHA-256 Checksums ───
(
  cd "${OUT_DIR}"
  for f in "${DEB_FILE}" "${APPIMAGE_FILE}" "${TAR_FILE}"; do
    sha256sum "${f}" > "${f}.sha256"
    cat "${f}.sha256"
  done
)

echo "Linux packages built successfully in ${OUT_DIR}/"
