#!/usr/bin/env bash
# Removes what install.sh installed: ./uninstall.sh (per user) or
# sudo ./uninstall.sh --system. The same as ./install.sh --uninstall [--system].
# Packed into the tarball as uninstall.sh.
set -euo pipefail
exec "$(dirname "$0")/install.sh" --uninstall "$@"
