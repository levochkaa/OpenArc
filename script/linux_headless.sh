#!/usr/bin/env bash
# The headless OpenArc of a Linux machine, from a development build (docs/headless.md): copies the layout
# `script/gpui_shell.sh linux-build` made on the build host to a folder of its own there, so the browser that serves
# agents is not the one the next build replaces, links `openarc` into ~/.local/bin and installs the systemd user
# service. A release's package needs none of this: `openarc service install --allow-agents` there.
#
#   script/linux_headless.sh install     build, copy, link, install the service and the agents' skill
#   script/linux_headless.sh refresh     build and copy again, then restart the service; the profile stays
#   script/linux_headless.sh status      the copy's version, the commit it was built from, the service and the account
#   script/linux_headless.sh uninstall   remove the service, the copy and the link; the profile stays
#
# --no-build takes the layout as the last linux-build left it. OPENARC_DESKTOP_HOST names the machine (default wsl).
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
HOST="${OPENARC_DESKTOP_HOST:-wsl}"
# On the host, under its home folder.
LAYOUT="openarc-desktop/linux"
COPY=".local/opt/openarc"
action="${1:-}"
build=1
[[ "${2:-}" != "--no-build" ]] || build=0

copy_layout() {
  if [[ "$build" == 1 ]]; then
    "$ROOT_DIR/script/gpui_shell.sh" linux-build
  fi
  local commit
  commit="$(git -C "$ROOT_DIR" rev-parse --short HEAD)$(git -C "$ROOT_DIR" diff --quiet HEAD -- || echo '+changes')"
  ssh "$HOST" "set -e
    test -x \$HOME/$LAYOUT/openarc || { echo 'No Linux layout on the host: run script/gpui_shell.sh linux-build.' >&2; exit 1; }
    # The files change under a running browser otherwise.
    if [ -x \$HOME/$COPY/openarc ]; then \$HOME/$COPY/openarc service stop 2>/dev/null || true; fi
    mkdir -p \$HOME/$COPY \$HOME/.local/bin
    rsync -a --delete --exclude '*.log' --exclude '*.out' --exclude extensions \$HOME/$LAYOUT/ \$HOME/$COPY/
    # A development build's debug information is most of its size; the symbol names stay for a panic's backtrace.
    if command -v strip >/dev/null; then
      strip --strip-debug \$HOME/$COPY/openarc \$HOME/$COPY/chrome-engine/libopenarc_chrome_shell.so 2>/dev/null || true
    fi
    printf '%s\n' '$commit, copied '\"\$(date -u +%Y-%m-%dT%H:%MZ)\" > \$HOME/$COPY/development-build
    ln -sfn \$HOME/$COPY/openarc \$HOME/.local/bin/openarc
    \$HOME/$COPY/openarc --version"
}

case "$action" in
  install)
    copy_layout
    ssh "$HOST" "set -e; \$HOME/$COPY/openarc service install --allow-agents; \$HOME/$COPY/openarc skill install"
    ;;
  refresh)
    copy_layout
    ssh "$HOST" "\$HOME/$COPY/openarc service start"
    ;;
  status)
    ssh "$HOST" "\$HOME/$COPY/openarc --version; cat \$HOME/$COPY/development-build
      systemctl --user is-enabled openarc-headless.service; systemctl --user is-active openarc-headless.service
      \$HOME/$COPY/openarc account"
    ;;
  uninstall)
    ssh "$HOST" "if [ -x \$HOME/$COPY/openarc ]; then \$HOME/$COPY/openarc service uninstall; fi
      rm -rf \$HOME/$COPY
      if [ \"\$(readlink \$HOME/.local/bin/openarc 2>/dev/null)\" = \$HOME/$COPY/openarc ]; then rm -f \$HOME/.local/bin/openarc; fi"
    ;;
  *)
    sed -n '2,13p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//' >&2
    exit 2
    ;;
esac
