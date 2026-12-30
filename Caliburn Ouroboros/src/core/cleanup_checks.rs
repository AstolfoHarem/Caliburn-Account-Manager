use super::*;

/// Made-up folders with everything that can lie there. Gone when the check ends.
struct Try { folder: PathBuf, places: Places }
impl Drop for Try { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.folder); } }

impl Try {
    fn new() -> Try {
        let folder = std::env::temp_dir().join(format!("caliburn-check-{}", super::super::tools::new_id()));
        let places = Places { roblox: folder.join("Roblox"), temp: folder.join("Temp"), dumps: folder.join("CrashDumps"), data: folder.join("Data") };
        Try { folder, places }
    }
    fn write(&self, name: &str, size: usize) { let file = self.folder.join(name); fs::create_dir_all(file.parent().unwrap()).unwrap(); fs::write(file, vec![7; size]).unwrap() }
    fn age(&self, name: &str, hours: u64) { OpenOptions::new().write(true).custom_flags(0x0200_0000).open(self.folder.join(name)).unwrap().set_modified(SystemTime::now() - Duration::from_secs(hours * 3600)).unwrap() }
    fn there(&self, name: &str) -> bool { self.folder.join(name).exists() }
    fn all(&self) -> Vec<String> {
        fn walk(folder: &Path, root: &Path, all: &mut Vec<String>) { for entry in fs::read_dir(folder).unwrap().flatten() { let path = entry.path(); if path.is_dir() { walk(&path, root, all) } else { all.push(path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/")) } } }
        let mut all = vec![]; walk(&self.folder, &self.folder, &mut all); all.sort(); all
    }
    fn clean(&self, kinds: &[&str], used: &Used) -> u64 { clean(&kinds.iter().map(|kind| kind.to_string()).collect::<Vec<_>>(), &self.places, used) }
    fn size(&self, kind: &str, used: &Used) -> u64 { rows(&self.places, used)["sizes"][kind].as_u64().unwrap() }
}

const STAYS: [&str; 19] = [
    "CrashDumps/OtherApp.exe.12.dmp", "Data/AccountData.json", "Data/Browsers/CefSharp/libcef.dll", "Data/Browsers/Chromium/chrome.exe", "Data/RAMSettings.ini", "Data/proxies.txt",
    "Roblox/Downloads/roblox-player/abc", "Roblox/GlobalBasicSettings_13.xml", "Roblox/LocalStorage/RobloxCookies.dat", "Roblox/Plugins/mine.rbxmx", "Roblox/Versions/RobloxStudioInstaller.exe", "Roblox/Versions/version-new/RobloxPlayerBeta.exe", "Roblox/Versions/version-studio/RobloxStudioBeta.exe",
    "Roblox/logs/cacert.pem", "Roblox/logs/crashes/settings.dat", "Roblox/rbx-storage.id", "Temp/.tmpjRbxD0/x", "Temp/Other/file.txt", "Temp/RBXNotes/mine.txt",
];

fn full() -> Try {
    let t = Try::new();
    for name in STAYS { t.write(name, 10) }
    for name in ["Roblox/rbx-storage/a1/a1ff", "Roblox/rbx-storage.db", "Roblox/rbx-storage.db-wal", "Roblox/rbx-storage.db-shm", "Temp/Roblox/sounds/RBX1", "Temp/Roblox/ContentProvider_11724/x"] { t.write(name, 1000) }
    for name in ["Roblox/Versions/version-old/RobloxPlayerBeta.exe", "Roblox/Versions/version-old/content/sky.png", "Roblox/Versions/version-oldstudio/RobloxStudioBeta.exe", "Temp/Roblox/RobloxPlayerInstaller.exe", "Temp/RBX-1A2B3C4D/part.zip"] { t.write(name, 100) }
    t.age("Roblox/Versions/version-old", 200); t.age("Roblox/Versions/version-oldstudio", 300);
    for name in ["Roblox/logs/0.751_Player_1_last.log", "Roblox/logs/crashes/reports/1.dmp", "Roblox/logs/crashes/attachments/1/log.log", "CrashDumps/RobloxStudioInstaller.exe.39000.dmp"] { t.write(name, 30) }
    for name in ["Data/WebView/EBWebView/Default/Cache/f_1", "Data/Browsers/CefSharpCache/12/Cache/f_1", "Temp/caliburn-chromium-12/Default/Cache/f_1", "Temp/caliburn-firefox-12/cache2/f_1"] { t.write(name, 5) }
    t.age("Temp/RBX-1A2B3C4D", 30);
    for name in ["Data/WebView", "Data/Browsers/CefSharpCache/12", "Temp/caliburn-chromium-12", "Temp/caliburn-firefox-12"] { t.age(name, 1) }
    t
}

#[test]
fn cleans_only_what_it_says() {
    let t = full();
    let used = Used::default();
    assert_eq!(KINDS.map(|kind| t.size(kind, &used)), [6000, 500, 120, 20]);
    assert_eq!(t.clean(&[], &used), 0);
    assert_eq!(t.clean(&["everything", "../Data"], &used), 0);
    assert_eq!(t.clean(&["logs"], &used), 120);
    assert_eq!(KINDS.map(|kind| t.size(kind, &used)), [6000, 500, 0, 20]);
    assert_eq!(t.clean(&["cache", "versions", "browsers"], &used), 6520);
    let mut stays = STAYS.map(String::from).to_vec();
    stays.sort();
    assert_eq!(t.all(), stays);
    assert_eq!(t.clean(&KINDS, &used), 0);
    assert_eq!(t.all(), stays);
}

/// Only the signed-in browsers of an earlier run go, and never one that is open.
#[test]
fn old_logins_are_forgotten() {
    let t = full();
    t.write("Temp/caliburn-chromium-new/Default/Cookies", 5);
    t.write("Temp/caliburn-firefox-open/parent.lock", 0);
    t.age("Temp/caliburn-firefox-open", 1);
    let open = OpenOptions::new().write(true).share_mode(0).open(t.folder.join("Temp/caliburn-firefox-open/parent.lock")).unwrap();
    let before = t.all();
    let started = SystemTime::now() - Duration::from_secs(600);
    assert_eq!(forget_logins(&t.places, started), 3);
    let gone = ["Data/Browsers/CefSharpCache/12", "Temp/caliburn-chromium-12", "Temp/caliburn-firefox-12"];
    assert!(gone.iter().all(|name| !t.there(name)));
    assert_eq!(t.all(), before.into_iter().filter(|file| !gone.iter().any(|name| file.starts_with(name))).collect::<Vec<_>>());
    drop(open);
    assert_eq!((forget_logins(&t.places, started), t.there("Temp/caliburn-chromium-new")), (1, true));
}

/// While Roblox is open its cache stays, and so does the log it writes.
#[test]
fn leaves_what_is_in_use() {
    let t = full();
    let used = Used { open: true, versions: vec!["VERSION-old".into()] };
    // The way Roblox may open its log: others can read and even delete it.
    let _log = OpenOptions::new().append(true).share_mode(7).open(t.folder.join("Roblox/logs/0.751_Player_1_last.log")).unwrap();
    // An open login window
    t.write("Data/WebView/EBWebView/lockfile", 0);
    let _window = OpenOptions::new().write(true).share_mode(0).open(t.folder.join("Data/WebView/EBWebView/lockfile")).unwrap();
    // One without that file, but with something open
    let _other = fs::File::open(t.folder.join("Temp/caliburn-chromium-12/Default/Cache/f_1")).unwrap();
    assert_eq!(KINDS.map(|kind| t.size(kind, &used)), [0, 300, 90, 15]);
    t.clean(&KINDS, &used);
    for name in ["Roblox/rbx-storage/a1/a1ff", "Roblox/rbx-storage.db", "Temp/Roblox/sounds/RBX1", "Roblox/Versions/version-old/content/sky.png", "Roblox/logs/0.751_Player_1_last.log", "Data/WebView/EBWebView/Default/Cache/f_1", "Temp/caliburn-chromium-12/Default/Cache/f_1"] { assert!(t.there(name), "{name}") }
    for name in ["Roblox/Versions/version-oldstudio", "Roblox/logs/crashes/reports/1.dmp", "Data/Browsers/CefSharpCache/12", "Temp/caliburn-firefox-12"] { assert!(!t.there(name), "{name}") }
    assert!(!t.all().iter().any(|name| name.contains(ASIDE)));
}

/// Windows lets the folder of a running program be renamed. An installer at work, or a login that is just opening, must not lose its files.
#[test]
fn leaves_what_is_running() {
    use std::os::windows::process::CommandExt;
    let t = full();
    let ping = PathBuf::from(std::env::var("SystemRoot").unwrap()).join("System32").join("ping.exe");
    let running = ["Roblox/Versions/version-old/tools/helper.exe", "Temp/Roblox/RobloxPlayerInstaller.exe", "Temp/RBX-1A2B3C4D/setup.exe"];
    let mut programs: Vec<_> = running.iter().map(|name| {
        let file = t.folder.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::copy(&ping, &file).unwrap();
        std::process::Command::new(&file).args(["-n", "30", "127.0.0.1"]).current_dir(&t.folder).stdout(std::process::Stdio::null()).creation_flags(0x0800_0000).spawn().unwrap()
    }).collect();
    t.age("Temp/RBX-1A2B3C4D", 30); t.age("Roblox/Versions/version-old", 200);
    // A new one, and one that is only just being unpacked
    t.write("Data/Browsers/CefSharpCache/13/Local State", 5);
    t.write("Temp/RBX-5E6F7A8B/part.zip", 5);
    let used = Used::default();
    assert_eq!(t.size("versions", &used), 100); // only the old Studio
    t.clean(&["versions", "browsers"], &used);
    let left: Vec<_> = running.iter().chain(&["Roblox/Versions/version-old/content/sky.png", "Temp/RBX-1A2B3C4D/part.zip", "Data/Browsers/CefSharpCache/13/Local State", "Temp/RBX-5E6F7A8B/part.zip"]).filter(|name| !t.there(name)).collect();
    for program in &mut programs { let _ = program.kill(); let _ = program.wait(); }
    assert!(left.is_empty(), "gone: {left:?}");
    assert!(!t.there("Roblox/Versions/version-oldstudio") && !t.there("Data/Browsers/CefSharpCache/12"));
    // Ended, they can go. Windows or a virus scanner may hold the files a little longer, and what is held stays for the next time.
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(250));
        t.clean(&["versions"], &used);
        if !running.iter().any(|name| t.there(name)) { break }
    }
    for name in running { assert!(!t.there(name), "{name}") }
}

/// The cache goes as a whole or not at all, and what a crash left is found again.
#[test]
fn never_half() {
    let t = full();
    let used = Used::default();
    {
        let _part = fs::File::open(t.folder.join("Roblox/rbx-storage/a1/a1ff")).unwrap();
        assert_eq!(t.clean(&["cache"], &used), 2000); // only the temporary files
        for name in ["Roblox/rbx-storage/a1/a1ff", "Roblox/rbx-storage.db", "Roblox/rbx-storage.db-wal", "Roblox/rbx-storage.db-shm"] { assert!(t.there(name), "{name}") }
    }
    assert_eq!(t.clean(&["cache"], &used), 4000);
    for name in ["Roblox/rbx-storage.caliburn-old/x", "Roblox/Versions/version-1.caliburn-old/x", "Roblox/logs/1.log.caliburn-old", "Data/WebView.caliburn-old/x", "CrashDumps/Roblox.dmp.caliburn-old"] { t.write(name, 1) }
    t.clean(&KINDS, &used);
    assert!(!t.all().iter().any(|name| name.contains(ASIDE)), "{:?}", t.all());
}

/// Links lead to other places, like a cache that was moved to another disk. Nothing behind them is deleted.
#[test]
fn follows_no_links() {
    let t = Try::new();
    t.write("Elsewhere/photo.png", 50);
    for (link, folder) in [("Roblox", "rbx-storage"), ("Roblox/logs/crashes/reports", "1"), ("Roblox/Versions", "version-link")] {
        fs::create_dir_all(t.folder.join(link)).unwrap();
        let made = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(t.folder.join(link).join(folder).to_string_lossy().replace('/', "\\")).arg(t.folder.join("Elsewhere")).output().unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    }
    t.write("Temp/Roblox/sounds/1", 5);
    let inner = t.folder.join("Temp\\Roblox\\sounds\\link");
    assert!(std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(&inner).arg(t.folder.join("Elsewhere")).output().unwrap().status.success());
    assert_eq!(t.clean(&KINDS, &Used::default()), 5);
    assert!(t.there("Elsewhere/photo.png") && t.there("Roblox/rbx-storage/photo.png") && !t.there("Temp/Roblox/sounds"));
}

/// The newest ones stay, and an installation that is just running does too.
#[test]
fn keeps_the_right_versions() {
    let t = Try::new();
    for (name, program, hours) in [("version-a", "RobloxPlayerBeta.exe", 1), ("version-b", "RobloxPlayerBeta.exe", 50), ("version-c", "RobloxPlayerBeta.exe", 90), ("version-s1", "RobloxStudioBeta.exe", 400), ("version-s2", "RobloxStudioBeta.exe", 500), ("version-new", "part.zip", 0), ("version-broken", "part.zip", 48)] {
        t.write(&format!("Roblox/Versions/{name}/{program}"), 1);
        t.age(&format!("Roblox/Versions/{name}"), hours);
    }
    t.clean(&["versions"], &Used { open: true, versions: vec!["version-c".into(), String::new()] });
    let mut left: Vec<String> = entries(&t.folder.join("Roblox/Versions")).into_iter().map(|entry| entry.0).collect();
    left.sort();
    assert_eq!(left, ["version-a", "version-c", "version-new", "version-s1"]);
}
