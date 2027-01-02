# Caliburn Ouroboros

The source of Caliburn Account Manager since version 5, in Rust. The interface is drawn with [egui](https://github.com/emilk/egui), without a web view.

## New since the .NET version

Everything is under Account control or Settings, or in the tools of an account.

- Instances: every open Roblox window with its game, time, CPU and memory. Show, minimize, close, move to the background, send other accounts to its server, arrange all windows in a grid.
- Anti-AFK: one key press shortly before Roblox would kick, only while nobody uses the keyboard or mouse. Or no key press at all: the account is kicked and joins again.
- Rejoin after a disconnect or kick, in the same server when it still has room. Picked per account.
- Performance: mute windows and use efficiency mode for windows you don't look at, a CPU and FPS limit for each account, start in the background. The size of small windows is picked, or fits the number of open ones.
- Roblox opened without the app is recognized by its log. A small window of its own asks if the settings count for it, and Sync makes it count like one that was started here.
- Close timer: closes Roblox after some time or at a time of day, for all or the selected accounts, and can turn off the PC afterwards.
- Saved game: each account joins its own saved game or private server.
- Play time of each saved game: today, 7 days, 30 days or in total.
- Discord: messages and screenshots through your own webhook. Nothing is sent without a link.
- The account name in the window title.
- Private servers: change who can add your accounts, for several accounts at once.
- Undo after removing accounts, also with Ctrl+Z.
- Ctrl+K searches accounts, actions, pages and settings.
- Groups can be created, renamed and deleted. Accounts can have colored tags.
- History of games and disconnects.
- Friends with their requests, and the items of several accounts next to each other.
- A backup file with a password.
- A cleanup for what Roblox leaves on the disk.
- Add-ons, which are installed and uninstalled in the settings. The first one is Caliburn Clipping: a hotkey saves the last seconds of a game, with automatic clips, a gallery, a player and an editor.
- Themes: folders with pictures and a `theme.ini`, each with a light and a dark side. Minimalistic has plain colors and no background picture.
- A list of proxies for the login browser that finds and tests free ones.
- Seven languages.
- Signed updates.
- The frame rate limit is written to Roblox's own settings, because Roblox ignores the old way.

## Build

Needs [Rust](https://www.rust-lang.org/tools/install) 1.101 or newer and Windows 10 or 11 (64-bit).

```powershell
cargo build --release
```

The app is `target\release\caliburn-ouroboros.exe`. `cargo test` runs the quick checks with made-up accounts. A debug build started with `--demo` opens the app with made-up data.

The installer is the program with a zip of its other files (`LICENSE`, `README.txt`, `Licenses`, `Themes`) behind it. A debug build makes it:

```powershell
cargo run -- --pack target\release\caliburn-ouroboros.exe files.zip Setup.exe
```

- `src/core`: accounts, files, Roblox, launching, Multi Roblox
- `src/browsers`: the browsers for logging in
- `src/ui`: windows, animations, sounds
- `themes`: Astolfo is part of the program. The other folders go into a folder `Themes` next to it. `src/core/packs.rs` reads themes, `src/ui/tones.rs` works out their colors
- `addons/clipping`: the recorder and the editor of Caliburn Clipping, a program of its own. `src/core/clipping.rs` and `src/core/editor.rs` talk to it line by line
- `assets/lang`: the languages. One text per line: English, a tab, the translation. `src/ui/lang.rs` explains the placeholders, and `cargo test ui::lang` checks the files

The recorder is built on its own:

```powershell
cargo build --release --manifest-path addons\clipping\Cargo.toml
```

The app downloads it from the release of its own version as `Caliburn-Clipping.exe`, and only installs it with a matching `Caliburn-Clipping.exe.sig`.

An update is only installed with a file `<name of the zip>.sig` next to the zip in the release. It is made with a private key that is not in this repository. If you publish your own version, put your own public key into `src/core/signature.rs`.

## License

Contains code from Roblox Account Manager, Copyright © ic3 2023, changed in 2026.

Licensed under the GNU GPL v3.0, see [LICENSE](LICENSE). The fonts have their own licenses: [Outfit](assets/outfit.txt) and [Exo 2](assets/exo-2.txt).

The characters shown are Astolfo from Fate (TYPE-MOON), Giselle Gewelle from Bleach (Tite Kubo), Juuzou Suzuya from Tokyo Ghoul (Sui Ishida) and Makima from Chainsaw Man (Tatsuki Fujimoto). They belong to their owners. This is a fan project. It is not connected to them or to Roblox Corporation.
