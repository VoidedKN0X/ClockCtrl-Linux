# Changelog

What changed in each release of ClockCtrl for Linux, newest first. Every release on the [Releases page](https://github.com/VoidedKN0X/ClockCtrl-Linux/releases) has the same notes, with the download and its SHA-256.

This file follows the release list in the app's AppStream metadata (`data/com.vknxworks.ClockCtrl.metainfo.xml`), which is what GNOME Software shows.

## v1.0.26 (2027-01-02)

**New:** alarms and timers also ring after the phone has restarted, before anyone has logged in. A panel at the login screen shows the time with big Snooze and Stop buttons, never the alarm's name; a volume key snoozes an alarm or stops a timer, and the phone stays locked. After the login ClockCtrl goes on with it: a snooze rings on time, a stopped alarm stays stopped. It comes with the apk package, needs greetd with the login screen Phrog (without it nothing is started), and is on by default: Settings, "Ring before the first unlock". There it rings with the usual alarm sound, not one you chose; an alarm with a sum can only be snoozed; a snooze is lost if the phone restarts once more. The power button turns the screen off while it goes on ringing, and a second press brings the panel back. For this the package keeps the times due in the next 8 days, numbers only, where only the login screen (and root) can read them. Seen on a PC with the phone's system and login screen: ringing, Snooze, Stop, the volume key, the hand-over after the login, the update from 1.0.25 and removing the package. On a Fairphone: an alarm rang at the login screen after a restart, before anyone had logged in; Stop ended it and the volume went back. That was a one-time test with a made-up alarm; Snooze and the volume key weren't tried there.

**Fixed: an alarm's time could change without you wanting it.** When you typed an alarm's time with the keyboard, the new digits could land behind the old ones, and ClockCtrl silently took the nearest number: 07:30 could become 23:59, and 71 became 23. It has been like this since the first version. Now a third digit begins a new number, and a time that doesn't exist isn't saved: the field turns red and a message asks you to correct it. And a finger that began on the hour, the minute, + or - to scroll the page changed the time on the way; now it only scrolls. Please look once at the times of your alarms.

**Fixed: a keyring that answers late.** If your phone's keyring still waits for its password when you type your PIN, the lock page now says "Waiting for the keyring" and ClockCtrl opens by itself as soon as the password is given. Before, it gave up after 15 seconds and you had to type the PIN again.

**Fixed: "Forgot PIN?" asks the keyring first.** When the keyring's password question was closed or not answered, ClockCtrl's settings were already reset although the app lock stayed on. Now nothing is changed until the keyring is open.

**Very large text:** page titles, headings, the name of the open tab, cities and the names of alarms and timers go on in the next line or get smaller letters instead of being cut.

**Under the hood:** a file that is being saved for the first time at the very moment it is read is no longer taken for a damaged one, and the libraries for the keyring connection are up to date.

## v1.0.25 (2026-12-29)

**New:** an alarm or a finished timer can be answered on the phone's lock screen, without unlocking: the notification now has its Snooze, Dismiss, Stop and +1 min buttons there, and the phone stays locked. An alarm with a sum only offers Snooze. While something rings, ClockCtrl asks the phone's motor for its full strength instead of the usual three quarters. "Forgot PIN?" no longer resets anything when the app was unlocked while the phone's password prompt was open, and says so when you closed that prompt. A connected keyboard goes on typing the PIN after such a prompt.

## v1.0.24 (2026-12-29)

**Fixed: with the phone on its side, laps stay clear of the tab bar and what you type stays in sight.** The stopwatch's laps ran under the tab bar in large text. When the keyboard is open and little room is left, the page now scrolls to the field you type in, also after a turn of the screen, and nothing breaks when only a narrow strip of the window is left. Tested on a PC with the phone's system, at normal and twice the text size: all of this, 100 starts in a row, and an alarm with the app lock on: it rings over the lock, "Dismiss" and "Snooze" work without the PIN, a snoozed alarm rings again after ten minutes, and the app stays locked behind it. On a Fairphone 6: the update from 1.0.23 with a PIN; an alarm set before the update rang over the lock after it, and the stopwatch kept its laps. Not tried: a real finger, and turning the phone itself.

## v1.0.23 (2026-12-28)

**Fixed: ClockCtrl starts with the phone every time, so your alarms ring.** In rare cases ClockCtrl didn't start with the phone, and then no alarm rang until you opened it. This was found in tests on a PC and not seen on a phone; it can't happen any more. Your app lock's PIN is kept more carefully: when the phone's storage is full or its keyring doesn't take a new PIN, ClockCtrl says so and your old PIN keeps working, and your PIN stays when the phone's keyring service, gnome-keyring, is replaced by its successor oo7. With the phone on its side the fourth tab is on the screen, and in large text the pages "You", "Alarms" and "Timer" are no longer wider than the screen. Tested on a PC with the phone's system: 100 starts in the background, the change of keyring service, a full storage, "Forgot PIN?" and a stopwatch with 20 laps. On a Fairphone 6: the update from 1.0.22 with a PIN, and an alarm set before the update rang after it. Not tried: a real finger, and turning the phone itself.

## v1.0.22 (2026-12-27)

**Changed:** When an alarm or timer rings, ClockCtrl asks the phone for full vibration strength now, in a pattern of three short beats and a long one, again and again for as long as it rings. Until now it was the phone's own alarm signal, at half that strength. Where the pattern can't be played, that signal is still used. On silent the phone refuses the stronger pattern, and ClockCtrl only vibrates (with that signal) when it is in the phone's list of apps that may; without it there is only the sound. This adds it and keeps the apps already in the list, once, without sudo: `gsettings set org.sigxcpu.feedbackd allow-important "$(gsettings get org.sigxcpu.feedbackd allow-important | sed "/com.vknxworks.ClockCtrl/b;s/^.*\[\]$/['com.vknxworks.ClockCtrl']/;t;s/]$/, 'com.vknxworks.ClockCtrl']/")"`

When you turn on "Unlock with fingerprint" and leave Settings before you touch the reader, the question for your finger ends; before, it went on, and a later touch still turned it on.

Checked on a PC with the phone's system: the vibration with a stand-in for the phone's feedback service, and the fingerprint with a stand-in reader. Checked on a Fairphone 6, in the log of its feedback service: an alarm after the update from the previous version plays the pattern again and again until Snooze is tapped, and your alarms and PIN are kept; on silent a timer vibrates for as long as it rings when ClockCtrl is in the list, and not at all when it isn't. Not tried: nobody has felt the difference yet, and the phone's motion sensor couldn't measure one; a real finger, a screen reader.

## v1.0.21 (2026-12-26)

A ringing alarm can always be stopped. In very large text, a long word in the alarm's name made the page wider than the screen, so that "Dismiss" could lie outside it (seen at twice the text size). In large text the page with the sum fits: "OK", "Back" and "Snooze" were below the edge. With the phone on its side, the ringing page, the sum and the sunrise stand in columns, so nothing has to be scrolled to.

A tap on an alarm at the moment the list was refreshed could do nothing; the list waits for your finger now. With a keyboard, the stopwatch no longer loses its place when you start, lap or pause.

When a fingerprint is added to or removed from your phone, fingerprint unlock turns off, and the lock page says so.

After this update, ClockCtrl asks for your PIN once if you unlock with a fingerprint.

The fingerprint reader is given back when you leave ClockCtrl, and the question comes back by itself when you return. The page that asks for your PIN in Settings has a back button now, and when the lock comes on while your PIN is being checked, it stays on.

Changing the PIN: when the app locked between your current and your new PIN and was opened with a fingerprint, it went on without asking for the current one. It starts again there now.

A CSV file or a backup that can't be saved is said and leaves the older file as it was. A screen reader now says the name of the delete key on the PIN page, and the dots of a long PIN fit the screen in large text.

Checked on a PC with the phone's system: the ringing page, the sum and what follows a wrong answer at 1x, 1.5x and 2x text in German, French and Dutch, upright and on its side, with a 60-character alarm name; the phone turned while it rings and while a sum is half typed; an alarm ringing over the settings and over an open question; an alarm's switch pressed for 10 seconds over a refresh. Checked on a Fairphone 6: the update from 1.0.20 with a PIN and a fingerprint, and an alarm over the lock with sound playing, once with Snooze and once with Dismiss. The fingerprint reader was a stand-in. Not tried: a real finger, waking the phone from sleep with this version, and vibration.

## v1.0.20 (2026-12-26)

**Fixed:** When the phone's sound service gets stuck in the middle of an alarm, ClockCtrl now notices it, tries another sound output and vibrates. This was only checked by an automatic test. ClockCtrl also says so when an alarm, a timer or a setting can't be saved, for example because the phone's storage is full: a line on the Alarms and Timer pages stays until it is saved, and tapping it tries again. Turning on fingerprint unlock asks for your PIN first. Tried on a Fairphone 6 with made-up alarms: an alarm that couldn't be saved and was saved with a tap afterwards, the update from 1.0.19 with a PIN, and the default alarm sound and a very short sound file with the phone's real sound service. Both sounds played for about 10 seconds, quietly, without a gap in the measurements; nobody listened to them. No vibration was felt or judged by anyone. The fingerprint part was tried with a stand-in reader, not with a real finger.

## v1.0.19 (2026-12-25)

**New:** ClockCtrl vibrates shortly when you tap a PIN key, turn a switch on or off or go to another tab, and a little stronger for a wrong PIN. It follows the phone's own feedback setting (full, quiet or silent) and makes no sound.
**Fixed:** when the phone's sound service doesn't answer after an alarm, the speaker's old volume is no longer forgotten. ClockCtrl tries for about five minutes to put it back.
**Fixed:** a damaged number in the saved alarms could stop ClockCtrl from giving new alarms a number.
The vibrations ran on a Fairphone 6, each for the time the phone's default theme gives it: 7 ms for a key, a tab or a switch turned on, 12 ms for a switch turned off, 25 ms for a wrong PIN. Whether they're strong enough to feel hasn't been judged by hand yet. Putting the volume back later was tested with a made-up speaker, not on the phone.

## v1.0.18 (2026-12-25)

Fixed: until now alarms and timers never vibrated, because the phone's vibration service refused the request. Seen on a Fairphone 6: a timer now sets off a real vibration.
Fixed: when the phone's sound service hung, nothing appeared at all for a timer that ended. The page and the vibration now come first and don't wait for the sound. When no sound can be played within about 3 seconds, another sound output is tried and the phone vibrates, also with vibration switched off for that alarm. Snooze, Dismiss and Stop answer at once. Seen with stand-ins for a sound service that never answers and for the vibration service.
Fixed: a damaged file with alarms and timers, or a damaged app lock file, is no longer treated as empty. It's kept next to the new one, and ClockCtrl tells you once. When it isn't clear whether the app lock is on, ClockCtrl waits for the phone's keyring instead of opening.
Changed: the keys on the PIN page stay in place when a message above them gets longer.
Not tried: real alarm sound with this version, and the volume being raised for an alarm and put back afterwards.

## v1.0.17 (2026-12-24)

**Fixed:** the app lock now covers everything of ClockCtrl, open dialogs included. After unlocking, what was open and typed is still there. A ringing alarm or timer still shows over the lock, and you can snooze or stop it there.
Fixed: opening a menu no longer counts as leaving the app, so it doesn't lock ClockCtrl.

## v1.0.16 (2026-12-24)

**Fixed:** If your phone's keyring doesn't answer, ClockCtrl says that your PIN couldn't be checked, and turning off the app lock or "Forgot PIN?" then leaves the lock on until it answers. After wrong PINs, a wait that is over no longer starts again when you open ClockCtrl again.

## v1.0.15 (2026-12-23)

Fixed: "Skip this alarm" on a notification that was still there from before, or tapped twice, could skip the next day's alarm. The button now only skips the ring the notification was shown for.

## v1.0.14 (2026-12-23)

With seconds shown, the clock page uses about a tenth of the processor time it did: the ring now moves once a second, together with the seconds.

## v1.0.13 (2026-12-23)

The app lock's settings now say correctly that your phone checks the fingerprint.

## v1.0.12 (2026-12-23)

Fixed at large text: the timer's and stopwatch's buttons made the pages wider than the screen in German, the time ran over the clock's ring, and long messages were cut off.

## v1.0.11 (2026-12-22)

**New:** A quiet notice some time before an alarm rings (2 hours by default; 30 minutes, 1 hour or off in Settings), with a button to skip that ring. It never wakes the phone.

## v1.0.10 (2026-12-22)

Tapping the tab you are already on scrolls its page back to the top.

## v1.0.9 (2026-12-21)

Battery: ClockCtrl no longer keeps redrawing the clock, timers or stopwatch while it is behind another app, and the Timer tab is quiet when no timer runs (alarms and timers still ring on time). Messages now sit above the tab bar and show their whole text.

## v1.0.8 (2026-12-16)

The app lock is harder to get around: the PIN is also tied to a secret in the phone's keyring, the lock stays on when its settings file is removed, the app locks when the phone's screen locks, and Forgot PIN asks for the phone's password first. PINs of 10 to 12 digits fit on the lock screen.

## v1.0.7 (2026-12-16)

Final review on a real phone: layout and text fixes (labels no longer cut off, in all four languages), lower idle CPU use where found, and screenshots for GNOME Software. Details in the commits.

## v1.0.6 (2026-12-15)

The floating tab bar sits lower: 12 px above the bottom edge instead of higher up, with lists, mini player, buttons and toasts moved along.

## v1.0.5 (2026-12-15)

Fixes from a security review and testing on a real phone: the app lock checks one PIN at a time (also for Enter on a keyboard), plus app-specific fixes listed in the commits.

## v1.0.4 (2026-12-15)

Works when installed from the Ctrl apk repository (in /usr) as well as with install.sh.

## v1.0.3 (2026-12-15)

Full review: memory leaks fixed, lower idle battery use, smoother scrolling with the Android blur, text grows with the system text size, no keyboard popping up on page open, a "Run in the background" switch where the app can run in the background, translations and dates in your language, and many smaller look and stability fixes.

## v1.0.2 (2026-12-14)

Screens line up with the Android app: content and top bars 20 px from both edges, no doubled top bar padding.

## v1.0.1 (2026-12-14)

The Ctrl Tonal look of the Android app: colours from one tone (colour from the system accent by default), floating tab bar, Pulse ring around the time, new cards and top bars, golden glow on the 10.00 s easter egg, new app icon, system fonts.

## v1.0.0 (2026-12-14)

First release.
