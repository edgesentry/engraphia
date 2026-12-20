#!/bin/sh
# Install engraphia from GitHub Releases.
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/edgesentry/engraphia/main/install.sh | sh
#
# Environment overrides:
#   ENGRAPHIA_VERSION      Release tag (for example v0.1.0 or 0.1.0);
#                          defaults to the latest GitHub release.
#   ENGRAPHIA_INSTALL_DIR  Destination directory; defaults to ${HOME}/.local/bin.

set -eu

REPO="edgesentry/engraphia"
LATEST_RELEASE_URL="https://api.github.com/repos/${REPO}/releases/latest"
INSTALL_DIR="${ENGRAPHIA_INSTALL_DIR:-${HOME}/.local/bin}"
INSTALL_DIR="${INSTALL_DIR%/}"

err() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

detect_platform() {
  os="$(uname -s)"
  arch="$(uname -m)"
  case "${os}/${arch}" in
    Darwin/arm64)
      PLATFORM="macos-arm64"
      ;;
    Linux/x86_64)
      PLATFORM="linux-x86_64"
      ;;
    Linux/aarch64|Linux/arm64)
      PLATFORM="linux-arm64"
      ;;
    *)
      err "unsupported platform ${os}/${arch}; supported platforms are Darwin/arm64, Linux/x86_64, Linux/aarch64, and Linux/arm64"
      ;;
  esac
}

resolve_version() {
  if [ -n "${ENGRAPHIA_VERSION:-}" ]; then
    version="${ENGRAPHIA_VERSION#v}"
  else
    latest_json="$(curl -fsSL "${LATEST_RELEASE_URL}")" \
      || err "failed to resolve the latest release from ${LATEST_RELEASE_URL}"
    tag="$(printf '%s\n' "${latest_json}" \
      | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' \
      | head -n 1)"
    [ -n "${tag}" ] || err "could not find tag_name in the response from ${LATEST_RELEASE_URL}"
    version="${tag#v}"
  fi
  if ! printf '%s' "${version}" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+([.-][0-9A-Za-z.-]+)?$'; then
    err "invalid ENGRAPHIA_VERSION '${version}'; expected a release tag such as v0.1.0 or 0.1.0"
  fi
  TAG="v${version}"
}

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    err "sha256sum or shasum is required to verify the download"
  fi
}

download() {
  url="$1"
  dest="$2"
  curl -fsSL --retry 3 -o "${dest}" "${url}" || err "failed to download ${url}"
}

detect_platform
resolve_version

STAGE_DIR="$(mktemp -d)"
cleanup() {
  rm -rf "${STAGE_DIR}"
}
trap cleanup 0
trap 'exit 1' HUP INT TERM

ARCHIVE_NAME="engraphia-${version}-${PLATFORM}.tar.gz"
RELEASE_BASE_URL="https://github.com/${REPO}/releases/download/${TAG}"
ARCHIVE_PATH="${STAGE_DIR}/${ARCHIVE_NAME}"
SHA_PATH="${ARCHIVE_PATH}.sha256"

download "${RELEASE_BASE_URL}/${ARCHIVE_NAME}" "${ARCHIVE_PATH}"
download "${RELEASE_BASE_URL}/${ARCHIVE_NAME}.sha256" "${SHA_PATH}"

expected_sha="$(awk '{print $1}' "${SHA_PATH}")"
case "${expected_sha}" in
  ''|*[!0-9a-fA-F]*)
    err "invalid sha256 sidecar: ${SHA_PATH}"
    ;;
esac
if [ "${#expected_sha}" -ne 64 ]; then
  err "invalid sha256 sidecar: ${SHA_PATH}"
fi

actual_sha="$(sha256_of "${ARCHIVE_PATH}")"
expected_sha="$(printf '%s' "${expected_sha}" | tr 'A-F' 'a-f')"
actual_sha="$(printf '%s' "${actual_sha}" | tr 'A-F' 'a-f')"
if [ "${actual_sha}" != "${expected_sha}" ]; then
  err "sha256 mismatch for ${ARCHIVE_NAME}: expected ${expected_sha}, got ${actual_sha}"
fi

tar -xzf "${ARCHIVE_PATH}" -C "${STAGE_DIR}" || err "failed to extract ${ARCHIVE_NAME}"
[ -f "${STAGE_DIR}/engraphia" ] || err "archive ${ARCHIVE_NAME} did not contain the engraphia binary"

mkdir -p "${INSTALL_DIR}" || err "failed to create install directory ${INSTALL_DIR}"
cp "${STAGE_DIR}/engraphia" "${INSTALL_DIR}/engraphia" \
  || err "failed to install engraphia into ${INSTALL_DIR}"
chmod 755 "${INSTALL_DIR}/engraphia"

printf 'installed engraphia %s to %s/engraphia\n' "${version}" "${INSTALL_DIR}"

case ":${PATH:-}:" in
  *":${INSTALL_DIR}:"*)
    ;;
  *)
    printf "note: %s is not in your PATH; add it with:\n  export PATH=\"%s:\$PATH\"\n" \
      "${INSTALL_DIR}" "${INSTALL_DIR}"
    ;;
esac
