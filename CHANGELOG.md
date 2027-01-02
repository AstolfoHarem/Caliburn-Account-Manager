# Changelog

## 5.5.0

- Settings has a tab Add Ons. Add-ons are separate, signed downloads that you install and uninstall there
- First add-on: Caliburn Clipping. It records the game you play and saves the last 10 seconds to 5 minutes when you press the hotkey
  - Every Roblox window is recorded on its own, and the hotkey saves the one you are in. Each account has a switch
  - Quality up to 1440p and 60 FPS, with game audio, system audio and microphone as separate switches
  - Auto Clipping for kicks, disconnects, server shutdowns, crashes and rejoins. Clips can go to your Discord webhook and be deleted after that
  - Other games can be added too. This part is experimental
- Gallery for your clips, with search, filters by game and tag, renaming, and a player with volume, speed and full screen
- Editor for clips: cut, join, change the speed, add text, make them vertical or square, and set the volume of game, system and microphone separately. Saving replaces the clip or makes a new one
- The installer has a switch for Clipping, and the uninstaller can delete your clips too. They stay unless you choose that
- The app waits until a clip is saved before it closes

## 5.4.4

- New Anti-AFK switch: Press in exclusive full screen. Right before a kick it minimizes your full screen game for a moment, presses the key for your accounts and brings the game back. Off by default
- Pause in full screen is called Pause Anti-AFK in full screen now, and both switches say what they do

## 5.4.3

- Fewer requests to Roblox:
  - The server list pauses while another tab is shown, and stops when the page is left through Ctrl+K
  - Server sync asks once for all accounts, and once more for the main account when it hides its status
  - Names and pictures of games under Recent are asked for once a day instead of after every start
  - Several private servers of one game ask for its details only once
  - The Roblox version is asked for when something needs it, not at every start

## 5.4.2

- Right-click a group in the list to select or deselect everyone in it
- Anti-AFK, Auto Rejoin, Relaunch, Server sync and Performance pick accounts the same way now: show one group, tick everyone shown with the checkbox next to Accounts, or tick them one by one
- Performance: tick accounts right on the page and change them together with Edit selected
- Fixed: Roblox stayed muted after the app was closed
- Fixed: Auto Minimize could not be turned on before an account was picked. It now turns on for everyone, also for accounts you add later

## 5.4.1

- Fixed: the app could freeze in rare cases while Roblox opened without the app was running. Statuses, Anti-AFK and Auto Rejoin then stopped until a restart
- Fixed: a game you joined without the app could get into History, Discord and screenshots when Auto Rejoin had brought it back and the app was restarted
- Following an account and Auto Relaunch no longer touch a Roblox you opened yourself, unless you said Yes
- No also stops an Auto Rejoin that is about to start
- The rows slide smoothly again when the Sync button comes or goes
- The notification no longer leaves memory behind

## 5.4.0

- Roblox opened without the app, for example from the browser, is recognized: its account shows as Running, and you can close it from the app
- A notification asks if your Caliburn settings count for that Roblox. Yes uses the settings of the account, or the general ones if it has none: minimizing, muting, efficiency mode, grid and so on. No only shows the status, and the window is left alone
- You can change the answer later in Account control > Instances
- Games joined without the app are not in History, play time, Discord messages or screenshots
- Sync button next to the star, for accounts with a No: from then on that Roblox counts like one the app started, with History, play time, Discord and screenshots if they are on. It goes away after the click and when that Roblox closes
- Fixed: two Roblox windows opened in the same moment could be mixed up
- Fixed: a file was missing for a moment while it was saved, so a power cut right then could lose the newest changes

## 5.3.1

- Fixed: Send now in Discord also sent screenshots when Screenshots was off
- Fixed: after a crash, the folder of a login browser could stay on the PC. It is deleted at the next start
- Private server codes and webhook links no longer get into the log
- One Roblox window that hangs no longer holds up Auto Rejoin, Anti-AFK and the close timer for the others
- Play time of running games is saved when Windows shuts down
- Without internet, one check every 10 seconds is enough for all waiting accounts, and each one goes back to the server it was in
- The private server setting asks Roblox for a few accounts at a time instead of all at once
- History is faster with many entries, and pictures in Game storage take less memory
- Long Roblox logs no longer hold up the app after a start
- Fewer files are written, and the program is 17 % smaller

## 5.3.0

- Close timer in Account control > Instances, in the menu of an account and with Ctrl+K: closes Roblox after some time or at a time of day, for all or the selected accounts. Turning off the PC afterwards is its own switch and off by default
- A minute before, a notice can stop the timer. Accounts it closed stay closed until you start them again
- Saved game under Join by: each account goes to its own saved game or private server, also when several join at once
- FPS limit for each account, in Window settings and in Account control > Performance. Accounts with a limit start about 2 seconds apart, because Roblox has only one settings file for all windows
- Play time in Game storage: how long an account played each of its saved games today, in 7 days, in 30 days or in total. It counts while the app is open, and recent games from the history are included
- Fixed: a small window could stay large when it was opened at just the wrong moment
- Fixed: lists near the right edge of a window went past it

## 5.2.2

- New theme Minimalistic in Settings > Look: plain light and dark colors without a background picture, and a cat paw as the small figure, white for light and black for dark
- For your own themes: a light `Background` for the light side makes the whole window light, `Plain=Yes` leaves out the dots, stars and glow, and `Chibi` and `Face` can have another picture for the light and the dark side

## 5.2.1

- Three more themes in Settings > Look: Giselle, Juuzou and Makima, each with a light and a dark side. Astolfo is still the one you start with
- An update does not touch a theme you changed. Removing the app also removes the themes that came with it, but not the ones you made or changed
- The background of a theme always fills the window
- Fixed: the edge of the picture at the top could be seen in Settings, Account control and wide windows

## 5.2.0

- Themes in Settings > Look: a theme changes the colors and every picture, from the background to the taskbar icon, with a light and a dark side. The look so far is the theme Astolfo
- Your own themes: + makes a folder for one. Put in a background and a small figure, and the colors come from the pictures or from `theme.ini`
- Own colors work with every theme
- The dark loading screen no longer starts with the light picture

## 5.1.8

- Efficiency mode in background waits until Roblox has its window, so it no longer slows down loading

## 5.1.7

- Menus with an arrow, like Copy, Browser and Tags, open to the side when the mouse is on them
- Remote desktop with the laptop closed or its screen off: Windows draws the window itself then, so it keeps updating
- A click next to a popup closes it

## 5.1.6

- Roblox window size in Settings > Performance: Auto fits the windows to the number of open accounts, Custom takes your own width and height
- Fixed: a window you use is not minimized, made smaller or moved any more. That happens 30 seconds after you leave it
- Fixed: a Roblox in full screen lost its border when it was made small

## 5.1.5

- Roblox cleanup in Settings > General: deletes the Roblox cache, old versions, logs and crash reports, and what login browsers left behind. It shows the sizes first
- Proxy list in Settings > Browser: finds free proxies, tests them and shows type, country, speed and which ones work
- Fixed: the proxy test turned down every proxy, also working ones

## 5.1.4

- Logins and closed forms leave nothing behind in memory

## 5.1.3

- Grid, Auto Arrange and Auto Minimize make the windows small
- Discord screenshots work for minimized windows too
- Auto Minimize, Auto Arrange and Window opacity are together in Settings > Performance
- The window stays in view when the screens change

## 5.1.2

- Auto Minimize and Random server are set for each account
- Auto Rejoin can try without a limit
- Relaunch and Server sync each have their own list of accounts
- Auto Relaunch leaves accounts closed that you closed in the app

## 5.1.1

- Uninstall in the start menu, in the folder of the app and in Settings > About

## 5.1.0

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

## 5.0.0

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
