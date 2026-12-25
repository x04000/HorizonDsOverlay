<p align="center">
  <img src="docs/img/horizon-192.png" width="96" height="96" alt="Horizon logo">
</p>

<h1 align="center">Horizon dsOverlay</h1>

<p align="center">
  <b>More Discord, without touching Discord.</b><br>
  Vencord-style features drawn on top of Discord for Windows, without modifying the client.
</p>

<p align="center">
  <a href="https://github.com/x04000/HorizonDsOverlay/releases/latest"><b>Download</b></a> ·
  <a href="https://x04000.github.io/HorizonDsOverlay/">Website</a> ·
  <a href="README.md">Español</a> ·
  <a href="https://ko-fi.com/x04000">Support on Ko-fi</a>
</p>

<p align="center">
  <img src="docs/img/en/home.png" width="760" alt="Horizon panel, Home tab: your Discord profile drawn as Discord shows it">
</p>

## What it is

Horizon dsOverlay is a Windows program that sits on top of the Discord desktop app and adds
features to it. It reads Discord's interface through the Windows accessibility API (the one
screen readers use) and paints a transparent layer over it. Clicks pass through to Discord
except on what Horizon draws.

**What it does not do**, on purpose, because it goes against Discord's terms and can cost you the account:

- It does not inject code or modify the Discord client.
- It is not a self-bot and never uses your account token.
- It does not modify or drop network traffic.

Your settings stay on your PC (`%APPDATA%\Horizon dsOverlay`) and your bot's secrets are
encrypted with Windows DPAPI.

## Features

### An island on top of Discord

<img src="docs/img/en/island.png" width="520" align="right" alt="Island page with a live preview showing a notice">

A piece at the top or bottom of the window, like a Mac notch, that grows when something happens:

- the music playing in Windows, with cover, progress and buttons;
- your call: who is in it, who is talking and for how long;
- notices, time, date, server and channel;
- Mac, pill, card or split shape, with your colours and your icon.

<br clear="right">

### Vencord-style plugins

<img src="docs/img/en/plugins.png" width="520" align="right" alt="Plugins tab with search">

- **Hidden channels** of the open server, with their topic and who is in the voice ones.
- **Deleted and edited messages**, marked where they were in the chat.
- **Always animate** avatars, profile frames and server icons.
- **Role colours** in the voice channels of the sidebar.
- **Alt** over a name for a user card; over a message to translate or copy it.
- Friend notices, voice narrator, voice on server hover and more.

<br clear="right">

### Appearance

<img src="docs/img/en/appearance.png" width="520" align="right" alt="Appearance tab with the colour themes">

- Panel background: night blue, midnight, graphite or light, and optionally light by day and dark at night by itself.
- Themes: Horizon, Aurora, Sakura, Amber, Violet or two colours of your own.
- Window frame, click ripple and transitions when you change channel.
- Sparks or trails while you type and an effect when you send.
- Snow, stars, fireflies or petals, a mouse trail and your own cursor inside Discord.
- A pulsing glow around whoever is speaking in the voice list.

<br clear="right">

### Your activity

- **Call history**: who you were with in each voice channel, when and for how long, and who you spend the most time with.
- **Statistics**: messages per day over the last 30 days, the hours you write at, and the servers and people with the most messages.
- **Keyword alerts**: an alert when a new message says your name, a game or a topic you care about.
- **Mentions**: an inbox with the times you are mentioned or replied to, with an alert and a button to open the message in Discord.
- **Message search**: search by words, person or channel in what Discord keeps on your PC.
- **Your week and your year**: a weekly summary (messages, calls, your busiest day) and a heatmap of the last year.

It all comes from what Discord already keeps on your PC and it stays on your PC.

### Simulated game

<img src="docs/img/en/game.png" width="520" align="right" alt="Simulated game tab with VALORANT picked">

Pick a game Discord knows, by its ID or by name.

- **Profile only**: shows «Playing» through Rich Presence.
- **Really detected**: opens an empty program named like the game; it counts for streaks and time played.

> [!WARNING]
> Using it for Discord Quests goes against their rules: the risk to your account is yours.

<br clear="right">

### And also

- **Easier menu**: `Ctrl+K` searches any setting, the menu is grouped, Home has quick toggles and a short guide shows up the first time.
- **Focus and do not disturb**: a Pomodoro timer on top of Discord, and Horizon's alerts go quiet while you focus, on a schedule or with a full-screen game.
- **Widgets**: voice, live log, now playing, world clock, focus, clock, CPU and RAM, timer, notes and snippets.
- **Commands in any DM** with your own Discord application: `/timestamp`, `/remind`, `/poll`, `/translate`, `/convert` and more.
- **Emojis and stickers**: download a server's set or copy them to another server with your bot.
- **Clean links**: copied links lose their trackers and switch to a domain that embeds.
- **10 languages**: Spanish, English, Portuguese, French, German, Italian, Japanese, Chinese, Korean and Russian.

Every option, how each part works and its limits are in the [detailed guide](docs/DETAILS.md) (also [in Spanish](docs/DETALLES.md)).

## Install

1. Download `HorizonDsOverlay-Setup.exe` from [Releases](https://github.com/x04000/HorizonDsOverlay/releases/latest).
2. Open it and pick your language at the top right (it starts in English). The installer is not signed, so SmartScreen may warn you: «More info», then «Run anyway».
3. Open Discord and Horizon. `Ctrl+Shift+P` opens the panel; it also lives in the tray, next to the clock.
4. Optional: the wizard on *Home* helps you create your own Discord application, for role colours in voice, Rich Presence and commands.

<p align="center">
  <img src="docs/img/en/setup-welcome.png" width="460" alt="The Horizon installer">
</p>

**Updating**: Horizon checks for a new version when it opens (and every 6 hours) and tells you.
One click on «Update to …» (at the bottom of the sidebar) or «Update now» (*Settings → About*)
does everything: it downloads the new version, checks its SHA-256 fingerprint, closes Horizon,
updates it and opens it again. It works the same for the installed copy (it uses the installer)
and for the portable one (it swaps itself for the new one in the same folder). Your settings are
kept. You can turn the check off in *Settings → About*.

**Uninstalling**: from *Windows Settings → Apps → Horizon dsOverlay*, by opening `uninstall.exe`
in Horizon's folder, or by opening the installer again, which shows an «Uninstall» button when
Horizon is already installed. Your settings are kept unless you tick the box to delete them.

**Requirements**: Windows 10 or 11 and the Discord desktop app.

| Shortcut | Action |
|---|---|
| `Ctrl+Shift+P` | Open the panel |
| `Ctrl+Shift+O` | Place the overlay widgets (and finish) |
| `Ctrl+Shift+H` | Hide or show the overlay |
| `Alt` over a name | User card |
| `Alt` over a message | Translate, copy and view data |

## Build

You need [Rust](https://rustup.rs) with the MSVC toolchain.

```powershell
cargo build --release              # Horizon: target\release\HorizonDsOverlay.exe
cargo test                         # tests (including that no translation is missing)
.\scripts\build-installer.ps1      # installer and portable in dist\
```

The installer (`installer/`) is a separate program with Horizon inside. Without a window:
`HorizonDsOverlay-Setup.exe --silent [--dir path] [--no-desktop]`, and to uninstall
`uninstall.exe --silent [--wipe]`. Other arguments: `--lang es` (language) and
`--update --pid N --dir path` (Horizon uses it to update itself: it waits for that process to
close, installs over it and opens it again).

The website lives in `docs/` and is published with GitHub Pages (main branch, `/docs` folder).

### Publishing a new version

1. Raise the number in `Cargo.toml`, `installer/Cargo.toml`, `assets/app.rc`,
   `installer/setup.rc` and `installer/setup.manifest`.
2. Run `.\scripts\build-installer.ps1`. It leaves `HorizonDsOverlay-Setup.exe` and
   `HorizonDsOverlay-Portable.exe` in `dist\`, and rewrites `version.txt` with the version and
   the SHA-256 fingerprint of both.
3. Create the GitHub Release (tag `vX.Y.Z`, marked as *Latest*) and attach both files with those
   exact names: installed copies download the installer and portable ones the `-Portable.exe`.
4. Then push `version.txt` to the `main` branch. Horizon reads it to show the notice: if you push
   it before the Release, the download would not match the fingerprint and would not install.
   Do not rebuild in between: every build changes the fingerprint.

## Support

Horizon dsOverlay is developed by **x04000**. It is free and will stay free; if it is useful to
you, you can support it on [Ko-fi](https://ko-fi.com/x04000).

## License

[MIT](LICENSE). Unofficial project, not affiliated with or endorsed by Discord Inc.
