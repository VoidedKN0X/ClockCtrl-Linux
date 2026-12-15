# ClockCtrl for Linux phones: development

Building, testing and the test hooks. What the app does and how to install it: [README.md](README.md).

Test hooks (every `*_TEST*` variable, screen hooks, test-only options, frame measurements,
`CTRL_BLUR*`) exist only in builds with the `testhooks` cargo feature, which is off by default and
never used by `scripts/build-phone.sh --release` or `scripts/make-release.sh`:
`scripts/build-phone.sh --profile phonetest --features testhooks`, `cargo test --features testhooks`.

## Build

On a PC, cross-compiled for the phone (nothing is built on the phone):

```sh
scripts/make-sysroot.sh                          # once: the phone's libraries (Alpine aarch64)
scripts/build-phone.sh --release                 # cross-build for the phone
scripts/make-release.sh                          # the release tarball (with install.sh and wake/)
PHONE=user@172.16.42.1 scripts/install-phone.sh  # build and install into the phone's ~/.local
CLOCKCTRL_DATA=/tmp/clock-test cargo run         # run on this computer with test data
cargo test                                       # the unit tests (the Android app's, ported)
python3 -I scripts/i18n.py table . <android-res> # the translation tables from the Android app's strings
python3 -I scripts/make-icon.py <android-res>/ data/icons/com.vknxworks.ClockCtrl.png night  # the app icon
```

For checking on a device: `CLOCKCTRL_DATA=<dir>` runs a separate instance with its own data (it never
talks to the real ClockCtrl or the wake helper), `CLOCKCTRL_QUIT_AFTER=<seconds>` quits it after that
long, `CLOCKCTRL_TAB=alarms|clock|timer|stopwatch`,
`CLOCKCTRL_PAGE=you|settings|settings:end|lockon|lockoff|lock|edit:new|edit:<id>|cities|sunrise|egg`,
`CLOCKCTRL_RING_SUM=1` (the dismiss sum opens at once),
`CLOCKCTRL_24H=0|1` and `CLOCKCTRL_AUTO=ok` (answers the next dialog). `CLOCKCTRL_WIDTHS=1` prints the widgets wider than the window after 3 s. `CLOCKCTRL_TEST_FRAMES=12`
scrolls the visible list for 4 s after 12 s and prints the frame times (`CTRL_BLUR=0` turns the blur
behind the tab bar off, `CTRL_BLUR_RADIUS=<dp>` changes its radius).

### Long runs and large text (test builds)

`CLOCKCTRL_TEST_SOAK=5` goes back to the first screen and opens the next tab or screen every 5 s, round and
round (`CLOCKCTRL_TEST_SOAK_ONLY=a,b` only those steps; `blank` is a plain page to compare with), to watch
memory, threads and file descriptors over 10 minutes. `CLOCKCTRL_TEST_FONT=1.25` or `CTRL_FONT_SCALE=1.25`
scales text like the system's text size and prints `TEST overflow` lines for anything wider than the
window. `CTRL_TEST_RELEASE=1` reports whether closed screens are freed (release.rs; `=0` keeps their
handlers).

## Releases

Releases are built by GitHub Actions, not on the PC (`.github/workflows/ci.yml`): bump `version` in
`Cargo.toml`, write the release note as the commit message's body, push to main. The tests run first;
then `scripts/make-release.sh` builds the tarball natively on aarch64 in Alpine edge, and the release is
published with the tarball, its SHA-256 and a build attestation.
