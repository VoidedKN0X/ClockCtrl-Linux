#!/bin/sh
# Installs ClockCtrl on the phone. Run it in this folder:
#
#   sudo sh install.sh       ClockCtrl for you, plus the wake helper (asks for your password once)
#   sh install.sh            ClockCtrl only: alarms then ring only while the phone is awake
#   sudo sh install.sh --remove-wake-helper
#
# ClockCtrl itself always runs as you, never as root. The wake helper is the only part that
# needs root: a systemd path unit and a 50-line script (wake/clockctrl-wake, read it first) that
# reads one number, the time of your next alarm, from ~/.local/state/clockctrl/wake-at and
# sets a systemd timer with WakeSystem=yes, so the phone wakes from suspend to ring.
# Needs: gtk4.0 libadwaita gnome-keyring gstreamer gst-plugins-base gst-plugins-good wireplumber
set -eu
cd "$(dirname "$0")"
# Who ClockCtrl is installed for: you, also when run with sudo.
U=${SUDO_USER:-$(id -un)}
UH=$(getent passwd "$U" | cut -d: -f6)
UID_=$(id -u "$U")
STATE="$UH/.local/state/clockctrl"

if [ "${1:-}" = "--remove-wake-helper" ]; then
    [ "$(id -u)" = 0 ] || { echo "Run it with sudo." >&2; exit 1; }
    systemctl disable --now clockctrl-wake.path 2>/dev/null || true
    systemctl stop clockctrl-wakeup.timer 2>/dev/null || true
    rm -f /etc/systemd/system/clockctrl-wake.path /etc/systemd/system/clockctrl-wake.service /usr/local/libexec/clockctrl-wake
    systemctl daemon-reload
    echo "Wake helper removed."
    exit 0
fi

as_user() {
    if [ "$(id -u)" = 0 ]; then su "$U" -s /bin/sh -c "$1"; else sh -c "$1"; fi
}

# ClockCtrl for the user (no root).
as_user "set -e
  mkdir -p ~/.local/bin ~/.local/share/applications ~/.local/share/icons/hicolor/256x256/apps '$STATE'
  pgrep -x clockctrl >/dev/null && ~/.local/bin/clockctrl --quit 2>/dev/null || true
  install -m 755 '$PWD/clockctrl' ~/.local/bin/clockctrl
  sed \"s#^Exec=clockctrl#Exec=\$HOME/.local/bin/clockctrl#\" '$PWD/com.vknxworks.ClockCtrl.desktop' > ~/.local/share/applications/com.vknxworks.ClockCtrl.desktop
  install -m 644 '$PWD/com.vknxworks.ClockCtrl.png' ~/.local/share/icons/hicolor/256x256/apps/
  gtk4-update-icon-cache -q -t -f ~/.local/share/icons/hicolor 2>/dev/null || true
  # The login entry is ClockCtrl's to write (Settings > Run in the background); only an existing one
  # is pointed at the new binary here.
  [ ! -f ~/.config/autostart/com.vknxworks.ClockCtrl.Background.desktop ] || printf '[Desktop Entry]\\nType=Application\\nName=ClockCtrl\\nComment=Rings your alarms and timers\\nExec=%s --background\\nIcon=com.vknxworks.ClockCtrl\\nTerminal=false\\nNoDisplay=true\\nX-GNOME-Autostart-enabled=true\\n' \"\$HOME/.local/bin/clockctrl\" > ~/.config/autostart/com.vknxworks.ClockCtrl.Background.desktop"

if [ "$(id -u)" = 0 ]; then
    install -D -m 755 -o root -g root wake/clockctrl-wake /usr/local/libexec/clockctrl-wake
    sed "s#@STATE@#$STATE#g" wake/clockctrl-wake.path.in > /etc/systemd/system/clockctrl-wake.path
    sed "s#@STATE@#$STATE#g; s#@UID@#$UID_#g" wake/clockctrl-wake.service.in > /etc/systemd/system/clockctrl-wake.service
    chmod 644 /etc/systemd/system/clockctrl-wake.path /etc/systemd/system/clockctrl-wake.service
    systemctl daemon-reload
    systemctl enable --now clockctrl-wake.path
    echo "Wake helper installed: the phone wakes from sleep for your alarms."
else
    echo "Without sudo the wake helper wasn't installed: alarms ring only while the phone is awake."
fi
echo "ClockCtrl installed. Open it from the app grid; it starts by itself when you log in."
