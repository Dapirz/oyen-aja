# Hihu Island privacy

Hihu Island needs no account, and has no ads, no analytics and no tracking. It has no server of its own. What it sends, and only when, is below.

Hihu Island is a fork of Oyenza Studio. A few features still use servers that Oyenza Studio runs (cities for prayer times, add-on downloads); they are named below.

## What leaves your PC

**Lyrics lookups.** When a song plays and **Synced lyrics** is on, Hihu Island asks [LRCLIB](https://lrclib.net), a free public lyrics library, for that song's lyrics. The request carries the song's title, artist, album and length, plus a User-Agent that names Hihu Island and links to this project. LRCLIB is run by other people and has its own terms. Answers are cached on your PC, so a song isn't looked up again every time it plays. To stop lookups, right-click the island or the tray icon and turn off **Synced lyrics**.

**Apple Music lyrics, only if you turn them on.** If you add your Apple Music token (right-click the island, then **Apple Music lyrics › Use token from clipboard**), Hihu Island also asks Apple Music for lyrics the way Apple's web player does: it checks the token, searches Apple Music's catalog for the playing song's artist and title, and downloads that song's lyrics. These requests go to Apple (`music.apple.com` and `amp-api.music.apple.com`) and carry your token; the token goes nowhere else. To stop, choose **Remove token** in the same menu.

**Add-ons, only the ones you switch on.** Switching an add-on on downloads its files from Oyenza Studio's releases on GitHub (`github.com`, served from `release-assets.githubusercontent.com`). Nothing about you goes with the request beyond what any download carries (your IP address and a User-Agent naming Hihu Island). Each file is checked against the size and fingerprint built into the app and refused if it differs. Switching the add-on off deletes its files. While every add-on is off, nothing is downloaded.

**Prayer times' location, only while that add-on is on.** To pick the nearest kab/kota or city, Hihu Island asks Windows where the PC is, through Windows' own location service (Settings › Privacy & security › Location decides whether it may). It asks when the add-on starts and again every few hours. The point is used on your PC to choose the nearest place, then dropped: it isn't saved and is sent nowhere. Kemenag's kab/kota are in the add-on; cities outside Indonesia are looked up online, a small file at a time, from Oyenza Studio's website, `studio.oyenza.com/places/` (hosted by GitHub Pages). Away from Kemenag's places, the app asks for the cities of the 5-degree squares (about 550 km across) around it; typing a place asks for the cities whose names start with the first two letters typed. Those requests carry nothing about you beyond what any page view carries (your IP address and a User-Agent). Only the chosen place is saved, in your settings. Picking a place by hand stops the asking.

**Screen time, only while that add-on is on.** It counts how long each app is in front: when another window comes to the front, Windows says so, and Hihu Island notes which program it belongs to (its name and where it is, for its icon). It stops counting while the PC is locked, its screen is off, or nobody has touched it for 5 minutes. It keeps today and the six days before on your PC and sends nothing anywhere; switching the add-on off deletes them.

**Clipboard history, only while that add-on is on.** It remembers the text you copy, as many copies and for as long as you set in Settings > Clipboard, so you can copy one again from its page. It reads the clipboard only when Windows says something new was copied, skips copies that password managers mark as not to be recorded, and sends nothing anywhere. The history is saved on your PC, sealed so only your Windows account can read it; switching the add-on off deletes it.

**The Glass theme reads the screen behind the island, only while it's on.** To bend what's under the island, Hihu Island copies the part of your screen behind its window whenever something there changes. It doesn't copy while the island is hidden, while a full-screen app is in front, or while the PC is locked. The copy stays in your PC's memory and on its graphics card, and each new copy replaces the last. It is never saved, shown anywhere else or sent anywhere. While Glass is on, Windows leaves Hihu Island out of screenshots, screen recordings and screen sharing. Switch to another theme to stop both.

**Notifications, only once you allow it in Windows.** Windows lets only an app with a package identity read other apps' notifications: a Microsoft Store copy, or a copy you built after `tools\identity.ps1` registered its identity package. Such a copy reads nothing until you allow it when Windows asks; then it reads each new notification as it arrives (the app's name and the text), shows the ones from the apps you picked on the island for a few seconds, and sends nothing anywhere. For the sender's picture on the card (WhatsApp's photo of who wrote), it also reads that one notification from Windows' own notification database on your PC (`wpndatabase.db`, with Windows' own SQLite, read-only), takes only where its picture is, and shows it when it's a file on your PC; a picture on the internet isn't fetched. Nothing from it is kept or sent. With **Hide Windows' pop-ups** on (the Notifications page), Hihu Island turns off Windows' own pop-up (the app's "Show notification banners" in Windows Settings) for each app it shows (with Every app, each app Windows has notification settings for, except alarms and calls), noting what each had in `%APPDATA%\Hihu\banners.json`, and puts each back when it stops showing that app, the option or the add-on goes off, or Hihu Island quits. Take it back in Windows Settings > Privacy & security > Notifications, switch Notifications off in Add-ons, or unregister the identity package.

Nothing else is sent anywhere. Music, volume, Bluetooth battery levels and the calendar are read from Windows on your PC.

## What stays on your PC

| What | Where |
|---|---|
| Settings, tasks, focus count and the Shelf's list of files (the files themselves stay where they are) | `%APPDATA%\Hihu\` |
| Lyrics cache and a log file (the log names songs that were looked up, to help fix problems) | `%LOCALAPPDATA%\Hihu\` |
| Your Apple Music token, if you added one, sealed so only your Windows account on this PC can read it | `%LOCALAPPDATA%\Hihu\` |
| Screen time, while that add-on is on: each app's time in front, per day, for 7 days | `%APPDATA%\Hihu\screentime.json` |
| Backups you export (settings, tasks, calendar events, the Shelf's list), only when you press Export | `Documents\Hihu Island\Backups\` |
| Clipboard history, while that add-on is on (the text you copied, kept as long as you set), sealed the same way | `%LOCALAPPDATA%\Hihu\clipboard.bin` |
| Files of the add-ons you switched on, deleted when you switch the add-on off | `%LOCALAPPDATA%\Hihu\addons\` |
| The Glass theme's copy of the screen behind the island, only while Glass is on | Memory only, never written to disk |
