#!/bin/sh
# Builds the phone release tarball: ClockCtrl-Linux-<version>-aarch64-alpine.tar.gz
# (clockctrl, icon, desktop entry, the wake helper, install.sh).
set -eu
cd "$(dirname "$0")/.."
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
sh scripts/build-phone.sh --release
R=target/release-pkg/ClockCtrl-Linux-$V-aarch64-alpine
rm -rf "$R"; mkdir -p "$R/wake" "$R/login"
cp target/aarch64-unknown-linux-musl/release/clockctrl target/aarch64-unknown-linux-musl/release/clockctrl-login "$R/"
cp data/com.vknxworks.ClockCtrl.desktop data/com.vknxworks.ClockCtrl.metainfo.xml data/icons/com.vknxworks.ClockCtrl.png LICENSE "$R/"
cp data/wake/clockctrl-wake data/wake/clockctrl-wake.path.in data/wake/clockctrl-wake.service.in data/wake/clockctrl.tmpfiles "$R/wake/"
# (For the apk package only: install.sh doesn't put anything on the login screen.)
cp data/login/clockctrl-login.service data/login/clockctrl.conf "$R/login/"
cp scripts/install.sh "$R/install.sh"
chmod +x "$R/install.sh" "$R/clockctrl" "$R/wake/clockctrl-wake"
tar -czf "$R.tar.gz" -C target/release-pkg "$(basename "$R")"
sha256sum "$R.tar.gz" | sed 's# .*/#  #' > "$R.tar.gz.sha256"
echo "$R.tar.gz"
