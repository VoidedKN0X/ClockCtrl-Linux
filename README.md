# ClockCtrl for Linux phones

**A private, offline clock app for postmarketOS / Phosh: alarms, world clock, timers and a stopwatch.**

The Linux port of [ClockCtrl](https://github.com/VoidedKN0X/ClockCtrl) for Android: the same app, written
natively in Rust with GTK 4 and libadwaita (no emulation, no web view). Alarms that wake the phone from
sleep and ring over the lock screen, a world clock, several timers at once and a stopwatch with laps. It
never goes online.

Part of the Ctrl series by VKNXWorks.

## Features

- **Works fully offline.** ClockCtrl has no network code at all. Alarms, timers and cities are stored only
  on this phone
- **Alarms** that repeat on the days you pick or ring once, with a label, their own sound (or silent) and
  vibration. Skip just the next ring of a repeating alarm, and see how long until each alarm rings
- **Reliable ringing:** ClockCtrl runs in the background from login (also with its window closed) and
  rings on the wall clock, right after the phone wakes from suspend. With the small **wake helper**
  (installed once with `sudo`, see below) the phone wakes from suspend by itself for every alarm, snooze,
  sunrise and timer. Alarms ring at **alarm volume** (the speaker is turned up to the level you choose for
  as long as it rings, and back afterwards), also in Do Not Disturb, show an urgent notification that
  turns the screen on over the lock screen, keep the phone from sleeping while they ring, and are set
  again after a change of time or time zone
- **Ringing screen** with Snooze and Dismiss, also on the notification. Snooze length, how long an alarm
  rings before it goes quiet, and gradually louder sound are in Settings; an alarm that goes quiet leaves
  a **missed alarm** notification. A snoozed alarm shows a notification with Dismiss
- **Sunrise alarm** (per alarm): 5 to 30 minutes before the alarm, a full-screen page slowly turns from a
  deep warm colour to bright white while the screen brightens, then the sound fades in. If you're using the
  phone then, a quiet notification shows instead. **I'm awake** skips that ring
- **Solve a sum to dismiss** (per alarm): an easy, medium or hard sum with a large keypad and screen-reader
  labels; Snooze stays one tap, and after 3 wrong answers you get a new sum
- **World clock:** your local time and date in the Pulse ring (it fills as the hour goes by, or the minute
  with seconds on), the next alarm, and any cities you add with the difference to your time. Every time
  zone on the phone, searchable by city, zone or UTC offset
- **Timers:** type a time (it fills in from the right, like a microwave) or tap a preset, run several at
  once, pause, add a minute, reset and name them. Running and paused timers have a notification with
  Pause / +1 min or Resume / Reset
- **Stopwatch** with laps (fastest and slowest marked), kept running in a notification with Pause / Lap or
  Resume / Reset while you use other apps. Copy the laps or save them as a CSV file
- **Export and import** your alarms (add them to yours or replace yours) and your settings and world clock
  cities, in the same JSON formats as the Android app, so files move between the two
- **Works with other apps:** `clockctrl --set-alarm 07:30 --label Gym --days 1,2,3,4,5`,
  `clockctrl --set-timer 300`, `--snooze-alarm` and `--dismiss-alarm` (Android's "Set alarm" / "Set timer"
  requests), the same over D-Bus (`app.set-alarm`, `app.set-timer`), and the app-grid actions **New
  alarm**, **Alarms**, **Timer** and **Stopwatch** (long-press the icon)
- **App lock** with its own PIN (at least 6 digits, PBKDF2 with 600,000 rounds, wrong-PIN waits that
  survive restarts) and optional fingerprint unlock through fprintd; lock again as soon as you leave,
  after 1, 5 or 15 minutes or 1 hour away, or only when the app restarts. **Ringing alarms and timers can
  always be stopped**: they have their own window, never behind the lock. "Forgot PIN?" resets ClockCtrl's
  own settings after you confirm with your phone's password, and keeps your alarms
- **English, Dutch, French and German**, following the phone's language; 24 or 12 hours following the
  phone's clock setting; the week starting on the phone's day, Monday, Saturday or Sunday
- **Ctrl Tonal look**, shared by every Ctrl app (as in ClockCtrl 0.12 for Android): every screen in deep
  tones of one colour (soft light ones in light mode), worked out from the phone's accent colour with
  "Colour from wallpaper" (on by default) or from ClockCtrl's own teal; cards as solid rounded blocks,
  the Pulse ring around the time on the Clock tab, a floating pill tab bar over a blur of what scrolls
  under it (a rail on the left on wide screens), accent switches that tick, system fonts only. Dark or light follows Phosh's dark-style
  setting or is chosen (System, Light, Dark, Black); Reduce transparency makes the tab bar solid
  and blurs nothing
- Hidden easter eggs: the clock at 13:37, and stopping the stopwatch at exactly 10.00 seconds

## Install

On the phone (postmarketOS / Alpine edge, aarch64), the packages it uses (they come with Phosh):

```sh
sudo apk add gtk4.0 libadwaita gnome-keyring gstreamer gst-plugins-base gst-plugins-good wireplumber
```

Then download `ClockCtrl-Linux-<version>-aarch64-alpine.tar.gz` from the releases, and:

```sh
tar -xzf ClockCtrl-Linux-*-aarch64-alpine.tar.gz
cd ClockCtrl-Linux-*-aarch64-alpine
sudo sh install.sh
```

ClockCtrl itself goes into your `~/.local` and always runs as you. Open it once from the app grid: from
then on it starts by itself when you log in (`~/.config/autostart`), so alarms ring after a restart.

### The wake helper (why `sudo`)

A suspended phone can only be woken by its real-time clock, and only root may set that. `sudo sh
install.sh` installs the one part of ClockCtrl that runs as root, and nothing else:

- `/usr/local/libexec/clockctrl-wake`: a 50-line shell script (read it in `wake/` first). It reads **one
  number**, the time of your next alarm or timer, from `~/.local/state/clockctrl/wake-at` (a plain file
  owned by you, no links), accepts only a time within the next 8 days, and sets a systemd timer with
  `WakeSystem=yes` (`clockctrl-wakeup.timer`) that wakes the phone 3 seconds early. It never prints or logs
  the file's contents
- `/etc/systemd/system/clockctrl-wake.path` and `clockctrl-wake.service`: systemd runs the script when that
  file changes; the service is sandboxed (no network, read-only system and home, no capabilities but
  reading your file)

Without it (`sh install.sh` without sudo) ClockCtrl works the same while the phone is awake, keeps the
phone awake while a timer runs, and the Alarms tab says alarms only ring while the phone is awake.
Remove it with `sudo sh install.sh --remove-wake-helper`. Check it with
`systemctl list-timers clockctrl-wakeup.timer`.

### Using it as your clock app

Phosh and GNOME have **no "default clock app" setting** (and no standard "set alarm" request between
apps, like Android's), so there is nothing to register beyond the app-grid entry (`Categories=Clock`).
Other apps and scripts set alarms and timers with the command line or D-Bus actions above, for example:

```sh
gdbus call --session --dest com.vknxworks.ClockCtrl --object-path /com/vknxworks/ClockCtrl \
  --method org.gtk.Actions.Activate set-timer "[<(300, 'Tea')>]" {}
```

Turn off alarms in GNOME Clocks (if installed) so they don't ring twice; ClockCtrl never touches its data.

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
`CLOCKCTRL_24H=0|1` and `CLOCKCTRL_AUTO=ok` (answers the next dialog). `CLOCKCTRL_TEST_FRAMES=12`
scrolls the visible list for 4 s after 12 s and prints the frame times (`CTRL_BLUR=0` turns the blur
behind the tab bar off, `CTRL_BLUR_RADIUS=<px>` changes its radius).

## Licence

GPL-3.0, like ClockCtrl.

## What can't exist on Phosh

**Showing the ringing screen and the sunrise page over the lock screen**: Wayland's lock screen covers
every app window, so ClockCtrl shows an urgent notification there instead (it turns the screen on, with
Snooze and Dismiss), and the ringing window or sunrise page is in front as soon as you unlock; ringing
before the very first unlock after a restart works once Phosh's session has started (autologin with the
lock screen). **Snoozing with the volume keys**: Phosh keeps the volume keys for itself (they change the volume),
so Snooze is on the ringing screen and the notification. **A separate alarm volume** doesn't exist in PipeWire: ClockCtrl turns the speaker up to
the alarm volume you pick while it rings (Alarm Stream role) and puts it back after. **Waking from
suspend** needs root, hence the optional wake helper. **The alarm icon in the status bar** and **Live
Update timer chips** are Android's; Phosh shows the notifications instead. **Hide in screenshots** and
**Hide in recent apps**: Wayland compositors give apps no way to keep their window out of screenshots or
the app switcher, so those switches are left out (a settings file from Android that has them is still
imported). **Android's notification, full-screen and exact-alarm permissions** map to Phosh's per-app
notification switches (the Alarms tab warns and turns them back on) and the wake helper. **The phone's
screen lock for "Forgot PIN?"** maps to the phone's own password prompt (polkit). **Android's ringtone
picker** maps to ClockCtrl's own list of the phone's sounds plus any sound file you pick. **Per-app
language** is an Android setting; ClockCtrl follows the phone's language. **Colour from wallpaper** takes the
accent colour chosen in the phone's settings (Phosh has no wallpaper colours like Material You) and works
out the tones from it, as Android does with the app's own colour.
