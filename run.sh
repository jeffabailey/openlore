#!/usr/bin/env bash
#
# run.sh — build and launch the canonical OpenLore web UI (`openlore-review-app`)
# locally on loopback (ADR-013), matching the AWS deployment 1:1.
#
# Delegates to `./review-app-preview.sh`, which builds `openlore-review-app` and
# starts a hermetic local preview (fake Bluesky/PDS/GitHub/claim index on
# 127.0.0.1). It prints a one-click sign-in link, public profiles and public
# repo pages (`/repo/{owner}/{name}`) to open. Nothing leaves this machine.
#
# Usage:
#   ./run.sh [--help]
#
# Press Ctrl-C (or close stdin) to stop the app and all fake servers.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
exec "$REPO_ROOT/review-app-preview.sh" "$@"
