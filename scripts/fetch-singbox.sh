#!/usr/bin/env bash
# Downloads the pinned sing-box Linux amd64 binary into dist/bin for packaging
# and verifies its SHA-256 digest before extracting.
set -euo pipefail

VERSION="${1:-1.14.8}"
DEST="${2:-dist/bin}"
EXPECTED_SHA256="${3:-}"

if [[ -z "${EXPECTED_SHA256}" ]]; then
  case "${VERSION}" in
    1.14.8)
      EXPECTED_SHA256="6e8f1df4be5a483351e55a2e6ab24e21b7a2c804d2d787a7899c7a969ee9f9b7"
      ;;
    *)
      echo "No pinned SHA-256 for sing-box v${VERSION}. Pass expected SHA-256 as arg 3." >&2
      exit 1
      ;;
  esac
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "${TMP_DIR}"' EXIT

ARCHIVE="${TMP_DIR}/sing-box-${VERSION}-linux-amd64.tar.gz"
URL="https://github.com/SagerNet/sing-box/releases/download/v${VERSION}/sing-box-${VERSION}-linux-amd64.tar.gz"

echo "Fetching sing-box v${VERSION} from ${URL} ..."
curl -fLsS --retry 3 --retry-delay 2 -A "LoneShield-Build/1.0" -o "${ARCHIVE}" "${URL}"

ACTUAL_SHA256="$(sha256sum "${ARCHIVE}" | awk '{print tolower($1)}')"
EXPECTED_NORM="$(echo "${EXPECTED_SHA256}" | tr '[:upper:]' '[:lower:]')"
if [[ "${ACTUAL_SHA256}" != "${EXPECTED_NORM}" ]]; then
  echo "SHA-256 mismatch for sing-box v${VERSION}! Expected ${EXPECTED_NORM}, got ${ACTUAL_SHA256}" >&2
  exit 1
fi
echo "Verified SHA-256: ${ACTUAL_SHA256}"

mkdir -p "${TMP_DIR}/extract"
tar -xzf "${ARCHIVE}" -C "${TMP_DIR}/extract"

BIN_PATH="$(find "${TMP_DIR}/extract" -maxdepth 3 -type f -name 'sing-box' | head -n 1)"
if [[ -z "${BIN_PATH}" ]]; then
  echo "Unexpected sing-box archive layout (binary not found)." >&2
  exit 1
fi

rm -rf "${DEST}"
mkdir -p "${DEST}"
cp "${BIN_PATH}" "${DEST}/sing-box"
chmod 0755 "${DEST}/sing-box"

"${DEST}/sing-box" version
