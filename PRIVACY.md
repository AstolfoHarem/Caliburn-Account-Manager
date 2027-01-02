# Privacy

## Files on your PC

All of these are next to the exe. If that folder is read-only they are in `%LOCALAPPDATA%\Caliburn Account Manager`.

| File | What is in it |
| --- | --- |
| `AccountData.json` | Accounts, cookies and saved passwords. Encrypted by Windows or by your password |
| `AccountData.json.backup`, `.bak`, `.old` | Older copies of it, encrypted the way the file was at that time |
| `RAMSettings.ini`, `RAMTheme.ini` | Settings, including your NopeCHA key and Discord webhook if you use them |
| `RecentGames.json`, `FavoriteGames.json` | Games and private server links |
| `GameData` | Game storage, its pictures and the play time of the games in it |
| `History.json` | Games, disconnects and rejoins of each account. Can be turned off and cleared in Account control > History |
| `Interface.json`, `LoginChecks.json` | Which account, groups and games were open, the picked play time, and when logins were last checked |
| `CustomClientAppSettings.json` | Your own Roblox settings file, if you use one |
| `BrowserConfig.json`, `proxies.txt`, `extension` | Browser settings you add yourself |
| `Browsers`, `WebView` | Downloaded browsers and the cache of the built-in one |
| `AccountDumps` | Account details, only when you use Dump Details |
| A `.caliburn` file, where you save it | Your backup: accounts, games, history, settings and proxies, encrypted with the password you chose |
| `Add Ons` | Add-ons you installed, such as Caliburn Clipping |
| `Clips.json` | The game and tag of each clip |
| `log.txt`, `log.txt.1` | What the app did, with usernames and place IDs. Cookies, tickets, private server codes and webhook links are left out |

Git ignores all of them. Never share them.

Clips are in `Caliburn Clips` in your Videos folder.

The folder `Themes` only has the pictures and colors of your themes. You can share those.

If you turn encryption off with the `NoEncryption` file, anyone who can read the folder can use your accounts.

## Addresses

- **roblox.com** and its subdomains: everything about accounts, games and joining. Cookies are only ever sent here.
- **rbxcdn.com** and its subdomains: pictures of accounts, games and items, without a cookie.
- **clientsettingscdn.roblox.com**: the current Roblox version, without a cookie.
- **Game servers of Roblox**: a ping, when you look at the servers of a game.
- **api.github.com**, **github.com**: looking for a new version of this app. Can be turned off. Also the download of an add-on you install.
- **ip-api.com**: the region of game servers. It gets the address of the server, over a connection that is not encrypted. You can enter another service.
- **storage.googleapis.com**: Chromium, only if you pick it.
- **api.nuget.org**: CefSharp, only if you pick it.
- **discord.com**: only with your own webhook link. It gets the messages, screenshots and auto clips you turned on.
- **raw.githubusercontent.com**: public lists of free proxies, only when you press Find proxies.
- **api.nopecha.com**: only with your own NopeCHA key. It gets that key and the captcha.

Links such as Discord open in your browser. Proxies from `proxies.txt` are only used when you turn them on. A login through a proxy goes through the PC of whoever runs it. The connection to Roblox stays encrypted. Testing a proxy opens a page of Roblox through it, without a cookie.

There is no telemetry, no remote control and no way for another program to ask this app for cookies.

## Other things it reads or changes

- Roblox logs in `%LOCALAPPDATA%\Roblox\logs`, to see which account is in which game and when it disconnects, also for Roblox opened without this app. They stay on your PC. Games joined without the app are not put into the history, play time, Discord messages or screenshots unless you press Sync.
- `GlobalBasicSettings` of Roblox, if you change the frame rate limit, and `ClientAppSettings.json` in the Roblox folder, if you use your own file.
- With Roblox cleanup, only what you picked: the cache of Roblox (`rbx-storage` and its folder for temporary files), versions of Roblox that are not in use and leftover installer files, logs and crash reports of Roblox, and leftover profiles of login browsers. Accounts, the Roblox login and settings are not touched.
- With Caliburn Clipping, the picture of Roblox and of the games you added, and the sounds you turned on. They are only kept in memory until a clip is saved. The microphone and system audio are off until you turn them on. Nothing leaves your PC unless you turn on Send to webhook.
- The Windows startup entry, if you turn on "Start with Windows".
- With the installer: its shortcuts and the entry in the list of installed apps. Removing the app removes them. Accounts and settings stay in the folder unless you choose to delete them.
