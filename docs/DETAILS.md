# Horizon dsOverlay: detailed guide

*[Leer en español](DETALLES.md)*

How each part works inside, every option and the debug variables. To get started, see the [README](../README.en.md).

A single executable (Rust + egui) that adds features to Discord **without touching the client**:
it does not inject code, it is not a self-bot and it does not use your token. Those three things
break the ToS and can cost you your account.

- **Overlay**: a transparent layer stuck to the Discord window that lets clicks through.
  It sits right above Discord in the window order, so it shows even when Discord does not have
  focus, and if you put another window in front of Discord it also goes in front of the overlay.
- **Control panel**: a separate window with every option. *Home* shows your profile
  (the one of the account you are signed in with in Discord, found by the name in its bottom-left
  panel; with several accounts it does not trust the most recent cache, and with the account button
  above the profile you can pick by hand which one to show or leave it on «Automatic»)
  the way Discord draws it (banner, avatar with decoration, profile effect, styled name,
  server tag, badges, bio with its emojis and nameplate) and your account data: friends and
  servers with their limit (1000 friends; 100 servers, 200 with Nitro), requests, blocked users,
  Nitro and boosts since when, creation date, collection, connections and whether you have
  two-step verification. The profile effect plays once when you open *Home*, with all its layers
  at the same time (Discord loops the background and brings the others in on some later loop:
  here they all come together on the first one), and then the card stays clean. Six badges are
  shown and «+N» shows the rest. The name keeps its Discord style: the font (Discord uses free
  fonts under another name, such as Playpen Sans for «Monkey Bars»; the TTF is downloaded once
  from Google Fonts and kept in `fonts\`; the three that are not free use the normal font) and
  the effect (plain, gradient, neon, comic, emboss, glow, prism or jelly). Emojis in the name and
  bio are drawn with Twemoji, the artwork Discord uses. Everything comes from Discord's local
  cache; email and phone are never read.
- **System tray**: left click opens the panel.
- **Your Discord application** (optional): Rich Presence, voice with role colours and commands in any DM.
- **Simulated game**: Discord shows «Playing …» with the game you pick by its ID (or by searching its name in the list of games Discord detects). Two modes: *Profile only* (Rich Presence with the game's ID; it shows on your profile but does not count as played) and *Really detected* (Horizon starts a copy of itself with the game's executable name, in `games\<id>\…`, with a 1 px window off the screen, because Discord only detects games that have a window; it counts for the streak and the time played). The copy closes by itself when Horizon closes, even if Horizon is killed. The list (13 MB) is downloaded once and kept, trimmed, in `games2.json` for a week. Using it for Discord quests breaks Discord's rules.
- **Languages**: Spanish, English, Portuguese, French, German, Italian, Japanese, Simplified Chinese, Korean and Russian. Chinese loads Windows' Microsoft YaHei font only when it is the active language. By default it follows the Windows language; change it in *Settings → Language* and it applies at once.

## Usage

```
target\release\HorizonDsOverlay.exe
```

| Shortcut | Action |
|---|---|
| `Ctrl+Shift+P` | Open the panel |
| `Ctrl+K` (in the panel) | Search a setting: arrows to move, Enter to go, Esc to close |
| `Ctrl+Shift+O` | Place the overlay widgets (and leave) |
| `Ctrl+Shift+H` | Hide or show the overlay |
| `Alt` over a name | User card |
| `Alt` over a message | Translate, copy text and see the data |
| `Esc` | Close an overlay popup |

Closing the panel does not close the app, which stays in the tray. To quit: tray → *Quit*, or *Settings → Quit*.

The panel has its own title bar: the logo and the open section on the left, it drags from any
empty spot (double click: maximise) and it has minimise, maximise and close. It resizes from
the edges and keeps Windows 11's rounded corners and shadow.

**Notifications.** They show at the top, over Discord, even when Discord does not have focus
(for example, when it is on the other screen). Only if the window you are using covers at least
half of Discord, or Discord is minimised, does the notification show in a strip at the top of the
main screen; before, that happened whenever Discord did not have focus and, while the
notification lasted, everything drawn over Discord disappeared.

## First steps: the Discord application

The **Discord application** tab is a five-step wizard that checks each value with Discord as
soon as you paste it:

1. Create the application in the Developer Portal (direct button).
2. Paste the **Application ID**: it is checked and your application's name appears.
3. Paste the **Client Secret** (validated and stored encrypted with DPAPI) and add `http://localhost` in OAuth2 → Redirects.
4. **Authorise voice** in the window Discord opens.
5. Optional: paste the **bot token** for the commands. It is validated, and if the application
   does not have *User Install* turned on, it is turned on for you.

With steps 1 and 2 Rich Presence already works; with 1 to 4, voice with role colours; with 5, the commands.

## Vencord-like features, over Discord

The native **Discord 2.0** client exposes its interface to the **Windows accessibility API**
(UI Automation, the same one screen readers use). Horizon reads it and draws on top.
Everything is turned on and tuned in the **Plugins** tab, which has a search box (it also finds
the Vencord plugin name) and a filter for enabled and disabled.

| Vencord plugin | In Horizon |
|---|---|
| RoleColorEverywhere | Names in the sidebar's voice channels in their role colour, even when you are not inside. It is Discord's own name recoloured pixel by pixel: it keeps its font, name styles, special letters and emojis. The name of whoever is speaking (white, bold) is recoloured whole: the coloured edges of Windows' antialiasing are no longer mistaken for an emoji |
| MessageLogger | «Message deleted» in the gap where the message was and «see original» on edited ones; a click opens the details (the text with its links and, below, the previews of those links, images and GIFs, as in Discord), with *Delete from the log* (asks for confirmation). In the panel's *Log* tab you delete single entries or the ones you tick, also with confirmation. They are only deleted from Horizon: Discord does not change |
| ShowHiddenChannels | A «Hidden channels» row above the channel list of the open server, with how many there are and, if anyone is in a voice one, how many people. A click unfolds the channels by category, with their topic and who is in the voice ones, as in Discord (avatar, role colour, mic and audio); a click on someone opens their profile in Discord. With many channels, the list has a thin scroll bar always visible on the right edge of the box |
| (own) Voice when hovering a server | When you hover a server in the bar, a small card with the faces of who is in voice (speaker) and, separately, of who is in hidden voice channels (padlock); six faces and «+N» if there are more. It shows under Discord's tooltip. It asks the local RPC about up to 30 voice channels of that server, so it needs voice connected. On by default |
| (own) Channel register | In *Hidden channels → Channel register*. Horizon keeps the name, category, topic and type of every channel that reaches your client, hidden ones included, and whether you ever had access. If Discord stops sending the name of a hidden channel (it arrives as `__hidden__` or `___hidden___`, depending on the version), the hidden channels row and the panel show the remembered one, marked as such. The register shows channels that no longer reach your client (deleted or no access) and renamed ones, with their previous names and the dates. With several accounts, only the cache Discord wrote most recently changes what is already registered: an account you do not use has outdated names. It updates when Horizon opens and, if the cache changes, every 2 minutes (measured: ~350 ms with 17,000 channels, in the background) |
| AlwaysAnimate | Avatars, profile decorations and server icons animated all the time, not only on hover. Chosen separately: yours, everyone else's and server icons. Also in the call view (each person's tile and what is being shared), with a plain or gradient background |
| CallTimer | Time you have been in the call, in the voice widget |
| VcNarrator | A Windows voice says who joins, leaves or mutes in your channel; phrases, volume and speed configurable |
| VolumeBooster | Raise anyone in your voice channel up to 1000%, from Plugins or by right-clicking that person in Discord (a Horizon card appears next to the menu). Up to 200% it uses Discord's own per-person volume (RPC, needs the `rpc.voice.write` permission, which Discord asks for once); above that Horizon captures Discord's audio and plays it again, louder, through the default output, so use headphones. Turning it off or leaving the channel gives everyone back their Discord volume |
| (own, in Appearance) Channel transitions | When you switch channel or server, a short animation over the chat area (prism, blinds, curtain, flash or fade) and a card with the server and channel. Style, duration, intensity and colour configurable; respects Windows animations |
| (own) Appearance | Its own tab: colour themes (Horizon, Aurora, Sakura, Amber, Violet or two colours of your own) for the panel and everything drawn on top; window frame (line, glow or moving, with smoothed edges) with the radius you want and choosing which corners are rounded (for example only the bottom ones, for a screen with those corners rounded); diamond ripple on click; voice names in a gradient; colour veil over Discord |
| (own, in Appearance) While typing and sending | Effects in Discord's message box. While typing, at the text cursor with each key: sparks, a rising diamond or a light trail under the last thing typed. On send: a diamond that shoots towards the chat (take-off), a burst of diamonds and sparks or a reflection that sweeps across the box. Also, a border on the message box while it has focus (line, glow or moving). Theme gradient, your own or a plain colour, and size. Preview with «Try». The effects fit the box Discord draws: the text area and the buttons on its row (attach, gift, GIF, stickers, emojis). Windows accessibility tells which box has focus, how many letters it has and where the typed text ends: Discord does not give that position through accessibility, so it is looked for in the image of its window (Windows Graphics Capture, only Discord, only while the box has focus and without saving anything: the last line with letters and, in it, the rightmost point). It looks every 30 ms, only with Discord in front and some effect on. From the keyboard it only checks whether Enter is pressed, to tell «sent» from «deleted». The text is not saved: only its length. No effects if Windows has animations turned off |
| (own, in Appearance) Ambience and mouse | Snow (flakes that fall and sway, the near ones bigger) or stars (tiny diamonds that twinkle and rise slowly) over Discord, in the amount you want; and a trail behind the mouse inside Discord (diamonds or comet), in the theme colours. Preview in the panel. The ambience is drawn ~30 times per second only with Discord in view; none of this shows with Windows animations off |
| (own, in Appearance) Cursor in Discord | Off by default. A downloaded cursor (`.cur` or `.ani`, animated ones included) for the normal arrow, the hand on links and buttons and the text bar, with a preview. Windows does not let you change the cursor of a single window of another program: the system one is changed only while the mouse is over Discord and, when it leaves, your Windows cursor scheme is loaded again as it was. Discord is not touched. The chosen file is copied to the data folder (`cursors`); if Horizon closes suddenly with the cursor changed, it is restored when Horizon opens again |
| (own, its own page) Island | Off by default. A piece at the top or bottom of Discord, like a Mac notch, with a live preview on its page. **Style:** Mac shape (stuck to the edge with the outer corners curved), pill, card or split (the icon in a separate bubble); black fill, darkened theme, a colour or a gradient, with opacity (text turns dark only with light fills); line, glow or moving border in the theme colours, your own or a plain one; size from 80 to 140 %. **Position:** top or bottom, left, centre or right, with offset, distance from the edge and the icon on either side. **Icon:** Horizon logo, diamond, your own image (PNG, GIF or APNG, animated ones too) or none. **Collapsed:** two slots chosen from server or conversation (from the window title), time, date, music, CPU and RAM, timer or unread notifications (the number Discord puts in its title); a slot with nothing to show disappears. In a call it can swap the icon for bars that move only when someone speaks, and the side for the call time; with music playing, the centre for the song and the icon for its cover. **Open** (when you rest the mouse on it for a moment): time and date, channel, unread notifications, who is in your call and who is speaking, music (cover, progress and previous, pause and next buttons), CPU and RAM, and the timer, each part optional. **Notifications:** they can show inside the island instead of in the stack at the top. Music is read from Windows media controls (the same ones that show next to the volume) and only while the island shows it; the buttons use those same controls. The island only takes clicks while it is open with the music buttons. Without Windows animations it changes size without a transition and the border stays still |
| (own, in Appearance) Horizon badge | Your text (by default «Horizon») with the logo in Discord's title bar, next to the arrows, so you always see the overlay is active. By default in a gradient of the theme colours; also your own gradient (with Swap) or a plain colour, bold or not, with or without logo, and the gradient can move slowly. A click opens the panel. It can be turned off |
| (own, in Appearance) Home button icon | Replaces the Discord logo at the top left with Horizon's (default) or with an image of yours (PNG, GIF or APNG, animated if it is), with the same superellipse Discord uses so its corners do not peek out. The button keeps working; Discord's red notification number is drawn again on top. It can be turned off. Separately, a *rim* around the button (with your icon or Discord's) in the frame styles: line, glow or moving (the colours go round every 4 s; still if Windows has animations off), in the theme gradient, your own or a plain colour, and with the thickness you want |
| FriendsSince, MemberSince, ShowMeYourName, MutualServers | Card with `Alt` over a name: @username, account created, in the server since, friends since, coloured roles, mutual servers and logged deletions |
| Translate, ViewRaw, CopyText | Bar with `Alt` over a message: Translate, Copy text and Data (JSON from the cache). In the translation you can choose another language for that message (Spanish, English, Portuguese, French, German, Italian, Dutch, Polish, Turkish, Russian, Japanese, Korean, Chinese and Arabic) without changing the one in Settings |
| RelationshipNotifier | Notifications and the *Friends* tab: friendships, requests, blocks, servers, groups and name changes |

The overlay only captures the mouse when the cursor is over one of its marks, and when you
click it gives focus back to the window that had it.

**Speed** (*Overlay and widgets*). Each read of the tree takes about 40 ms. Horizon watches the
title of the Discord window every 16 ms and the clicks inside it: as soon as you switch channel
or click, it reads at once and keeps reading in a burst for almost a second. Outside that it
waits longer the less you use Discord:

| Mode | Burst | Using Discord | Idle | Discord behind |
|---|---|---|---|---|
| Fast | 16 ms | 40 ms | 200 ms | 500 ms |
| Balanced | 60 ms | 110 ms | 350 ms | 800 ms |
| Saver | 180 ms | 300 ms | 700 ms | 1.3 s |

**Ultra-fast tracking** (on by default). While you scroll a list, Discord only updates the
position of its elements in the accessibility tree every ~150 ms: asking more often gave no new
positions, and photos and marks moved down in jerks. That is why Horizon looks at the Discord
window's own image with Windows Graphics Capture (only that window, without the overlay; without
the yellow capture border on Windows 11). On every frame Discord draws, it compares three 40 px
vertical strips of each scrolling list (chat, channels, members, DMs, servers) with those of a
reference frame and works out how many pixels the content has moved; everything in that list
moves exactly that much. Measured: ~1.2 ms per frame with several lists. Comparing with a fixed
reference, and not with the previous frame, keeps errors from adding up over a long scroll. A
change that is not a scroll (another channel, a highlighted row, a GIF inside the chat) is not
taken for one.

Interface reads made while a list is moving bring late positions: for that list the previous
ones are kept (they already move with the image) until it has been still for 250 ms, and then a
new read is requested. Rows that come into view during the scroll show what Discord draws and
get their animated photo when it stops. The images are read and thrown away: they are not saved
anywhere. If Windows does not allow capturing the window, Horizon goes back to the previous
method: with Discord in front it asks every 1-2 ms for the position of up to four already-read
elements of each list (~0.2 ms per query).

**What floats on top.** Discord's profiles, menus, tooltips and autocomplete lists (their
`dialog`, `menu`, `tooltip`, `listbox` roles in accessibility) cover the overlay: an avatar,
name or mark that crosses them is not drawn. Your account panel (bottom left) floats over the
channel or DM list: whatever is drawn in those lists is cut where it starts. Animated photos are
only placed in the lists (members, DMs) and in the chat; outside them there are named images
that are not avatars (an emoji in a status, for example) and they are left alone.

**People in hidden voice channels.** Discord does not keep in its cache who is in voice, so
Horizon asks the local RPC (`GET_CHANNEL`, every 8 s and only for the hidden voice channels of
the server you have open). It needs voice authorised (step 4). If Discord does not answer for a
channel, the list says so instead of showing a zero.

**Names of hidden channels.** Discord no longer sends them: in your cache they arrive as
`__hidden__` (and hidden categories too). Horizon shows them by type («Hidden voice channel»,
«Hidden text channel»…) in italics, in the order Discord gives them.

**Always animate: how and limits.** Only what is already animated in Discord is animated (GIF
avatars, APNG decorations). The decoration is drawn over the avatar, with a gap so Discord's
status still shows. In the member list, the direct messages list, the chat and your panel, with
a plain background, Horizon covers Discord's still avatar and decoration and draws its own; with
a nameplate behind it cannot cover them without erasing it, so it puts the still decoration over
the animated avatar. A row with the mouse over it is left to Discord, which animates it its own
way. When you are speaking in a voice channel, the animated avatar shrinks a little so Discord's
green speaking ring shows around it.

**Role colours: how.** Horizon copies the sidebar as Discord draws it (with `PrintWindow`,
without the overlay on top; ~10 ms, when the names, the row under the cursor or who is speaking
change, and once per second) and changes only the text pixels, channel by channel to respect
ClearType. Each pixel starts from Discord's, so with a gradient theme the background stays its
own. Emojis and icons keep their colours, and whatever comes after the name past a gap (badges)
is not touched. A name that already has its own colour is not recoloured.

Discord draws the name of whoever is speaking in white and bold, and everyone else's in grey.
Horizon keeps both versions of each name and, with voice connected (step 4), draws the right one
at each moment according to the RPC; before, the one from the last capture stayed and, when
speaking, the white edges of the bold showed through. While one of the two versions is missing,
that name is left as Discord draws it and a capture is requested.

## Detection: where the data comes from

The **Detection** tab shows the state of each source and what is notified.

- **Discord's local cache**. Discord 2.0 keeps one SQLite database per account. Horizon looks in
  `%LOCALAPPDATA%` for any Discord folder with `store` (since version 2.0.101652 it is in
  `Discord-PhoenixData\store\<account>\cache.sqlite`; before, in `Discord\phoenix\store`) and
  also in `%ProgramData%\<user>`, where Discord installs itself on some PCs. If an account has
  several copies, it uses the one Discord wrote most recently, and keeps looking if it moves. It opens it read-only and only when Discord writes something
  new (`PRAGMA data_version`).
- **Screen**. Besides knowing where to draw, it confirms deletions: if a message disappears from
  the cache and it is not clear whether it was deleted or the cache was just cleaned, Horizon
  waits a few seconds to see whether it also disappears from the chat (*Confirm with the screen*).
- **Discord's local RPC**. The official connection StreamKit and OBS use, to know who is speaking in your channel.

**Where messages are logged** (*Detection → Messages*): everywhere, only in the servers and DMs
of a list, or in all but those. The list is ticked with checkboxes: servers show with their icon
in the same order and with the same folders as your Discord bar (read from your settings saved in
the cache), and DMs with their avatar, newest first; there is a search box by name. It includes
those of all your accounts. Whatever is left out is not saved, not notified and not marked in the
chat.

**Why there is no network proxy.** To see Discord's traffic you would have to decrypt its TLS by
installing your own root certificate in Windows. That exposes your token and any other encrypted
website to a local program, and for Discord it is indistinguishable from an attack. The cache and
the screen give the same data (messages, friendships, servers) without that risk and without
touching a single packet.

Limitation: as in Vencord, the log only sees the messages your client has loaded (channels you
open and DMs).

## Other features

**Widgets** (turned on separately and placed with `Ctrl+Shift+O`): voice, live log,
notifications, clock, CPU/RAM, status, snippets (a click pastes them into the chat), timer and notes.
*Now playing* shows the Windows song (Spotify, browser…) and, in edit mode, buttons to pause and
skip. *World clock* shows up to 6 Windows time zones, with daylight saving; each one takes the name
you want.

**Menu.** Tabs are grouped (Activity, Customize, Tools, Advanced); hovering one tells you what is
inside. `Ctrl+K` or «Search settings» finds a setting by Spanish or English words and opens its tab
or plugin. Home has eight quick toggles, and the first time a four-step guide shows up that ends by
picking the panel background.

**Panel background** (Appearance): night blue, midnight, graphite or light. Button text switches to
white or black, whichever reads better on the accent, and the accent is darkened on the light
background when it needs to be to stay readable. With «Switch by itself with the time of day», the
panel is light during the day and the chosen background at night (if you pick Light, Night blue is
used at night); both times can be chosen.

**New effects** (Appearance → Ambience and mouse): fireflies and petals, and «Who is speaking, with a
glow», two rings that pulse around the avatar of whoever is speaking in the voice list (needs voice
connected).

**Calls** (own tab): with voice connected, it saves every call of 15 seconds or more: channel,
server, time, length and who was there. It shows the current call, the calls and time of the last 7
days, who you spend the most time with and the history by day. Saved in `calls.jsonl`.

**Statistics** (own tab): counts new messages in the channels Discord loads, from the cache Discord
keeps on your PC. At the top, «Your week»: messages (yours apart), call time and number of calls of
the last 7 days, your busiest day, your favourite hour and who you spent the most time with in calls.
Below, a chart of the last 30 days, «Your year in messages» (one square per day of the last year,
stronger the more messages), the hours you write at and the servers and people with the most
messages. Once a week, shortly after Horizon opens, an alert shows the summary. Saved in
`stats.json`; the delete button asks for a second click.

**Keyword alerts** (plugin): an alert when a new message says one of your words or phrases, as a
whole word and ignoring case and accents. It does not alert for your own messages or ones older than
10 minutes, and it can ignore bots. The last 5 show up in the plugin.

**Messages** (own tab, in two parts):
- *Mentions*: when someone mentions you or replies to one of your messages (and, if you want,
  @everyone and @here) in a channel Discord loads. An alert shows if the message is less than 10
  minutes old, and the menu shows how many are unread. Each one has «Open in Discord». The newest
  300 are kept in `mentions.json`.
- *Search*: searches by words (at the start of a word, ignoring case and accents), by person and by
  channel or server in the messages Discord has in its cache right now, mostly those of channels
  and DMs opened recently. It highlights what it found and shows the 60 newest.

**Focus** (Overlay and widgets): a Pomodoro timer (25 and 5 minutes by default). Start, pause or stop
it in the panel, from the tray icon or on the widget in edit mode. An alert shows when each part
ends, and while you focus the other alerts go quiet if you want.

**Do not disturb** (Overlay and widgets): Horizon's alerts do not show on top of Discord (they stay in
the Detection log) on a schedule, while the front window fills its whole monitor (a game or a video;
Discord does not count), with a full-screen DirectX game or in Windows presentation mode. When it
ends, an alert says how many were muted. It does not change your Discord status.

**Emojis and stickers** (its own tab):
- Pick a server from the list (same order and icons as your bar) and see its emojis and stickers
  in a grid; a click ticks or unticks, with a name filter.
- *Download*: downloads the ticked ones (or all) from Discord's public CDN to
  `Downloads\Horizon emojis\<server>`: PNG, GIF for animated ones and JSON for vector stickers.
  Repeated names are numbered.
- *Copy to another server*: **your bot** (your Developer Portal application) uploads them, never
  your account. The bot has to be in the target server with permission to manage expressions;
  the «Add the bot to a server» button opens the invite asking only for that permission. They
  are uploaded one by one, and if the server runs out of emoji slots the copy stops and says so.
  Stickers are not copied.
- Discord only keeps the emoji list of some servers in its cache. If one shows empty, open that server in Discord and pick it again.

**Utilities**:
- *Tools*: `<t:…>` timestamps, text formatting, calculator and translator.
- *Links*: when you copy a link it removes trackers (`utm_*`, `si=`, `fbclid`, `igsh`) and changes
  the domain so it embeds: X → fixupx, Instagram → ddinstagram, TikTok → tnktok, Reddit → rxddit, Bluesky → bskx.
- *Snippets*, *Saved* and *Reminders*.

## Commands (your application installed on your account)

| Command | What it does |
|---|---|
| `/timestamp` | A date each person sees in their own time zone (`in 2h`, `tomorrow at 18:00`, `24/12 21:00`) |
| `/remind` | Reminder in the overlay and by DM |
| `/poll` | Native Discord poll: question, 2 to 10 options (commas or `|`), duration in hours and multiple choice |
| `/translate` | Translates a text into one of 11 languages; only for you or, with *public*, for everyone |
| `/convert` | Units of length, mass, volume, speed, data, time and temperature, with autocomplete (in *to* only units of the same kind show) |
| `/calc` | Calculator (`+ - * / ^ %`, `sqrt`, `sin`, `log`, `pi`…) |
| `/roll`, `/choose`, `/coin` | Dice (`2d6+3`), random pick and heads or tails |
| `/text` | The text styles from Utilities: spoilers, aLtErNaTiNg, ꜱᴍᴀʟʟ ᴄᴀᴘꜱ, wide, regional, upside down, quote, code |
| `/snippet` | Sends one of your snippets, with autocomplete |
| `/fx` | Fixes a link so it embeds |
| `/userinfo` and *User info* | Name, username, ID, account creation date, avatar and banner |
| `/avatar` and *View avatar* | Avatar and banner at full resolution |
| `/emoji` | The image of a server emoji at 4096 px (GIF if animated) |
| `/color` | Shows a colour |
| `/password` | Password of 8 to 128 characters, without look-alike letters; only you see it and it is not saved |
| *Translate* | Translates a message (right click → Apps) |
| *View raw* | The message text with its Markdown not applied, and the links of its attachments |
| *Fix links* | Replies with the message's links already fixed |
| *Save message* | Saves it in Utilities → Saved |
| *Remind in 1h* | Reminds you of that message in an hour |

Discord allows at most five context menu commands per type: the message ones are full.

Commands only answer while Horizon is open, because the bot runs on your PC.

## Languages

The Spanish text is the key: in the code you write `tr!("Texto")` (or `tr!("Hola {}", nombre)`),
and each language is a table `src/i18n/<code>.txt` with one `key<TAB>translation` line per text.
The bot's commands show in the language of each person's Discord (`name_localizations`).
Dates can be written in any of six languages: «en 2h», «in 2h», «em 2h», «dans 2h», «tra 2h»,
«mañana 18:00», «tomorrow at 18:00», «morgen um 18:00»…

To add or review a language, `HZ_I18N_DUMP=path cargo test dump_keys -- --ignored` writes every
key; `cargo test` fails if a table is missing a text, has an extra one or changes the number of
`{}` holes.

## Data

Everything is saved in `%APPDATA%\Horizon dsOverlay` (if `%APPDATA%\DiscordOverlay` existed, it
is renamed the first time). The Client Secret, the bot token and the voice authorisation are
stored encrypted with DPAPI: only your Windows user can decrypt them. The channel register is
`known_channels.json`, the calls `calls.jsonl`, the statistics `stats.json` and the mentions `mentions.json`. Translations are requested from Google Translate, and only when you use
them. Name style fonts are downloaded from Google Fonts and emojis from Twemoji (jsDelivr): only
the font name or the emoji code, nothing from your account. Update checks read `version.txt`
from the GitHub repository and send nothing of yours.

## Building

```
cargo build --release
cargo test
```

Debug-only variables (debug build; in release they do nothing):

| Variable | Effect |
|---|---|
| `HZ_TAB=n` | Opens the panel on tab n: 0 Home, 1 Messages, 2 Log, 3 Friends, 4 Hidden channels, 5 Calls, 6 Statistics, 7 Plugins, 8 Appearance, 9 Overlay and widgets, 10 Island, 11 Commands, 12 Emojis and stickers, 13 Utilities, 14 Discord application, 15 Rich Presence, 16 Simulated game, 17 Detection, 18 Settings |
| `HZ_EMOJI_SRC=n` | In Emojis and stickers, picks server n of the list |
| `HZ_EMOJI_DL=path` | In Emojis and stickers, downloads the whole chosen server once to that folder |
| `HZ_PLUGIN_OPEN=id` | Opens a plugin's settings (`hidden`, `peek`, `logger`, `animate`, `tools`, `narrator`, `boost`, `words`, `links`) |
| `HZ_NO_GUIDE=1` | Does not show the first-run guide |
| `HZ_PALETTE=text` | Opens the settings search with that text typed |
| `HZ_MSG_SEARCH=text` | Opens Messages → Search with that text typed |
| `HZ_FOCUS_DEMO=1` | Starts focus on launch |

With `HZ_DATA_DIR`, a debug build opens even if another Horizon is already running (to test without closing yours).
| `HZ_NO_PANEL=1` | Does not open the panel |
| `HZ_PANEL_OFFSCREEN=1` | Opens the panel off the screen and without taking focus (for screenshots) |
| `HZ_DATA_DIR=path` | Uses another data folder |
| `HZ_UPDATE_BASE=url` | Reads `version.txt`, `HorizonDsOverlay-Setup.exe` and `HorizonDsOverlay-Portable.exe` from that address (a local `python -m http.server`, for example) instead of GitHub, and lets a debug build replace itself, to test updating without publishing anything |
| `HZ_UPDATE_AUTO=1` | Presses «Update now» by itself as soon as it finds a new version (not in the copy that has just updated) |
| `HZ_FAKE_MARKS=1` | Adds in memory a test deletion and edit among the visible messages |
| `HZ_FAKE_HIDDEN=1` | Makes up two hidden channels (one without a name and a voice one with two people with default avatars) in the open server. With a number (`HZ_FAKE_HIDDEN=40`), that many channels, also in a server that already has some (to see the list with scrolling) |
| `HZ_HIDDEN_OPEN=1` | Unfolds the hidden channel list without clicking |
| `HZ_LOG_POPUP=1` | Opens the first visible «Message deleted» without clicking (`2`: also the confirmation to delete it) |
| `HZ_TRANSLATE_DEMO=text` | Opens the translation popup with that text in the middle of Discord |
| `HZ_COMPOSER_DEMO=1` | Types and sends a fake message in a loop in Discord's message box (or in a made-up one at the bottom if there is none), to see the typing and sending effects |
| `HZ_COMPOSER_LOG=1` | Logs what has focus, how many letters the box has and where the cursor shows (never the text) |
| `HZ_ACCOUNT_LOG=1` | Logs whether the account open in Discord was recognised and whether it is the one with the most recent cache (no names) |
| `HZ_FX_PREVIEW=1` | Repeats the typing and sending effects preview by itself (Appearance) |
| `HZ_TRAIL_DEMO=1` | Draws, in the «Ambience and mouse» preview, the trail of a fake mouse moving in a figure eight |
| `HZ_NOTCH_DEMO=compact\|toast\|open` | Debug only. Shows the island even when it is off, in that state (`toast` adds a test notification), and opens its page's preview in that state, to capture it |
| `HZ_LOG_CONFIRM=1` | In *Log*, opens the confirmation to delete the most recent entry |
| `HZ_PEEK_ROW=n` | Acts as if the cursor were on row n of the server bar |
| `HZ_FAKE_PEEK=1` | Puts test people (Discord default avatars) in the server voice card |
| `HZ_NAV_DEMO=1` | Plays a test channel transition every 5 s |
| `HZ_PROBE_ALL=1` | Asks about the people in up to 12 hidden voice channels of any server |
| `HZ_PROBE_IDS=a,b` | Adds those channels to the previous question |
| `HZ_SCROLL=px` | Scrolls the panel page down that many pixels (to capture lower sections) |
| `HZ_STILL=1` | Debug only: animated avatars, decorations and banners stay on their first frame (sharp screenshots) |
| `HZ_PLUGIN_SEARCH=text` | Types that text in the Plugins search box |
| `HZ_ULTRA_ANY=1` | Accessibility polling works even when Discord is not in front |
| `HZ_SCROLL_LOG=1` | Logs every scroll the image tracking detects, with its cost |
| `HZ_ROLES=1` | Logs how many elements of each ARIA role it sees in Discord |
| `HZ_SETUP_PREVIEW=page` | In the installer (also in release): opens that page (`welcome`, `installed`, `working`, `done`, `failed`, `uninstall`, `uninstalled`, `updated`) off the screen and without taking focus, to capture it. It installs nothing |
| `HZ_SETUP_LANG=code` | Installer language: `en`, `es`, `pt`, `fr`, `de`, `it`, `ja`, `zh`, `ko`, `ru` (English by default; also `--lang`) |
