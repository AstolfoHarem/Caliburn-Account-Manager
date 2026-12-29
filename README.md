# Caliburn Account Manager

A Windows app for running several Roblox accounts, written in Rust.

![Accounts](Images/Accounts.png)

![Saved private servers](Images/PrivateServers.png)

## Download

<!-- sDOWNLOAD -->
[![Installer](https://img.shields.io/badge/Download-installer-ff6fa5?style=for-the-badge)](https://github.com/AstolfoHarem/Caliburn-Account-Manager/releases/download/v5.1.4/Caliburn-Account-Manager-Setup.exe) [![Zip](https://img.shields.io/badge/Download-zip-2b202c?style=for-the-badge)](https://github.com/AstolfoHarem/Caliburn-Account-Manager/releases/download/v5.1.4/Caliburn-Account-Manager.zip)
<!-- eDOWNLOAD -->

- **Installer**: pick a folder and it adds the shortcuts. It needs no administrator. To remove it, use **Uninstall** in the start menu, in the folder of the app or in Settings > About, or the Windows settings under Apps. Your accounts stay unless you choose to delete them.
- **Zip**: extract it into its own folder and start `Caliburn Account Manager.exe`. Nothing is installed.

Windows 10 or 11, 64-bit. Logging in with the built-in browser needs the [WebView2 runtime](https://developer.microsoft.com/microsoft-edge/webview2/), which Windows 11 already has.

The files are not signed, so Windows can show "Windows protected your PC". Click **More info**, then **Run anyway**.

**Coming from another manager, or from the zip to the installer?** Add account > Another manager copies accounts, favorites and recent games from its folder. The old folder is only read.

## New in 5.1

- Ctrl+K searches everything: accounts, actions, pages, single settings and saved games
- Settings > AFK: Anti-AFK and Auto Rejoin
- Settings > Performance: mute, efficiency mode, auto minimize, auto arrange and window opacity
- Auto Rejoin is picked per account. It is off until you pick accounts
- Manage groups: create, rename and delete groups
- Colored tags for accounts
- History of games, disconnects and rejoins for each account
- Friends: who is online, join them, accept or decline requests
- Compare items of several accounts: limiteds, accessories, gear, game passes and more
- Backup file with a password, for another PC or for later
- Hide the app from screenshots, streams and recordings
- Languages: English, Español, Português (Brasil), Français, Deutsch, Русский, Bahasa Indonesia
- Updates are signed. The app refuses one that is not
- A single account starts without the delay
- 5.1.1: Uninstall in the start menu, in the folder of the app and in Settings > About
- 5.1.2: Auto Minimize and Random server are set for each account
- 5.1.2: Auto Rejoin can try without a limit
- 5.1.2: Relaunch and Server sync each have their own list of accounts
- 5.1.2: Auto Relaunch leaves accounts closed that you closed in the app
- 5.1.3: Grid, Auto Arrange and Auto Minimize make the windows small
- 5.1.3: Discord screenshots work for minimized windows too
- 5.1.3: Auto Minimize, Auto Arrange and Window opacity are together in Settings > Performance
- 5.1.3: The window stays in view when the screens change
- 5.1.4: Logins and closed forms leave nothing behind in memory

## New in 5

- Written in Rust. No .NET and no web view for the interface
- Instances: every open Roblox window with its game, time, CPU and memory. Show, minimize, close, or arrange all of them as small boxes in a grid
- Anti-AFK, only while nobody uses the keyboard or mouse
- Rejoin after a disconnect or kick
- Mute windows, efficiency mode and a CPU limit for each account
- Messages and screenshots through your own Discord webhook
- The account name in the window title
- Choose who can add your accounts to private servers
- Undo after removing accounts
- The frame rate limit works again

Anti-AFK, rejoining, performance and Discord are off until you turn them on in Account control or in the settings.

## Also in it

- Two themes, animations, sounds and a loading screen
- Pick the browser for logging in: built-in, Edge, Firefox, Opera, Chrome and others that are installed, Chromium or CefSharp
- Private servers can be saved and named. Each one shows Active, Inactive, Invalid or Duplicate
- Close one account's Roblox, or all of them, also the ones without a window
- Game storage: slots with pictures and notes for each account and game, with item search
- Join by place, Job ID, private server or player. Shuffle, server list with regions, game search
- Groups, tags, drag and drop, aliases, descriptions, favorites, bulk actions
- Server Sync, Persistence Follow, relaunch, window limit, watcher
- Avatars and outfits, friends, blocking, privacy, password, email and display name
- Quick Log In, cookie and User:Pass import, proxies, extensions, NopeCHA
- Session check, account status, profile pictures and a small window

## Multi Roblox

Roblox allows one window by holding a lock. The app takes that lock first and keeps it. If a game was already open, the app says so and turns Multi Roblox on when that game is closed. It is on by default.

Roblox changes how this works from time to time, so an update of Roblox can break it.

## Privacy

Cookies and passwords stay on your PC, encrypted by Windows or by your own password. The interface never receives them. There is no telemetry. [PRIVACY.md](PRIVACY.md) lists every file and address.

Never share `AccountData.json`.

## Source

- [Caliburn Ouroboros](Caliburn%20Ouroboros): the app, in Rust. Its [README](Caliburn%20Ouroboros/README.md) says how to build it
- `Caliburn Account Manager` and `Tests`: the older .NET version

## License

GNU GPL v3.0, see [LICENSE](LICENSE). Contains code from Roblox Account Manager, Copyright © ic3 2023, changed in 2026. The fonts and CefSharp have their own licenses, which come with the app.

The character shown is Astolfo from Fate, which belongs to TYPE-MOON. This is a fan project. It is not connected to TYPE-MOON or Roblox Corporation.
