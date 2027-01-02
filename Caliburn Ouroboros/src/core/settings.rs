//! RAMSettings.ini, with the same names the original account manager used.
use super::ini::Ini;
use super::tools::lock;
use super::{Out, log, paths};
use serde_json::{Map, Value};
use std::sync::{Arc, Mutex};

const EMPTY: &str = "\"\""; // the file drops empty values, which would bring the default back

static INI: Mutex<Option<Ini>> = Mutex::new(None);
static CHANGED: Mutex<Vec<Arc<dyn Fn(&str, &str) + Send + Sync>>> = Mutex::new(Vec::new());

const DEFAULTS: &[(&str, &[(&str, &str)])] = &[
    ("General", &[
        ("CheckForUpdates", "true"),
        ("AccountJoinDelay", "8"),
        ("AsyncJoin", "false"),
        ("EnableMultiRbx", "true"),
        ("HideRbxAlert", "false"),
        ("CloseTrayRoblox", "true"),
        ("DisableAgingAlert", "false"),
        ("DisableImages", "false"),
        ("HideUsernames", "false"),
        ("SavePasswords", "true"),
        ("ServerRegionFormat", "<city>, <countryCode>"),
        ("MaxRecentGames", "8"),
        ("ShuffleJobId", "false"), // for everyone, before 5.1.2
        ("ShufflePicked", "true"), // only for the accounts it was turned on for
        ("ShuffleChoosesLowestServer", "false"),
        ("ShufflePageCount", "5"),
        ("IPApiLink", "http://ip-api.com/json/<ip>"),
        ("WindowScale", "1.0"),
        ("ScaleFonts", "true"),
        ("AutoCookieRefresh", "true"),
        ("AutoCloseLastProcess", "true"),
        ("ShowPresence", "true"),
        ("PresenceUpdateRate", "5"),
        ("CheckSessions", "true"),
        ("ConfirmBatch", "true"),
        ("UnlockFPS", "false"),
        ("MaxFPSValue", "120"),
        ("FpsBefore", ""), // what Roblox had before
        ("FpsWritten", ""), // what this app wrote for everyone
        ("CustomClientSettings", ""),
        ("SavedPlaceId", "5315046213"),
        ("SavedJobId", ""),
        ("JoinSaved", "false"),
        ("SavedFollowUser", ""),
        ("IsTeleport", "false"),
        ("UseOldJoin", "false"),
        ("Browser", ""),
        ("Stealth", "true"),
        ("UseProxies", "false"),
        ("ProxyTimeout", "3000"),
        ("ProxyTestLimit", "10"),
        ("NopechaKey", ""),
        ("NopechaAutoSolve", "false"),
        ("ShowGroups", "true"),
        ("Sort", "manual"),
        ("WindowNames", "true"),
        ("Groups", ""), // the groups that were made, also those without accounts
        ("Tags", ""), // their names and colors
        ("History", "true"),
        ("HideCapture", "false"), // not on screenshots and streams
    ]),
    ("Interface", &[
        ("Theme", "sakura"), // light, or "midnight" for dark, or "custom" for own colors
        ("Pack", "Astolfo"), // the folder in Themes
        ("Sounds", "50"),
        ("Animations", "true"),
        ("LoadingScreen", "true"),
        ("AlwaysOnTop", "false"),
        ("Bounds", ""),
        ("PillPosition", ""),
        ("Language", ""), // empty: the language of Windows
        ("ServerView", "list"),
    ]),
    ("Developer", &[("DevMode", "false")]),
    ("AccountControl", &[
        ("StartOnLaunch", "false"),
        ("AutoMinimize", "false"),
        ("MinimizeJoined", "false"), // for everyone, before 5.1.2
        ("MinimizePicked", "true"), // only for the accounts it was turned on for
        ("MinimizeNew", "false"), // it was turned on for everyone, so for accounts that are added later too
        ("Opacity", "100"),
        ("AutoCloseExcess", "false"),
        ("MaximumInstances", "0"),
        ("AutoRelaunch", "false"),
        ("RelaunchWait", "30"), // out of its game for this long before anything is asked or started
        ("RelaunchDelay", "60"),
        ("RelaunchPlaceId", ""),
        ("RelaunchJobId", ""),
        ("SyncSource", ""),
        ("SyncTargets", ""),
        ("RelaunchTargets", ""), // the same as above before 5.1.2
        ("PersistenceFollow", "false"),
        ("AutoGrid", "false"),
        ("WindowSize", "Auto"), // of small windows. Auto: whatever fits next to each other
        ("WindowWidth", "800"),
        ("WindowHeight", "600"),
    ]),
    ("AntiAfk", &[
        ("Enabled", "false"),
        ("Way", "press"), // or "rejoin": no keys, only join again after the kick
        ("Key", "zoom"),
        ("Minutes", "17"),
        ("NotFullScreen", "false"), // nothing is pressed while anything is in full screen
        ("LeaveFullScreen", "false"), // an exclusive full screen game is minimized for a moment right before the kick
        ("Reset", "false"),
        ("Slow", "false"), // turned on when a window was kicked although a key was pressed
    ]),
    ("Rejoin", &[
        ("Enabled", "true"), // only for the accounts it was turned on for
        ("SameServer", "true"),
        ("Wait", "5"),
        ("Tries", "5"), // 0 is without an end
    ]),
    ("Performance", &[
        ("MuteBackground", "false"),
        ("SavePower", "false"),
        ("Muted", "false"), // Windows remembers a muted Roblox, so the app has to remember that it did it
        ("Saving", "false"), // the same for the efficiency mode, in case the app is ended
    ]),
    ("Discord", &[
        ("Webhook", ""),
        ("Joined", "true"),
        ("Lost", "true"),
        ("Rejoined", "true"),
        ("Failed", "true"),
        ("Opened", "false"),
        ("Closed", "false"),
        ("Report", "false"),
        ("Pictures", "false"),
        ("Minutes", "30"),
    ]),
    ("Clipping", &[ // the add-on
        ("Enabled", "true"),
        ("Hotkey", "119"), // one or two numbers of keys, this is F8
        ("Seconds", "30"),
        ("Quality", "1080"),
        ("Fps", "60"),
        ("Game", "true"),
        ("System", "false"),
        ("Microphone", "false"),
        ("Others", "false"), // other games than Roblox
        ("Games", ""), // the ones that were added, as JSON
        ("Auto", "false"),
        ("AutoSeconds", "30"),
        ("AutoQuality", "720"),
        ("Kick", "true"),
        ("Idle", "true"),
        ("Disconnect", "true"),
        ("Shutdown", "true"),
        ("Crash", "true"),
        ("Rejoin", "true"), // by hand
        ("Send", "false"), // only the automatic ones
        ("Delete", "false"), // after they were sent
    ]),
    ("Watcher", &[
        ("Enabled", "false"),
        ("ScanInterval", "6"),
        ("ReadInterval", "250"),
        ("ExitOnBeta", "false"),
        ("ExitIfNoConnection", "false"),
        ("NoConnectionTimeout", "60"),
        ("VerifyDataModel", "true"),
        ("IgnoreExistingProcesses", "true"),
        ("CloseRbxMemory", "false"),
        ("MemoryLowValue", "200"),
        ("CloseRbxWindowTitle", "false"),
        ("ExpectedWindowTitle", "Roblox"),
        ("SaveWindowPositions", "false"),
    ]),
];

fn default(section: &str, name: &str) -> Option<&'static str> {
    DEFAULTS.iter().find(|entry| entry.0 == section)?.1.iter().find(|entry| entry.0 == name).map(|entry| entry.1)
}

/// Runs whenever a setting got another value.
pub fn on_change(work: impl Fn(&str, &str) + Send + Sync + 'static) { lock(&CHANGED).push(Arc::new(work)) }

pub fn load() -> Out {
    let file = paths::settings();
    let mut ini = if file.exists() { Ini::load(&file)? } else { Ini::default() };
    let general = ini.section("General");

    // Old switch for the browser choice.
    if !general.exists("Browser") && general.get("UseCefSharpBrowser") == Some("true") { general.set("Browser", "cefsharp") }

    // The original wrote "false" on its first start, whether anyone chose that or not.
    if !general.exists("SettingsFrom") {
        general.set("SettingsFrom", "4");
        general.set("EnableMultiRbx", "true");
    }

    // Relaunch and Server sync had one list together.
    let control = ini.section("AccountControl");
    if !control.exists("RelaunchTargets") { let same = control.get("SyncTargets").unwrap_or(EMPTY).to_owned(); control.set("RelaunchTargets", &same) }

    *lock(&INI) = Some(ini);
    Ok(())
}

pub fn get(section: &str, name: &str) -> String { value(lock(&INI).as_ref(), section, name) }

fn value(ini: Option<&Ini>, section: &str, name: &str) -> String {
    match ini.and_then(|ini| ini.find(section, name)) {
        Some(EMPTY) => String::new(),
        Some(value) => value.into(),
        None => default(section, name).unwrap_or_default().into(),
    }
}

pub fn on(section: &str, name: &str) -> bool { get(section, name).eq_ignore_ascii_case("true") }

pub fn number(section: &str, name: &str, minimum: f64, maximum: f64) -> f64 {
    let read = |text: &str| text.trim().parse::<f64>().ok().filter(|value| value.is_finite());
    let value = read(&get(section, name)).or_else(|| read(default(section, name)?)).unwrap_or(0.0);
    value.max(minimum).min(maximum)
}

/// Saves a value. A file that can't be written is noted in the log.
pub fn set(section: &str, name: &str, value: &str) {
    if let Err(error) = change(section, name, value) { log::error("Settings could not be saved", &error) }
}

/// The same, and tells when it could not be written.
pub fn change(section: &str, name: &str, value: &str) -> Out {
    let value = value.replace(['\r', '\n'], " ");

    {
        let mut open = lock(&INI);
        if self::value(open.as_ref(), section, name) == value { return Ok(()) }
        let Some(ini) = open.as_mut() else { return Ok(()) };

        ini.section(section).set(name, if value.trim().is_empty() { EMPTY } else { &value });
        ini.save(&paths::settings())?;
    }

    let listeners = lock(&CHANGED).clone();
    for listener in listeners { listener(section, name) }
    Ok(())
}

/// Only names listed above can be changed from the window.
pub fn known(section: &str, name: &str) -> bool { default(section, name).is_some() }

pub fn has(section: &str, name: &str) -> bool { lock(&INI).as_ref().is_some_and(|ini| ini.find(section, name).is_some()) }

pub fn clear(section: &str) -> Out {
    let mut open = lock(&INI);
    let Some(ini) = open.as_mut() else { return Ok(()) };
    ini.section(section).clear();
    ini.save(&paths::settings())
}

pub fn all() -> Value {
    let ini = lock(&INI);
    let section = |section: &str, names: &[(&str, &str)]| Value::Object(names.iter().map(|(name, _)| (name.to_string(), value(ini.as_ref(), section, name).into())).collect());
    Value::Object(DEFAULTS.iter().map(|(name, names)| (name.to_string(), section(name, names))).collect::<Map<_, _>>())
}
