# ClockCtrl for Linux phones

[![Tests](https://github.com/VoidedKN0X/ClockCtrl-Linux/actions/workflows/ci.yml/badge.svg?branch=main&event=push)](https://github.com/VoidedKN0X/ClockCtrl-Linux/actions/workflows/ci.yml) [![Latest release](https://img.shields.io/github/v/release/VoidedKN0X/ClockCtrl-Linux?label=release)](https://github.com/VoidedKN0X/ClockCtrl-Linux/releases/latest) [![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)

**A private, offline clock app for postmarketOS / Phosh: alarms, world clock, timers and a stopwatch.**

The Linux port of [ClockCtrl](https://github.com/VoidedKN0X/ClockCtrl) for Android: the same app, written
natively in Rust with GTK 4 and libadwaita (no emulation, no web view). Alarms that wake the phone from
sleep and ring over the lock screen, a world clock, several timers at once and a stopwatch with laps. It
never goes online.

Part of the Ctrl series by VKNXWorks.

## Screenshots

<p>
  <img src="data/screenshots/1-alarms.png" width="200" alt="Alarms with repeat days and sunrise">
  <img src="data/screenshots/2-world-clock.png" width="200" alt="Clock and world clock">
  <img src="data/screenshots/3-timers.png" width="200" alt="Several timers at once">
</p>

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
- **Rings before the first unlock** (with the apk package, on phones whose login screen is Phrog): after the phone
  restarts, alarms and timers also ring at the login screen, before anyone has logged in. A panel shows the time and
  big Snooze and Stop buttons, never the alarm's name; a volume key works too, and the phone stays locked.
  After you log in ClockCtrl goes on with it. On by default, with a switch in Settings.
  See [At the login screen](#at-the-login-screen)
- **Upcoming alarm notice**: a quiet notification some time before an alarm rings (2 hours by default; 30 minutes,
  1 hour or off in Settings) with **Skip this alarm**, for the morning you're up before your alarm. It never wakes
  the phone: a sleeping phone shows it when it next wakes. Alarms with a dismiss sum get the notice without the button.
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
- **Ctrl Tonal look**, shared by every Ctrl app (as in ClockCtrl for Android): every screen in deep
  tones of one colour (soft light ones in light mode), worked out from the phone's accent colour with
  "Colour from wallpaper" (on by default) or from ClockCtrl's own teal; cards as solid rounded blocks,
  the Pulse ring around the time on the Clock tab, a floating pill tab bar over a blur of what scrolls
  under it (a rail on the left on wide screens), accent switches that tick, system fonts only. Dark or light follows Phosh's dark-style
  setting or is chosen (System, Light, Dark, Black); Reduce transparency makes the tab bar solid
  and blurs nothing
- **Short vibrations** when you switch tabs, flip a switch or type your PIN; a firmer one after a
  wrong PIN. They follow the phone's own feedback setting (feedbackd): on silent nothing vibrates.
  The app has no switch of its own for them.
- **Strong vibration for alarms and timers:** a pattern of its own (three short beats and a long one) for which
  ClockCtrl asks the phone for full strength, for as long as it rings. On silent the phone refuses it:
  see [Vibrating on silent](#vibrating-on-silent)
- Hidden easter eggs: the clock at 13:37, and stopping the stopwatch at exactly 10.00 seconds

## Vibrating on silent

With the phone on silent, alarms and timers play their sound but only vibrate when ClockCtrl is in the phone's
list of apps that may do that (feedbackd's `allow-important`). Then it's the phone's own alarm vibration,
not the stronger pattern. This adds ClockCtrl and keeps the apps that are already in the list (run it
as yourself, without `sudo`):

```sh
gsettings set org.sigxcpu.feedbackd allow-important "$(gsettings get org.sigxcpu.feedbackd allow-important | sed "/com.vknxworks.ClockCtrl/b;s/^.*\[\]$/['com.vknxworks.ClockCtrl']/;t;s/]$/, 'com.vknxworks.ClockCtrl']/")"
```

## Install

**With apk (recommended).** Add the [Ctrl apk repository](https://github.com/VoidedKN0X/ctrl-apk) to the phone once (three commands, in its README), then:

```sh
sudo apk add clockctrl
```

It installs in `/usr` with everything it needs, and updates with the rest of the system (`sudo apk upgrade`, or GNOME Software's updates).

**Or by hand, from a release:**

On the phone (postmarketOS / Alpine edge, aarch64), the packages it uses (they come with Phosh):

```sh
sudo apk add gtk4.0 libadwaita gnome-keyring gstreamer gst-plugins-base gst-plugins-good wireplumber feedbackd
```

Then download `ClockCtrl-Linux-<version>-aarch64-alpine.tar.gz` from the releases, and:

```sh
tar -xzf ClockCtrl-Linux-*-aarch64-alpine.tar.gz
cd ClockCtrl-Linux-*-aarch64-alpine
sudo sh install.sh
```

ClockCtrl itself goes into your `~/.local` and always runs as you. Open it once from the app grid: from
then on it starts by itself when you log in (`~/.config/autostart`), so alarms ring after a restart.
*Settings > Run in the background* turns that off: no autostart entry, and ClockCtrl quits when you close
its window (alarms and timers then only ring while it's open).

### The wake helper (why `sudo`)

A suspended phone can only be woken by its real-time clock, and only root may set that. `sudo sh
install.sh` installs the one part of ClockCtrl that runs as root, and nothing else:

- `/usr/local/libexec/clockctrl-wake`: a short shell script (read it in `wake/` first). It reads **only
  numbers**, the times of your next alarms and timers, from `wake-at` and `login-alarms` in
  `~/.local/state/clockctrl` (plain files owned by you, no links), accepts only times within the next 8 days, and sets a
  systemd timer with `WakeSystem=yes` (`clockctrl-wakeup.timer`) that wakes the phone 3 seconds early. It never prints or logs
  the file's contents
- `/etc/systemd/system/clockctrl-wake.path` and `clockctrl-wake.service`: systemd runs the script when
  those files change, and once when the phone starts; the service is sandboxed (no network, read-only system and home, no capabilities but
  reading your file)

Without it (`sh install.sh` without sudo) ClockCtrl works the same while the phone is awake, keeps the
phone awake while a timer runs, and the Alarms tab says alarms only ring while the phone is awake.
Remove it with `sudo sh install.sh --remove-wake-helper`. Check it with
`systemctl list-timers clockctrl-wakeup.timer`.

### At the login screen

Until you log in after a restart, nobody can reach your files and ClockCtrl can't run. For that time the apk package has a
small program of its own, `clockctrl-login`. It runs inside the login screen's session, as the login screen's own user,
and ends when you log in: no root, no network, no way to your home folder.

- ClockCtrl writes down what is due in the next 8 days in `~/.local/state/clockctrl/login-alarms`: at most 16 lines of numbers
  (when, alarm or timer, sum or not, sound and vibration, how long), **no names**. The wake helper checks those numbers and
  puts them where only the login screen's user can read them (`/run/clockctrl/due`). The switch off: no alarm is written there
- What you stop or snooze at the login screen is written to `/run/clockctrl/done`, as numbers too, and ClockCtrl goes
  on with it after the login: a snooze rings on time, a stopped alarm stays stopped, one that still rings goes on
- An alarm with a sum can only be snoozed there
- The power button turns the screen off while it goes on ringing; press it once more and the panel is back

Its limits: it rings with the usual alarm sound, because a sound you chose may lie in your home folder; while
an alarm is snoozed there the phone stays awake; restarting the phone once more during such a snooze loses the snooze; a phone
that is switched off doesn't start for an alarm. It needs greetd with the login
screen Phrog: with another login screen, or installed by hand, this program isn't started and nothing rings before the login.

### Using it as your clock app

Phosh and GNOME have **no "default clock app" setting** (and no standard "set alarm" request between
apps, like Android's), so there is nothing to register beyond the app-grid entry (`Categories=Clock`).
Other apps and scripts set alarms and timers with the command line or D-Bus actions above, for example:

```sh
gdbus call --session --dest com.vknxworks.ClockCtrl --object-path /com/vknxworks/ClockCtrl \
  --method org.gtk.Actions.Activate set-timer "[<(300, 'Tea')>]" {}
```

Turn off alarms in GNOME Clocks (if installed) so they don't ring twice; ClockCtrl never touches its data.

## Built by GitHub

**Built by GitHub, not on a personal computer.** Releases are built by [GitHub Actions](.github/workflows/ci.yml)
from the code in this repository, natively on aarch64 in Alpine edge, after the tests pass; the job that
builds has no secrets and the job that publishes runs none of the app's code.

**Check a download.** Compare `sha256sum ClockCtrl-Linux-<version>-aarch64-alpine.tar.gz` with the SHA-256 in
the release notes, and check where it was built with the [GitHub CLI](https://cli.github.com/):
`gh attestation verify ClockCtrl-Linux-<version>-aarch64-alpine.tar.gz -R VoidedKN0X/ClockCtrl-Linux --signer-workflow VoidedKN0X/ctrl-apk/.github/workflows/app-release.yml`
(the release workflow is shared by all Ctrl apps and lives in the Ctrl apk repository).

## Privacy

ClockCtrl never goes online: it has no network code, no server of its own and no analytics. The links on the You page open in your browser, only when you tap them.

So that alarms can ring before the first unlock, the apk package keeps a list of the times due in the next 8 days in `/run/clockctrl/due`: numbers only, no names, readable for the login screen's user (and root) only, and gone when the phone is switched off. What you stop or snooze there is written to `/run/clockctrl/done`, numbers only too; other programs on the phone can read that file, and it's also gone when the phone is switched off. With *Ring before the first unlock* off, no alarms are in it.

## Security

Found a security problem? Please don't open a public issue: [report it privately](https://github.com/VoidedKN0X/ClockCtrl-Linux/security/advisories/new). [SECURITY.md](SECURITY.md) says what counts, which versions get fixes and how releases are built and protected.

## What can't exist on Phosh

**Showing the ringing screen and the sunrise page over the lock screen**: Wayland's lock screen covers
every app window, so ClockCtrl shows an urgent notification there instead (it turns the screen on, with
Snooze and Dismiss), and the ringing window or sunrise page is in front as soon as you unlock; ringing
before the very first login after a restart is done by a [part of its own](#at-the-login-screen). **Snoozing with the volume keys**: Phosh keeps the volume keys for itself (they change the volume),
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

## Development

Building from source and testing: [DEVELOPMENT.md](DEVELOPMENT.md).

## Support the project

ClockCtrl is free and open source. If it's useful to you, you can support development on [GitHub Sponsors](https://github.com/sponsors/VoidedKN0X). Bugs and ideas are welcome in the [issue tracker](https://github.com/VoidedKN0X/ClockCtrl-Linux/issues). Starring the repo helps too.

## The Ctrl series

Native apps for self-hosted services and everyday tools, all with the same design. Most of them exist for Android and for Linux phones (postmarketOS / Phosh). The Android apps install from their Releases page or the [CtrlF-Droid](https://github.com/VoidedKN0X/CtrlF-Droid) F-Droid repo, the Linux apps with apk from the [Ctrl apk repository](https://github.com/VoidedKN0X/ctrl-apk).

| App | What it's for | Android | Linux |
| --- | --- | --- | --- |
| AdCtrl | Control your AdGuard Home DNS server | [AdCtrl](https://github.com/VoidedKN0X/AdCtrl) | [AdCtrl-Linux](https://github.com/VoidedKN0X/AdCtrl-Linux) |
| ArrCtrl | Radarr, Sonarr, Prowlarr, Bazarr, qBittorrent, autobrr and Cleanuparr in one app | [ArrCtrl](https://github.com/VoidedKN0X/ArrCtrl) | [ArrCtrl-Linux](https://github.com/VoidedKN0X/ArrCtrl-Linux) |
| AskCtrl | Chat with Claude, OpenAI and your own AI servers, with your own keys | [AskCtrl](https://github.com/VoidedKN0X/AskCtrl) | [AskCtrl-Linux](https://github.com/VoidedKN0X/AskCtrl-Linux) |
| AuthCtrl | Offline two-factor authenticator with an encrypted vault | [AuthCtrl](https://github.com/VoidedKN0X/AuthCtrl) | [AuthCtrl-Linux](https://github.com/VoidedKN0X/AuthCtrl-Linux) |
| BeamCtrl | TV remote for phones with an IR blaster | [BeamCtrl](https://github.com/VoidedKN0X/BeamCtrl) | – |
| BinCtrl | Waste collection calendar for Belgium, with reminders | [BinCtrl](https://github.com/VoidedKN0X/BinCtrl) | [BinCtrl-Linux](https://github.com/VoidedKN0X/BinCtrl-Linux) |
| CallCtrl | Phone app: dialer, call history and in-call screen | [CallCtrl](https://github.com/VoidedKN0X/CallCtrl) | – |
| CameraCtrl | Private camera with RAW (DNG) on every lens | [CameraCtrl](https://github.com/VoidedKN0X/CameraCtrl) | [CameraCtrl-Linux](https://github.com/VoidedKN0X/CameraCtrl-Linux) |
| ChatCtrl | Matrix chat client for matrix.org and self-hosted Synapse | [ChatCtrl](https://github.com/VoidedKN0X/ChatCtrl) | [ChatCtrl-Linux](https://github.com/VoidedKN0X/ChatCtrl-Linux) |
| **ClockCtrl** (this app) | Alarms, timers, stopwatch and world clock | [ClockCtrl](https://github.com/VoidedKN0X/ClockCtrl) | [ClockCtrl-Linux](https://github.com/VoidedKN0X/ClockCtrl-Linux) |
| ContactCtrl | Contacts: browse, edit, import and export | [ContactCtrl](https://github.com/VoidedKN0X/ContactCtrl) | – |
| CordCtrl | Unofficial, native Discord client | [CordCtrl](https://github.com/VoidedKN0X/CordCtrl) | [CordCtrl-Linux](https://github.com/VoidedKN0X/CordCtrl-Linux) |
| CraftyCtrl | Manage Minecraft servers on Crafty Controller | [CraftyCtrl](https://github.com/VoidedKN0X/CraftyCtrl) | [CraftyCtrl-Linux](https://github.com/VoidedKN0X/CraftyCtrl-Linux) |
| DateCtrl | Calendar for the calendars on your phone and your accounts | [DateCtrl](https://github.com/VoidedKN0X/DateCtrl) | [DateCtrl-Linux](https://github.com/VoidedKN0X/DateCtrl-Linux) |
| DiagCtrl | Offline phone tests and reports | [DiagCtrl](https://github.com/VoidedKN0X/DiagCtrl) | – |
| DocCtrl | Private, offline viewer for PDFs, e-books and comics | [DocCtrl](https://github.com/VoidedKN0X/DocCtrl) | [DocCtrl-Linux](https://github.com/VoidedKN0X/DocCtrl-Linux) |
| FilesCtrl | File manager with NFS, SMB, SFTP, FTP and WebDAV | [FilesCtrl](https://github.com/VoidedKN0X/FilesCtrl) | [FilesCtrl-Linux](https://github.com/VoidedKN0X/FilesCtrl-Linux) |
| FluxCtrl | Native Fluxer chat client with voice and video calls | [FluxCtrl](https://github.com/VoidedKN0X/FluxCtrl) | [FluxCtrl-Linux](https://github.com/VoidedKN0X/FluxCtrl-Linux) |
| FrigateCtrl | Watch and review your Frigate NVR cameras | [FrigateCtrl](https://github.com/VoidedKN0X/FrigateCtrl) | [FrigateCtrl-Linux](https://github.com/VoidedKN0X/FrigateCtrl-Linux) |
| GalleryCtrl | Private, offline gallery with an encrypted vault | [GalleryCtrl](https://github.com/VoidedKN0X/GalleryCtrl) | [GalleryCtrl-Linux](https://github.com/VoidedKN0X/GalleryCtrl-Linux) |
| HomeCtrl | Native app for your Home Assistant | [HomeCtrl](https://github.com/VoidedKN0X/HomeCtrl) | [HomeCtrl-Linux](https://github.com/VoidedKN0X/HomeCtrl-Linux) |
| ImmichCtrl | Photos and backup for your Immich server | [ImmichCtrl](https://github.com/VoidedKN0X/ImmichCtrl) | [ImmichCtrl-Linux](https://github.com/VoidedKN0X/ImmichCtrl-Linux) |
| JellyCtrl | Movies, shows, music and Live TV from Jellyfin | [JellyCtrl](https://github.com/VoidedKN0X/JellyCtrl) | [JellyCtrl-Linux](https://github.com/VoidedKN0X/JellyCtrl-Linux) |
| LijnCtrl | Live De Lijn bus and tram departures | [LijnCtrl](https://github.com/VoidedKN0X/LijnCtrl) | [LijnCtrl-Linux](https://github.com/VoidedKN0X/LijnCtrl-Linux) |
| LinkCtrl | Connect your phone and computer (KDE Connect) | [LinkCtrl](https://github.com/VoidedKN0X/LinkCtrl) | [LinkCtrl-Linux](https://github.com/VoidedKN0X/LinkCtrl-Linux) |
| LumenCtrl | Private, offline photo and video editor | [LumenCtrl](https://github.com/VoidedKN0X/LumenCtrl) | [LumenCtrl-Linux](https://github.com/VoidedKN0X/LumenCtrl-Linux) |
| MailCtrl | Email for Gmail and Proton Mail | [MailCtrl](https://github.com/VoidedKN0X/MailCtrl) | [MailCtrl-Linux](https://github.com/VoidedKN0X/MailCtrl-Linux) |
| MapsCtrl | Private, offline maps and navigation | [MapsCtrl](https://github.com/VoidedKN0X/MapsCtrl) | [MapsCtrl-Linux](https://github.com/VoidedKN0X/MapsCtrl-Linux) |
| MemoCtrl | Notes on your Memos server | [MemoCtrl](https://github.com/VoidedKN0X/MemoCtrl) | [MemoCtrl-Linux](https://github.com/VoidedKN0X/MemoCtrl-Linux) |
| NaviCtrl | Music player for Navidrome servers | [NaviCtrl](https://github.com/VoidedKN0X/NaviCtrl) | [NaviCtrl-Linux](https://github.com/VoidedKN0X/NaviCtrl-Linux) |
| NtfyCtrl | Shared ntfy push service for the Ctrl apps, with topics and history | – | [NtfyCtrl-Linux](https://github.com/VoidedKN0X/NtfyCtrl-Linux) |
| PaperCtrl | Scan and browse documents on Paperless-ngx | [PaperCtrl](https://github.com/VoidedKN0X/PaperCtrl) | [PaperCtrl-Linux](https://github.com/VoidedKN0X/PaperCtrl-Linux) |
| PrintCtrl | Bambu Lab printers through Bambuddy, and Spoolman spools | [PrintCtrl](https://github.com/VoidedKN0X/PrintCtrl) | [PrintCtrl-Linux](https://github.com/VoidedKN0X/PrintCtrl-Linux) |
| ProxCtrl | Manage your Proxmox VE server | [ProxCtrl](https://github.com/VoidedKN0X/ProxCtrl) | [ProxCtrl-Linux](https://github.com/VoidedKN0X/ProxCtrl-Linux) |
| RecorderCtrl | Private, offline voice recorder | [RecorderCtrl](https://github.com/VoidedKN0X/RecorderCtrl) | [RecorderCtrl-Linux](https://github.com/VoidedKN0X/RecorderCtrl-Linux) |
| ReelCtrl | Video and music player for the files on your phone and network streams | [ReelCtrl](https://github.com/VoidedKN0X/ReelCtrl) | [ReelCtrl-Linux](https://github.com/VoidedKN0X/ReelCtrl-Linux) |
| RideCtrl | Offline maintenance, fuel and mod log for your vehicles | [RideCtrl](https://github.com/VoidedKN0X/RideCtrl) | [RideCtrl-Linux](https://github.com/VoidedKN0X/RideCtrl-Linux) |
| SeerrCtrl | Request movies and shows on Seerr / Jellyseerr | [SeerrCtrl](https://github.com/VoidedKN0X/SeerrCtrl) | [SeerrCtrl-Linux](https://github.com/VoidedKN0X/SeerrCtrl-Linux) |
| SendCtrl | Send files and text to nearby devices with LocalSend | [SendCtrl](https://github.com/VoidedKN0X/SendCtrl) | [SendCtrl-Linux](https://github.com/VoidedKN0X/SendCtrl-Linux) |
| ShutterCtrl | Remote control and photo transfer for Canon cameras | [ShutterCtrl](https://github.com/VoidedKN0X/ShutterCtrl) | – |
| SkyCtrl | Weather, air quality, pollen and warnings for your places | [SkyCtrl](https://github.com/VoidedKN0X/SkyCtrl) | [SkyCtrl-Linux](https://github.com/VoidedKN0X/SkyCtrl-Linux) |
| SoundCtrl | JBL headphones and speakers, without the account | [SoundCtrl](https://github.com/VoidedKN0X/SoundCtrl) | – |
| SumCtrl | Offline calculator, unit converter and work tools | [SumCtrl](https://github.com/VoidedKN0X/SumCtrl) | [SumCtrl-Linux](https://github.com/VoidedKN0X/SumCtrl-Linux) |
| SynapseCtrl | Administer your Matrix Synapse server | [SynapseCtrl](https://github.com/VoidedKN0X/SynapseCtrl) | [SynapseCtrl-Linux](https://github.com/VoidedKN0X/SynapseCtrl-Linux) |
| TalkCtrl | Cardo intercom settings, radio and updates | [TalkCtrl](https://github.com/VoidedKN0X/TalkCtrl) | – |
| TapoCtrl | Tapo plugs, bulbs and cameras on your home network | [TapoCtrl](https://github.com/VoidedKN0X/TapoCtrl) | [TapoCtrl-Linux](https://github.com/VoidedKN0X/TapoCtrl-Linux) |
| TextCtrl | Private SMS and MMS messaging | [TextCtrl](https://github.com/VoidedKN0X/TextCtrl) | – |
| TrueCtrl | Monitor and manage your TrueNAS server | [TrueCtrl](https://github.com/VoidedKN0X/TrueCtrl) | [TrueCtrl-Linux](https://github.com/VoidedKN0X/TrueCtrl-Linux) |
| TubeCtrl | YouTube without ads, with SponsorBlock, Return YouTube Dislike and DeArrow | [TubeCtrl](https://github.com/VoidedKN0X/TubeCtrl) | [TubeCtrl-Linux](https://github.com/VoidedKN0X/TubeCtrl-Linux) |
| VaultCtrl | Bitwarden and Vaultwarden password manager | [VaultCtrl](https://github.com/VoidedKN0X/VaultCtrl) | [VaultCtrl-Linux](https://github.com/VoidedKN0X/VaultCtrl-Linux) |
| WakeCtrl | Keep the screen awake, per app or while charging | [WakeCtrl](https://github.com/VoidedKN0X/WakeCtrl) | – |
| WrtCtrl | Manage your OpenWrt router | [WrtCtrl](https://github.com/VoidedKN0X/WrtCtrl) | [WrtCtrl-Linux](https://github.com/VoidedKN0X/WrtCtrl-Linux) |

## License

GPL-3.0, like ClockCtrl.
