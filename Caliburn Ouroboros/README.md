# Caliburn Ouroboros

The source of Caliburn Account Manager since version 5, in Rust. The interface is drawn with [egui](https://github.com/emilk/egui), without a web view.

## New since the .NET version

Everything is under Account control, or in the tools of an account.

- Instances: every open Roblox window with its game, time, CPU and memory. Show, minimize, close, move to the background, send other accounts to its server, arrange all windows in a grid.
- Anti-AFK: one key press shortly before Roblox would kick, only while nobody uses the keyboard or mouse. Or no key press at all: the account is kicked and joins again.
- Rejoin after a disconnect or kick, in the same server when it still has room.
- Performance: mute windows and use efficiency mode for windows you don't look at, a CPU limit for each account, start in the background.
- Discord: messages and screenshots through your own webhook. Nothing is sent without a link.
- The account name in the window title.
- Private servers: change who can add your accounts, for several accounts at once.
- Undo after removing accounts, also with Ctrl+Z.
- The frame rate limit is written to Roblox's own settings, because Roblox ignores the old way.

## Build

Needs [Rust](https://www.rust-lang.org/tools/install) 1.101 or newer and Windows 10 or 11 (64-bit).

```powershell
cargo build --release
```

The app is `target\release\caliburn-ouroboros.exe`. `cargo test` runs the quick checks with made-up accounts. A debug build started with `--demo` opens the app with made-up data.

The installer is the program with a zip of its other files (`LICENSE`, `README.txt`, `Licenses`) behind it. A debug build makes it:

```powershell
cargo run -- --pack target\release\caliburn-ouroboros.exe files.zip Setup.exe
```

- `src/core`: accounts, files, Roblox, launching, Multi Roblox
- `src/browsers`: the browsers for logging in
- `src/ui`: windows, animations, sounds

## License

Contains code from Roblox Account Manager, Copyright © ic3 2023, changed in 2026.

Licensed under the GNU GPL v3.0, see [LICENSE](LICENSE). The fonts have their own licenses: [Outfit](assets/outfit.txt) and [Exo 2](assets/exo-2.txt).

The character shown is Astolfo from Fate, which belongs to TYPE-MOON. This is a fan project. It is not connected to TYPE-MOON or Roblox Corporation.
