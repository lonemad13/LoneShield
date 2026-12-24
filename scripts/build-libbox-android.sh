#!/usr/bin/env bash
# Compiles official sing-box libbox.aar for Android (arm64-v8a + armeabi-v7a) with `with_low_memory`
# enabled and unused desktop/enterprise modules (clash_api, tailscale, openvpn, usbip) omitted for
# minimal APK size and lowest mobile RAM footprint.
set -euo pipefail

VERSION="${1:-1.14.8}"
OUT_AAR="${2:-android/app/libs/libbox.aar}"

export ANDROID_HOME="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-/usr/local/lib/android/sdk}}"
if [[ -z "${ANDROID_NDK_HOME:-}" ]]; then
  if [[ -n "${ANDROID_NDK_LATEST_HOME:-}" && -d "${ANDROID_NDK_LATEST_HOME}" ]]; then
    export ANDROID_NDK_HOME="${ANDROID_NDK_LATEST_HOME}"
  else
    export ANDROID_NDK_HOME="$(ls -d "${ANDROID_HOME}/ndk/"* 2>/dev/null | sort -V | tail -n 1 || true)"
  fi
fi

if [[ -z "${ANDROID_NDK_HOME}" || ! -d "${ANDROID_NDK_HOME}" ]]; then
  echo "Android NDK not found under ${ANDROID_HOME}/ndk" >&2
  exit 1
fi
echo "Using ANDROID_HOME=${ANDROID_HOME}"
echo "Using ANDROID_NDK_HOME=${ANDROID_NDK_HOME}"

GOPATH_BIN="$(go env GOPATH)/bin"
export PATH="${GOPATH_BIN}:${PATH}"

if ! command -v gomobile >/dev/null 2>&1 || ! command -v gobind >/dev/null 2>&1; then
  echo "Installing SagerNet gomobile/gobind v0.1.13 ..."
  go install -v github.com/sagernet/gomobile/cmd/gomobile@v0.1.13
  go install -v github.com/sagernet/gomobile/cmd/gobind@v0.1.13
fi

OUT_ABS="$(mkdir -p "$(dirname "${OUT_AAR}")" && cd "$(dirname "${OUT_AAR}")" && pwd)/$(basename "${OUT_AAR}")"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "${WORK_DIR}"' EXIT

echo "Cloning SagerNet/sing-box v${VERSION} ..."
git clone --depth 1 --branch "v${VERSION}" https://github.com/SagerNet/sing-box.git "${WORK_DIR}/sing-box"

cd "${WORK_DIR}/sing-box"
go mod download

# Omit with_clash_api, with_tailscale, with_openvpn, with_openconnect, with_usbip, with_naive_outbound
# Include grpcnotrace to strip heavy gRPC tracing tables (smaller binary & lower RAM)
TAGS="with_gvisor,with_quic,with_wireguard,with_utls,with_low_memory,grpcnotrace,badlinkname,tfogo_checklinkname0"
LDFLAGS="-s -w -buildid= -X 'github.com/sagernet/sing-box/constant.Version=${VERSION}' -X 'runtime.godebugDefault=multipathtcp=0,tlssha1=1' -checklinkname=0"

echo "Binding ultra-lean libbox.aar (arm64 + arm, with_low_memory, grpcnotrace, no clash_api) ..."
gomobile bind -v \
  -o "${OUT_ABS}" \
  -target "android/arm64,android/arm" \
  -androidapi 24 \
  -javapkg=io.nekohasekai \
  -libname=box \
  -trimpath \
  -buildvcs=false \
  -ldflags "${LDFLAGS}" \
  -tags "${TAGS}" \
  ./experimental/libbox

# Strip any leftover C/NDK .debug_* sections inside JNI shared libraries without touching dynamic symbols
LLVM_STRIP="$(find "${ANDROID_NDK_HOME}/toolchains/llvm/prebuilt" -name llvm-strip 2>/dev/null | head -n 1 || true)"
if [[ -n "${LLVM_STRIP}" && -x "${LLVM_STRIP}" ]]; then
  echo "Stripping leftover C debug sections with ${LLVM_STRIP} ..."
  AAR_UNPACK="${WORK_DIR}/aar-unpack"
  mkdir -p "${AAR_UNPACK}"
  unzip -q "${OUT_ABS}" -d "${AAR_UNPACK}"
  find "${AAR_UNPACK}/jni" -name "*.so" -exec "${LLVM_STRIP}" --strip-debug {} +
  rm -f "${OUT_ABS}"
  (cd "${AAR_UNPACK}" && zip -qr -9 "${OUT_ABS}" .)
fi

ls -lh "${OUT_ABS}"
