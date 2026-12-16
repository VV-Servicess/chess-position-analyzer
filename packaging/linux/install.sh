#!/bin/sh
# Install Chess Position Analyzer for the current user (no root required).
set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
prefix="${XDG_DATA_HOME:-$HOME/.local/share}"
bin_dir="${XDG_BIN_HOME:-$HOME/.local/bin}"

install -d "$bin_dir" "$prefix/applications" "$prefix/icons/hicolor/256x256/apps"
install -m 755 "$here/chess-position-analyzer" "$bin_dir/chess-position-analyzer"
install -m 644 "$here/chess-position-analyzer.desktop" \
    "$prefix/applications/chess-position-analyzer.desktop"
install -m 644 "$here/chess-position-analyzer.png" \
    "$prefix/icons/hicolor/256x256/apps/chess-position-analyzer.png"

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$prefix/applications" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t "$prefix/icons/hicolor" >/dev/null 2>&1 || true
fi

case ":$PATH:" in
    *":$bin_dir:"*) ;;
    *) echo "Note: add $bin_dir to your PATH to run chess-position-analyzer from a terminal." ;;
esac
echo "Installed Chess Position Analyzer to $bin_dir/chess-position-analyzer"
