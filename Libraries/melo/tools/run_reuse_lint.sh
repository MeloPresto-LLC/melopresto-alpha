#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0

set -euo pipefail

PYTHON_BIN="${MELO_REUSE_PYTHON:-python3}"
SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
WORKSPACE_DIR="$(CDPATH= cd -- "${SCRIPT_DIR}/.." && pwd)"

if [ -n "${MELO_REUSE_VERSION:-}" ]; then
  REUSE_VERSION="${MELO_REUSE_VERSION}"
else
  PYTHON_MINOR="$("${PYTHON_BIN}" -c 'import sys; print(f"{sys.version_info.major}.{sys.version_info.minor}")')"
  case "${PYTHON_MINOR}" in
    3.10|3.11|3.12|3.13|3.14|3.15|3.16|3.17|3.18|3.19)
      REUSE_VERSION="6.2.0"
      ;;
    *)
      REUSE_VERSION="5.1.1"
      ;;
  esac
fi

if command -v reuse >/dev/null 2>&1 && [ "${MELO_REUSE_FORCE_BOOTSTRAP:-0}" != "1" ]; then
  REUSE_BIN="$(command -v reuse)"
else
  VENV_DIR="${MELO_REUSE_VENV:-${TMPDIR:-/tmp}/melo-reuse-${REUSE_VERSION}-venv}"
  PIP_CACHE_DIR="${MELO_REUSE_PIP_CACHE:-${TMPDIR:-/tmp}/melo-pip-cache}"
  export PIP_CACHE_DIR
  if [ ! -x "${VENV_DIR}/bin/reuse" ]; then
    "${PYTHON_BIN}" -m venv "${VENV_DIR}"
    "${VENV_DIR}/bin/python" -m pip install --upgrade "pip>=21.2" >/dev/null
    "${VENV_DIR}/bin/python" -m pip install "reuse==${REUSE_VERSION}" >/dev/null
  fi
  REUSE_BIN="${VENV_DIR}/bin/reuse"
fi

LINT_DIR="$(mktemp -d "${TMPDIR:-/tmp}/melo-reuse-lint.XXXXXX")"
cleanup() {
  rm -rf "${LINT_DIR}"
}
trap cleanup EXIT

rsync -a \
  --exclude '.DS_Store' \
  --exclude '._*' \
  --exclude 'target/' \
  "${WORKSPACE_DIR}/" \
  "${LINT_DIR}/"

cd "${LINT_DIR}"
"${REUSE_BIN}" lint "$@"
