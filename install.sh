#!/usr/bin/env sh
# clew V8-05 pure native POSIX slot installer.
# Verifies release/local bundle SHA-256, installs slot via bundled clew binary, then runs clew init.
set -eu

if [ -z "${HOME:-}" ]; then
  echo "[clew] ERROR: HOME is not set." >&2
  exit 1
fi

CLEW_BIN="$HOME/.clew/bin"

# Recover mid-Step-4 interrupted binary swaps (.new left without target binary).
if [ -d "$CLEW_BIN" ]; then
  for b in clew-hook clew-sh clew clew-ui; do
    if [ ! -e "$CLEW_BIN/$b" ] && [ -f "$CLEW_BIN/$b.new" ] && [ ! -L "$CLEW_BIN/$b.new" ]; then
      chmod 755 "$CLEW_BIN/$b.new" 2>/dev/null || true
      mv -f "$CLEW_BIN/$b.new" "$CLEW_BIN/$b"
      echo "[clew] Recovered interrupted binary swap: $b"
    fi
  done
fi

# Warn about shadowing legacy GUI file or pipx/uv installations (never auto-delete, C3 M-01/02).
for legacy_gui in "$HOME/Desktop/clew" "$HOME/Desktop/clew.exe"; do
  if [ -e "$legacy_gui" ]; then
    echo "[clew] WARNING: Legacy GUI file found at \"$legacy_gui\". Please delete or rename it manually (auto-delete disabled)."
  fi
done
PIPX_VENV="${PIPX_HOME:-$HOME/.local/pipx}/venvs/clew"
if [ -d "$PIPX_VENV" ] || [ -d "$HOME/.local/share/pipx/venvs/clew" ]; then
  echo "[clew] WARNING: Legacy pipx installation of clew detected. Run \"pipx uninstall clew\" manually (auto-delete disabled)."
fi
UV_TOOL_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/uv/tools/clew"
if [ -d "$UV_TOOL_DIR" ]; then
  echo "[clew] WARNING: Legacy uv installation of clew detected. Run \"uv tool uninstall clew\" manually (auto-delete disabled)."
fi

compute_sha256() {
  target="$1"
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$target" | awk '{print tolower($1)}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$target" | awk '{print tolower($1)}'
  elif command -v openssl >/dev/null 2>&1; then
    openssl dgst -sha256 "$target" | awk '{print tolower($NF)}'
  else
    echo "[clew] ERROR: No SHA-256 tool found (sha256sum, shasum, or openssl)." >&2
    return 1
  fi
}

verify_sha256() {
  target_file="$1"
  expected_raw=$(printf '%s' "${2:-}" | tr '[:upper:]' '[:lower:]')
  if [ "${#expected_raw}" -ne 64 ]; then
    return 1
  fi
  case "$expected_raw" in
    *[!0-9a-f]*) return 1 ;;
  esac
  actual_sha=$(compute_sha256 "$target_file") || return 1
  [ "$actual_sha" = "$expected_raw" ]
}

download_file() {
  url="$1"
  dest="$2"
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL -o "$dest" "$url"
  elif command -v wget >/dev/null 2>&1; then
    wget -qO "$dest" "$url"
  else
    echo "[clew] ERROR: Neither curl nor wget is available to download $url." >&2
    return 1
  fi
}

BUNDLE_PATH=""
EXPECTED_SHA=""
RELEASE_BASE_URL="https://github.com/DotoriLab/clew/releases"
RELEASE_TAG=""
RECOVER_ONLY=0
ASSUME_YES=0
EXTRA_INIT_NL=""

while [ "$#" -gt 0 ]; do
  case "$1" in
    -h|--help)
      echo "Usage: install.sh [--bundle PATH] [--sha256 HEX] [--url URL] [--version TAG] [--recover-only] [--yes] [init-options...]"
      exit 0
      ;;
    --recover-only)
      RECOVER_ONLY=1
      shift
      ;;
    --yes)
      ASSUME_YES=1
      EXTRA_INIT_NL="${EXTRA_INIT_NL:+$EXTRA_INIT_NL
}--yes"
      shift
      ;;
    --bundle)
      if [ "$#" -lt 2 ] || [ -z "$2" ]; then
        echo "[clew] ERROR: --bundle requires a path argument." >&2
        exit 2
      fi
      BUNDLE_PATH="$2"
      shift 2
      ;;
    --bundle=*)
      BUNDLE_PATH="${1#--bundle=}"
      shift
      ;;
    --sha256)
      if [ "$#" -lt 2 ] || [ -z "$2" ]; then
        echo "[clew] ERROR: --sha256 requires a 64-hex digest argument." >&2
        exit 2
      fi
      EXPECTED_SHA="$2"
      shift 2
      ;;
    --sha256=*)
      EXPECTED_SHA="${1#--sha256=}"
      shift
      ;;
    --url)
      if [ "$#" -lt 2 ] || [ -z "$2" ]; then
        echo "[clew] ERROR: --url requires a base URL argument." >&2
        exit 2
      fi
      RELEASE_BASE_URL="$2"
      shift 2
      ;;
    --url=*)
      RELEASE_BASE_URL="${1#--url=}"
      shift
      ;;
    --version)
      if [ "$#" -lt 2 ] || [ -z "$2" ]; then
        echo "[clew] ERROR: --version requires a release tag argument." >&2
        exit 2
      fi
      RELEASE_TAG="$2"
      shift 2
      ;;
    --version=*)
      RELEASE_TAG="${1#--version=}"
      shift
      ;;
    *)
      EXTRA_INIT_NL="${EXTRA_INIT_NL:+$EXTRA_INIT_NL
}$1"
      shift
      ;;
  esac
done

if [ "$RECOVER_ONLY" -eq 1 ]; then
  exit 0
fi

STAGE_DIR=$(mktemp -d "${TMPDIR:-/tmp}/clew-install.XXXXXX")
cleanup() {
  if [ -n "${STAGE_DIR:-}" ] && [ -d "$STAGE_DIR" ]; then
    rm -rf "$STAGE_DIR"
  fi
}
trap cleanup EXIT INT TERM

if [ -z "$BUNDLE_PATH" ]; then
  UNAME_S=$(uname -s)
  UNAME_M=$(uname -m)
  case "$UNAME_S" in
    Darwin) OS_NAME="macos" ;;
    Linux) OS_NAME="linux" ;;
    *)
      echo "[clew] ERROR: Unsupported OS: $UNAME_S" >&2
      exit 1
      ;;
  esac
  case "$UNAME_M" in
    x86_64|amd64) ARCH_NAME="x86_64" ;;
    arm64|aarch64) ARCH_NAME="aarch64" ;;
    *)
      echo "[clew] ERROR: Unsupported architecture: $UNAME_M" >&2
      exit 1
      ;;
  esac
  ASSET_NAME="clew-${OS_NAME}-${ARCH_NAME}.tar.gz"
  if [ -n "$RELEASE_TAG" ]; then
    DOWNLOAD_PREFIX="$RELEASE_BASE_URL/download/$RELEASE_TAG"
  else
    DOWNLOAD_PREFIX="$RELEASE_BASE_URL/latest/download"
  fi
  BUNDLE_PATH="$STAGE_DIR/$ASSET_NAME"
  echo "[clew] Downloading $DOWNLOAD_PREFIX/$ASSET_NAME ..."
  download_file "$DOWNLOAD_PREFIX/$ASSET_NAME" "$BUNDLE_PATH"
  if [ -z "$EXPECTED_SHA" ]; then
    download_file "$DOWNLOAD_PREFIX/$ASSET_NAME.sha256" "$BUNDLE_PATH.sha256"
  fi
fi

if [ ! -e "$BUNDLE_PATH" ]; then
  echo "[clew] ERROR: Bundle path does not exist: $BUNDLE_PATH" >&2
  exit 1
fi

if [ -d "$BUNDLE_PATH" ]; then
  if [ ! -f "$BUNDLE_PATH/manifest.json" ] || [ ! -f "$BUNDLE_PATH/bin/clew" ]; then
    echo "[clew] ERROR: Directory bundle is missing manifest.json or bin/clew: $BUNDLE_PATH" >&2
    exit 1
  fi
  if [ -n "$EXPECTED_SHA" ]; then
    EXP_MAN_SHA="$EXPECTED_SHA"
  else
    if [ ! -f "$BUNDLE_PATH/SHA256SUMS" ]; then
      echo "[clew] ERROR: Directory bundle is missing SHA256SUMS: $BUNDLE_PATH" >&2
      exit 1
    fi
    EXP_MAN_SHA=$(awk '$2 == "manifest.json" { print $1; exit }' "$BUNDLE_PATH/SHA256SUMS")
  fi
  if ! verify_sha256 "$BUNDLE_PATH/manifest.json" "$EXP_MAN_SHA"; then
    echo "[clew] ERROR: SHA-256 verification failed for $BUNDLE_PATH/manifest.json. Aborting." >&2
    exit 1
  fi
  EXP_CLEW_SHA=$(tr '{},' '\n\n\n' < "$BUNDLE_PATH/manifest.json" | awk -F'"' '$2 == "bin/clew" { print $4; exit }')
  if ! verify_sha256 "$BUNDLE_PATH/bin/clew" "$EXP_CLEW_SHA"; then
    echo "[clew] ERROR: SHA-256 verification failed for $BUNDLE_PATH/bin/clew. Aborting." >&2
    exit 1
  fi
  chmod 755 "$BUNDLE_PATH/bin/clew" 2>/dev/null || true
  if [ -n "$EXPECTED_SHA" ]; then
    if [ "$ASSUME_YES" -eq 1 ]; then
      "$BUNDLE_PATH/bin/clew" update --bundle "$BUNDLE_PATH" --sha256 "$EXPECTED_SHA" --yes
    else
      "$BUNDLE_PATH/bin/clew" update --bundle "$BUNDLE_PATH" --sha256 "$EXPECTED_SHA"
    fi
  else
    if [ "$ASSUME_YES" -eq 1 ]; then
      "$BUNDLE_PATH/bin/clew" update --bundle "$BUNDLE_PATH" --yes
    else
      "$BUNDLE_PATH/bin/clew" update --bundle "$BUNDLE_PATH"
    fi
  fi
else
  if [ -z "$EXPECTED_SHA" ]; then
    if [ ! -f "$BUNDLE_PATH.sha256" ]; then
      echo "[clew] ERROR: Missing SHA-256 checksum file $BUNDLE_PATH.sha256 (or pass --sha256)." >&2
      exit 1
    fi
    EXPECTED_SHA=$(awk 'NF > 0 { print $1; exit }' "$BUNDLE_PATH.sha256")
  fi
  if ! verify_sha256 "$BUNDLE_PATH" "$EXPECTED_SHA"; then
    echo "[clew] ERROR: SHA-256 verification failed for bundle $BUNDLE_PATH. Aborting." >&2
    exit 1
  fi
  mkdir -p "$STAGE_DIR/extracted"
  tar -xf "$BUNDLE_PATH" -C "$STAGE_DIR/extracted"
  STAGE_CLEW="$STAGE_DIR/extracted/bin/clew"
  if [ ! -f "$STAGE_CLEW" ]; then
    echo "[clew] ERROR: Bundled clew binary not found at $STAGE_CLEW." >&2
    exit 1
  fi
  chmod 755 "$STAGE_CLEW" 2>/dev/null || true
  set --
  if [ -n "$EXTRA_INIT_NL" ]; then
    OLD_IFS="$IFS"
    IFS='
'
    set -f
    # shellcheck disable=SC2086
    set -- $EXTRA_INIT_NL
    set +f
    IFS="$OLD_IFS"
  fi
  if [ "$ASSUME_YES" -eq 1 ]; then
    "$STAGE_CLEW" update --bundle "$STAGE_DIR/extracted" --with-init --yes -- "$@"
  else
    "$STAGE_CLEW" update --bundle "$STAGE_DIR/extracted" --with-init -- "$@"
  fi
  exit $?
fi

set --
if [ -n "$EXTRA_INIT_NL" ]; then
  OLD_IFS="$IFS"
  IFS='
'
  set -f
  # shellcheck disable=SC2086
  set -- $EXTRA_INIT_NL
  set +f
  IFS="$OLD_IFS"
fi

"$CLEW_BIN/clew" init "$@"
