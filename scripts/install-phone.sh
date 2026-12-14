#!/bin/sh
# Build ClockCtrl for the phone here, then install it into the phone user's ~/.local (no root
# needed): binary, app-grid entry and icon. The wake helper needs root once: copy the release
# folder to the phone and run "sudo sh install.sh" there (or see data/wake/).
#   PHONE=user@172.16.42.1 scripts/install-phone.sh
set -eu
cd "$(dirname "$0")/.."
PHONE="${PHONE:-user@172.16.42.1}"
SSH_OPTS="${SSH_OPTS:-}"
PROFILE="${PROFILE:-release}"
sh scripts/build-phone.sh --profile "$PROFILE"
tar -cf - -C target/aarch64-unknown-linux-musl/"$PROFILE" clockctrl -C "$PWD/data" com.vknxworks.ClockCtrl.desktop -C "$PWD/data/icons" com.vknxworks.ClockCtrl.png |
ssh $SSH_OPTS "$PHONE" 'set -e
  d=$(mktemp -d); tar -xf - -C "$d"
  mkdir -p ~/.local/bin ~/.local/share/applications ~/.local/share/icons/hicolor/256x256/apps
  # A running ClockCtrl keeps the old binary: it stops first and starts again below.
  pgrep -x clockctrl >/dev/null && ~/.local/bin/clockctrl --quit 2>/dev/null || true
  install -m 755 "$d/clockctrl" ~/.local/bin/clockctrl
  sed "s#^Exec=clockctrl#Exec=$HOME/.local/bin/clockctrl#" "$d/com.vknxworks.ClockCtrl.desktop" > ~/.local/share/applications/com.vknxworks.ClockCtrl.desktop
  install -m 644 "$d/com.vknxworks.ClockCtrl.png" ~/.local/share/icons/hicolor/256x256/apps/
  # Started at login so alarms ring after a restart (ClockCtrl also writes this itself).
  mkdir -p ~/.config/autostart
  printf "[Desktop Entry]\nType=Application\nName=ClockCtrl\nComment=Rings your alarms and timers\nExec=%s --background\nIcon=com.vknxworks.ClockCtrl\nTerminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n" "$HOME/.local/bin/clockctrl" > ~/.config/autostart/com.vknxworks.ClockCtrl.Background.desktop
  rm -rf "$d"
  gtk4-update-icon-cache -q -t -f ~/.local/share/icons/hicolor 2>/dev/null || true
  update-desktop-database -q ~/.local/share/applications 2>/dev/null || true
  echo "installed: ~/.local/bin/clockctrl"'
