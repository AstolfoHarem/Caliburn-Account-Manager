<div align="center">

<img src="Caliburn%20Ouroboros/themes/Astolfo/Icon.png" width="120" alt="">

# Caliburn Account Manager

**Run several Roblox accounts on one Windows PC, keep them in game, and see what each one is doing.**

<!-- sDOWNLOAD -->
[![Installer](https://img.shields.io/badge/Download-installer-ff6fa5?style=for-the-badge)](https://github.com/AstolfoHarem/Caliburn-Account-Manager/releases/download/v5.4.4/Caliburn-Account-Manager-Setup.exe) [![Zip](https://img.shields.io/badge/Download-zip-2b202c?style=for-the-badge)](https://github.com/AstolfoHarem/Caliburn-Account-Manager/releases/download/v5.4.4/Caliburn-Account-Manager.zip)
<!-- eDOWNLOAD -->

[![Version](https://img.shields.io/github/v/release/AstolfoHarem/Caliburn-Account-Manager?label=version&color=ff6fa5&labelColor=2b202c)](https://github.com/AstolfoHarem/Caliburn-Account-Manager/releases/latest)
![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-ff6fa5?labelColor=2b202c)
![Rust](https://img.shields.io/badge/written%20in-Rust-ff6fa5?labelColor=2b202c)
[![License](https://img.shields.io/badge/license-GPL%20v3-ff6fa5?labelColor=2b202c)](LICENSE)

[Download](#download) · [Features](#features) · [Screenshots](#screenshots) · [Questions](#questions) · [Privacy](#privacy) · [Build](#build-from-source) · [Changelog](CHANGELOG.md)

![The account list](Images/Accounts.jpg)

</div>

## Main features

| Feature | What it does |
| --- | --- |
| **[Multi Roblox](#multi-roblox-and-launching)** | Open as many accounts at the same time as your PC can handle |
| **[Anti-AFK](#anti-afk)** | Keeps accounts from being kicked after 20 minutes, also in minimized windows |
| **[Auto Rejoin](#auto-rejoin)** | Brings an account back after a disconnect or kick |
| **[Close timer](#close-timer)** | Closes Roblox after some time or at a time of day, and can turn off the PC afterwards |
| **[Window minimizing](#window-minimizing-and-performance)** | Minimizes, shrinks, mutes and slows down the windows you don't look at |
| **[Screenshots and status](#screenshots-and-status-on-discord)** | Sends pictures of every window and what it is doing to your Discord channel |
| **[Game info](#game-info-for-each-account)** | Game, time, CPU and memory of each account, a history, and play time and notes for each game |
| **[Servers](#servers-and-games)** | Private servers with names and a status, server list with regions, game search |
| **[Clipping](#clipping)** | Saves the last seconds of your game with a hotkey. With a gallery, a player and an editor |
| **[Themes](#themes)** | Astolfo, Giselle, Juuzou, Makima, Minimalistic or your own. Changes the colors and every picture |
| **[Roblox cleanup](#roblox-cleanup)** | Deletes the cache, old versions and logs that Roblox leaves on the disk |

## Download

| File | How to use it |
| --- | --- |
| **Installer** | Pick a folder and it adds the shortcuts. No administrator needed |
| **Zip** | Extract it into its own folder and start `Caliburn Account Manager.exe`. Nothing is installed |

Both are at the top of this page and under [Releases](https://github.com/AstolfoHarem/Caliburn-Account-Manager/releases/latest).

- Windows 10 or 11, 64-bit.
- Logging in with the built-in browser needs the [WebView2 runtime](https://developer.microsoft.com/microsoft-edge/webview2/). Windows 11 already has it.
- The files have no Windows certificate, so Windows can show "Windows protected your PC". Click **More info**, then **Run anyway**.

**Coming from another manager?** Add account > Another manager copies accounts, favorites and recent games from its folder. The old folder is only read.

## Features

Anti-AFK, Auto Rejoin, performance and Discord are off until you turn them on. Most of it can be set for each account.

### Multi Roblox and launching

- Several Roblox windows at once. On by default.
- Join by place, Job ID, private server or player, with one account or many.
- Saved game sends each account to its own saved game or private server, all at once.
- Relaunch opens an account again when its Roblox closes. Accounts you close in the app stay closed.
- Server sync keeps accounts in the same server as your main account.
- Close one account's Roblox or all of them, also the ones that hang without a window.

### Roblox opened without the app

- Joined a game in the browser? The account still shows as Running, and you can close it from the app.
- A notification asks if your settings count for it: minimizing, muting, grid and the rest. With No, the window is left alone.
- These games stay out of the history, play time, Discord messages and screenshots, unless you press Sync next to the account.

### Anti-AFK

- Presses one key shortly before Roblox would kick: zoom, jump or walk. Every 17 minutes, or your own interval.
- Waits until nobody uses the keyboard or mouse, and puts your windows back as they were.
- Works for minimized windows too. They are minimized again right after.
- In full screen: pause it, or let it leave an exclusive full screen game for a moment right before a kick.
- Or no key press at all: the account is kicked and joins again by itself.

### Auto Rejoin

- Joins again after a disconnect or a kick, in the same server when it still has room.
- Pick the accounts, the delay and the number of tries, up to no limit.

### Close timer

- Close Roblox in 30 minutes, in 3 hours or at 6:00, for all accounts or the ones you select.
- A minute before, a notice lets you stop it. Closed accounts are not rejoined or relaunched.
- Turning off the PC afterwards is its own switch, off by default.

### Window minimizing and performance

- Auto Minimize for each account, with small windows and Windows efficiency mode.
- Keep minimized, minimize all, or arrange every window as a small box in a grid. Windows you use are left alone.
- Pick the size of the small windows, or let it fit the number of open accounts.
- Start in the background, mute in the background, and a CPU and FPS limit for each account.
- Window opacity, and the account name in the window title.

### Screenshots and status on Discord

- Paste the webhook link of your own channel. Nothing is sent without it.
- A report with the game and time of every account, with or without screenshots, as often as you like.
- Minimized windows are opened for a moment for the picture, then minimized again.
- Messages when an account joins, disconnects, rejoins or could not rejoin.

### Clipping

An add-on. Turn it on in the installer, or later in Settings > Add Ons. Without it nothing is recorded.

- Press the hotkey and the last 10 seconds to 5 minutes of the game you are in are saved as a video. Up to 1440p and 60 FPS.
- Every Roblox window is recorded on its own, so changing between accounts loses nothing. Turn it off for accounts that only farm.
- Game audio, system audio and microphone are separate switches.
- Auto Clipping saves a clip after a kick, disconnect, server shutdown, crash or rejoin, and can send it to your Discord webhook.
- **Gallery**: search, filter by game or tag, rename, and play clips in the app.
- **Editor**: cut and join clips, change speed and volumes, add text, and make them vertical for phones.
- Other games can be added. That part is experimental.
- The graphics chip does the recording. It only runs while a game is open, plus up to 5 minutes after you close it so the hotkey still works.

### Game info for each account

- **Instances**: every open window with its game, time, CPU and memory, and whether it is playing, joining or disconnected.
- **History**: games, disconnects with the reason, and rejoins.
- **Game storage**: slots with pictures and notes for each account and game. Search finds an item across all accounts.
- **Play time**: how long an account played each saved game today, in 7 days, in 30 days or in total.
- **Compare items**: limiteds, accessories, gear, game passes and more, side by side.

### Accounts

- Groups, colored tags, aliases, descriptions, favorites, drag and drop. Removed accounts can be brought back.
- Log in with the built-in browser, Edge, Chrome, Firefox, Opera, Chromium or CefSharp, or with Quick Log In, cookies or User:Pass.
- Avatars and outfits, friends and requests, blocking, privacy, password, email and display name.
- A backup file with a password, for another PC or for later.
- Proxies for the login browser, with a finder that tests free ones.

### Servers and games

- Save private servers with a name. Each one shows Active, Inactive, Invalid or Duplicate.
- Server list with regions, game search, favorites and recent games.

### Roblox cleanup

Settings > General > Roblox cleanup shows how much space each part takes, and you pick what goes: the cache, old versions and installer files, logs and crash reports, and what login browsers left behind. Your accounts, the Roblox login, its settings and the current version stay. The cache can only go while Roblox is closed, and Roblox loads it again when you play.

### Themes

Settings > Look has a list of themes, each with a light and a dark side: **Astolfo**, **Giselle**, **Juuzou**, **Makima** and **Minimalistic**, which has plain colors and no background picture. A theme changes the colors, the background, the banner, the loading screen, the small figure, the picture of accounts without one, and the icon in the taskbar.

To make your own:

1. Press **+** next to the list and give it a name. Its folder opens.
2. Put in `Background.png` and `Chibi.png`. That is enough. The colors come from the pictures.
3. Go back to the app. The theme changes by itself, also when you change a file later.

`theme.ini` in the folder lists the names and sizes of all pictures, also for only the light or the dark side, and the colors you can set yourself. A theme is only this folder, so you can send it to others. They put it into their folder `Themes`.

### The app itself

- Light, dark or your own colors, animations, sounds, and a small window.
- `Ctrl+K` finds every account, action, page and setting.
- English, Español, Português (Brasil), Français, Deutsch, Русский and Bahasa Indonesia.
- Updates are signed. The app refuses one that is not.
- Can be hidden from screenshots, streams and recordings.

## Screenshots

<table>
  <tr>
    <td align="center" width="50%"><img src="Images/Instances.jpg" alt="Instances"><br><b>Instances</b></td>
    <td align="center" width="50%"><img src="Images/AntiAFK.jpg" alt="Anti-AFK"><br><b>Anti-AFK</b></td>
  </tr>
  <tr>
    <td align="center" width="50%"><img src="Images/AutoRejoin.jpg" alt="Auto Rejoin"><br><b>Auto Rejoin</b></td>
    <td align="center" width="50%"><img src="Images/Performance.jpg" alt="Minimizing and performance"><br><b>Minimizing and performance</b></td>
  </tr>
  <tr>
    <td align="center" width="50%"><img src="Images/Gallery.jpg" alt="Clip gallery"><br><b>Clip gallery</b></td>
    <td align="center" width="50%"><img src="Images/Editor.jpg" alt="Clip editor"><br><b>Clip editor</b></td>
  </tr>
  <tr>
    <td align="center" width="50%"><img src="Images/Discord.jpg" alt="Discord reports"><br><b>Discord reports</b></td>
    <td align="center" width="50%"><img src="Images/GameStorage.jpg" alt="Game storage"><br><b>Game storage</b></td>
  </tr>
  <tr>
    <td align="center" width="50%"><img src="Images/History.jpg" alt="History"><br><b>History</b></td>
    <td align="center" width="50%"><img src="Images/PrivateServers.jpg" alt="Private servers"><br><b>Private servers</b></td>
  </tr>
  <tr>
    <td align="center" width="50%"><img src="Images/Cleanup.jpg" alt="Roblox cleanup"><br><b>Roblox cleanup</b></td>
    <td align="center" width="50%"><img src="Images/Search.jpg" alt="Search with Ctrl+K"><br><b>Search with Ctrl+K</b></td>
  </tr>
  <tr>
    <td align="center" colspan="2"><img src="Images/Midnight.jpg" alt="Dark theme"><br><b>Dark theme</b></td>
  </tr>
</table>

The accounts in the pictures are made up.

## Questions

<details>
<summary><b>Windows says it protected my PC</b></summary>

The files have no paid Windows certificate. Click **More info**, then **Run anyway**. Only download the app from this page.

</details>

<details>
<summary><b>Multi Roblox does not work</b></summary>

Roblox allows one window by holding a lock. The app takes that lock first and keeps it. If a game was already open, the app says so and turns Multi Roblox on when that game is closed. Roblox changes how this works from time to time, so an update of Roblox can break it.

</details>

<details>
<summary><b>How do I remove the app?</b></summary>

With the installer: **Uninstall** in the start menu, in the folder of the app or in Settings > About, or the Windows settings under Apps. With the zip: Settings > About, or delete the folder. Your accounts stay unless you choose to delete them.

</details>

<details>
<summary><b>Is it allowed?</b></summary>

The app is not made or approved by Roblox. Use it at your own risk, and follow the rules of the games you play.

</details>

## Privacy

Cookies and passwords stay on your PC, encrypted by Windows or by your own password. There is no telemetry. [PRIVACY.md](PRIVACY.md) lists every file and address.

Never share `AccountData.json`.

## Build from source

Needs [Rust](https://www.rust-lang.org/tools/install) 1.101 or newer and Windows 10 or 11, 64-bit.

```powershell
cd "Caliburn Ouroboros"
cargo build --release
```

The app is `target\release\caliburn-ouroboros.exe`.

| Folder | What is in it |
| --- | --- |
| [`Caliburn Ouroboros`](Caliburn%20Ouroboros) | The app, in Rust. Its [README](Caliburn%20Ouroboros/README.md) says more about the code |
| [`addons/clipping`](Caliburn%20Ouroboros/addons/clipping) in it | The recorder and the editor of Caliburn Clipping |
| `Caliburn Account Manager`, `Tests` | The older .NET version |

## License

GNU GPL v3.0, see [LICENSE](LICENSE). Contains code from Roblox Account Manager, Copyright © ic3 2023, changed in 2026. The fonts and CefSharp have their own licenses, which come with the app.

The characters shown are Astolfo from Fate (TYPE-MOON), Giselle Gewelle from Bleach (Tite Kubo), Juuzou Suzuya from Tokyo Ghoul (Sui Ishida) and Makima from Chainsaw Man (Tatsuki Fujimoto). They belong to their owners. This is a fan project. It is not connected to them or to Roblox Corporation.
