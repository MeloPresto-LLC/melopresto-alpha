#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0

set -euo pipefail

CARGO_DENY_VERSION="${MELO_CARGO_DENY_VERSION:-0.19.9}"
SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
WORKSPACE_DIR="$(CDPATH= cd -- "${SCRIPT_DIR}/.." && pwd)"

if command -v cargo-deny >/dev/null 2>&1 && [ "${MELO_CARGO_DENY_FORCE_BOOTSTRAP:-0}" != "1" ]; then
  CARGO_DENY_BIN="$(command -v cargo-deny)"
else
  if [ -n "${MELO_CARGO_DENY_ROOT:-}" ]; then
    INSTALL_ROOT="${MELO_CARGO_DENY_ROOT}"
  elif [ -x "${TMPDIR:-/tmp}/melo-cargo-deny-${CARGO_DENY_VERSION}/bin/cargo-deny" ]; then
    INSTALL_ROOT="${TMPDIR:-/tmp}/melo-cargo-deny-${CARGO_DENY_VERSION}"
  elif [ -x "${TMPDIR:-/tmp}/melo-cargo-deny/bin/cargo-deny" ]; then
    INSTALL_ROOT="${TMPDIR:-/tmp}/melo-cargo-deny"
  elif [ -x "/private/tmp/melo-cargo-deny/bin/cargo-deny" ]; then
    INSTALL_ROOT="/private/tmp/melo-cargo-deny"
  else
    INSTALL_ROOT="${TMPDIR:-/tmp}/melo-cargo-deny-${CARGO_DENY_VERSION}"
  fi
  BOOTSTRAP_CARGO_HOME="${MELO_CARGO_DENY_CARGO_HOME:-${TMPDIR:-/tmp}/melo-cargo-home}"
  if [ ! -x "${INSTALL_ROOT}/bin/cargo-deny" ]; then
    CARGO_HOME="${BOOTSTRAP_CARGO_HOME}" CARGO_INSTALL_ROOT="${INSTALL_ROOT}" cargo install cargo-deny --locked --version "${CARGO_DENY_VERSION}"
  fi
  CARGO_DENY_BIN="${INSTALL_ROOT}/bin/cargo-deny"
fi

cd "${WORKSPACE_DIR}"

if [ "$#" -eq 0 ]; then
  set -- check bans licenses sources
fi

exec "${CARGO_DENY_BIN}" "$@"
