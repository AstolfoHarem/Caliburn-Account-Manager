//! Made-up data for looking at the window without accounts. Not part of the finished program.
use super::{app::{Backend, new_id, flag, list, millis, text}, run::News};
use crate::core::packs;
use serde_json::{Value, json};
use std::{sync::{Arc, Mutex, OnceLock}, thread::sleep, time::Duration};

struct Demo { tags: Vec<Value>, groups: Vec<String>, accounts: Vec<Value>, places: Value, servers: Vec<Value> }
static NEWS: OnceLock<News> = OnceLock::new();
static GONE: Mutex<Vec<Vec<Value>>> = Mutex::new(vec![]);
pub fn connect(news: News) { NEWS.set(news).ok(); }
fn push(name: &str, data: Value) { if let Some(n) = NEWS.get() { n.send(name, data) } }
fn wait(ms: u64) { sleep(Duration::from_millis(ms)) }
fn vip(code: &str) -> String { format!("https://www.roblox.com/games/5130598377/x?privateServerLinkCode={code}") }

fn accounts() -> Vec<Value> {
    [("AstolfoRose", "Astolfo", "Main account, raids and events", "1 Main", "running", true, 2), ("RiderOfBlack", "Rider", "Trading and rare items", "1 Main", "running", true, 2), ("SakuraVault", "Sakura", "Stands and evolution items", "2 Storage", "idle", true, 1), ("LunaFarm_01", "Luna", "Daily quests and cash", "3 Farming", "expired", false, 0),
     ("MashiroVault", "Mashiro", "Spare arrows and discs", "2 Storage", "idle", false, 0), ("YukiFarm_02", "Yuki", "Leveling, second team", "3 Farming", "running", false, 2), ("KuroTrade", "", "Event skins and cosmetics", "4 Trading", "idle", false, 3), ("HanaArchive", "Hana", "Backup storage", "2 Storage", "unknown", false, 0),
     ("SoraQuest", "Sora", "", "1 Main", "idle", false, 0), ("ReiFarm_03", "Rei", "Boss drops", "3 Farming", "idle", false, 0), ("HaruVault", "Haru", "Accessories", "2 Storage", "idle", false, 0), ("RinSandbox", "Rin", "Testing", "Default", "idle", false, 0)]
        .into_iter().enumerate().map(|(i, (user, alias, desc, group, state, fav, presence))| json!({"tags": ([vec!["Main", "Level 100+"], vec!["Trade"], vec![], vec![], vec!["Farm", "Level 100+", "Main", "Trade"]].get(i).cloned().unwrap_or_default()), "id": (1000 + i).to_string(), "user": user, "alias": alias, "desc": desc, "group": group, "fav": fav, "used": millis() - (i * i) as f64 * 3.1e7, "aging": if i > 9 { 0.5 } else { -1.0 }, "state": state, "expired": state == "expired", "launching": null, "presence": if presence > 0 { json!({"type": presence, "text": if presence == 2 { json!("A Universal Time") } else { Value::Null }}) } else { Value::Null }, "unsynced": i == 1, "hasPassword": i < 3, "savedPlace": ([5130598377i64, 5130598377, 2753915549].get(i).map_or(String::new(), |place| place.to_string())), "savedJob": if i == 1 { vip("111") } else { String::new() }, "keepCookie": false, "limit": if i == 5 { "5" } else { "" }, "fps": if i == 5 { "15" } else { "" }, "noAfk": i == 0, "rejoin": i < 2, "startAway": i == 5})).collect()
}
fn settings() -> Value {
    let mut v: Value = serde_json::from_str(r#"{"General":{"History":"true","CheckForUpdates":"true","AccountJoinDelay":"8","AsyncJoin":"false","EnableMultiRbx":"true","HideRbxAlert":"false","CloseTrayRoblox":"true","DisableAgingAlert":"false","DisableImages":"false","WindowNames":"true","HideUsernames":"false","SavePasswords":"true","ServerRegionFormat":"<city>, <countryCode>","MaxRecentGames":"8","ShufflePicked":"true","ShuffleChoosesLowestServer":"false","ShufflePageCount":"5","IPApiLink":"http://ip-api.com/json/<ip>","WindowScale":"1.0","ScaleFonts":"true","AutoCookieRefresh":"true","AutoCloseLastProcess":"true","ShowPresence":"true","PresenceUpdateRate":"5","CheckSessions":"true","ConfirmBatch":"true","UnlockFPS":"false","MaxFPSValue":"120","CustomClientSettings":"","SavedPlaceId":"5130598377","SavedJobId":"","SavedFollowUser":"","IsTeleport":"false","UseOldJoin":"false","Browser":"builtin","Stealth":"true","UseProxies":"false","ProxyTimeout":"3000","ProxyTestLimit":"10","NopechaKey":"","NopechaAutoSolve":"false","ShowGroups":"true","Sort":"manual"},
        "Interface":{"Theme":"sakura","Pack":"Astolfo","Sounds":"0","Animations":"true","LoadingScreen":"true","AlwaysOnTop":"false","Language":"","ServerView":"grid"},"Developer":{"DevMode":"false"},
        "AccountControl":{"StartOnLaunch":"false","AutoMinimize":"false","MinimizePicked":"true","Opacity":"100","AutoCloseExcess":"false","MaximumInstances":"0","AutoRelaunch":"false","RelaunchWait":"30","RelaunchDelay":"60","RelaunchPlaceId":"","RelaunchJobId":"","SyncSource":"1000","SyncTargets":"1001,1002","RelaunchTargets":"1000,1004","PersistenceFollow":"false","AutoGrid":"false","WindowSize":"Auto","WindowWidth":"800","WindowHeight":"600"},
        "AntiAfk":{"Enabled":"true","Way":"press","Key":"zoom","Minutes":"17","NotFullScreen":"false","LeaveFullScreen":"false","Reset":"false"},"Rejoin":{"Enabled":"true","SameServer":"true","Wait":"5","Tries":"5"},"Performance":{"MuteBackground":"true","SavePower":"false"},
        "Clipping":{"Enabled":"true","Hotkey":"119","Seconds":"30","Quality":"1080","Fps":"60","Game":"true","System":"false","Microphone":"false","Auto":"false","AutoSeconds":"30","AutoQuality":"720","Kick":"true","Idle":"true","Disconnect":"true","Shutdown":"true","Crash":"true","Rejoin":"true","Send":"false","Delete":"false"},
        "Discord":{"Webhook":"","Joined":"true","Lost":"true","Rejoined":"true","Failed":"true","Opened":"false","Closed":"false","Report":"false","Pictures":"false","Minutes":"30"},
        "Watcher":{"Enabled":"false","ScanInterval":"6","ReadInterval":"250","ExitOnBeta":"false","ExitIfNoConnection":"false","NoConnectionTimeout":"60","VerifyDataModel":"true","IgnoreExistingProcesses":"true","CloseRbxMemory":"false","MemoryLowValue":"200","CloseRbxWindowTitle":"false","ExpectedWindowTitle":"Roblox","SaveWindowPositions":"false"}}"#).expect("fixed");
    // Interface.Theme=midnight General.WindowScale=1.2 …
    for (name, value) in std::env::var("CALIBURN_DEMO").unwrap_or_default().split_whitespace().filter_map(|x| x.split_once('=')) { if let Some((a, b)) = name.split_once('.') { v[a][b] = json!(value) } }
    v
}
/// The theme of the demo. `Interface.Pack=Name` picks another one from the folder in CALIBURN_THEMES.
static PACK: Mutex<String> = Mutex::new(String::new());
pub fn pack() -> String {
    let mut now = PACK.lock().unwrap();
    if now.is_empty() { *now = text(&settings()["Interface"], "Pack") }
    now.clone()
}
fn theme() -> Value { json!({"AccountsBG": "#1E141F", "AccountsFG": "#FFF8FB", "ButtonsBG": "#2B202C", "ButtonsFG": "#FFF8FB", "ButtonsBC": "#FF95B9", "ButtonStyle": "Flat", "FormsBG": "#120C14", "FormsFG": "#FFF8FB", "DarkTopBar": "False", "ShowHeaders": "True", "TextBoxesBG": "#110C15", "TextBoxesFG": "#FFFFFF", "TextBoxesBC": "#4A3341", "LabelsBC": "#211721", "LabelsFC": "#CEBECD", "LabelsTransparent": "True", "LightImages": "True"}) }
fn proxy(i: usize) -> Value { json!({"id": format!("p{i}"), "type": (["HTTP", "SOCKS4", "SOCKS5"][i % 3]), "address": format!("203.0.{}.{}:{}", i % 113, 1 + i * 7 % 250, [8080, 4145, 1080][i % 3]), "login": false, "country": (["DE", "US", "FR", "ID", "BR", "US"][i % 6])}) }
fn slot(name: &str, note: &str, photos: &[&str]) -> Value { json!({"id": new_id(), "name": name, "note": note, "photos": photos}) }
fn games() -> Value {
    json!({"1000": [{"id": "g1", "name": "A Universal Time", "place": "5130598377", "note": "Event stands stay here. Extra arrows go to SakuraVault.", "slots": [slot("Main loadout", "Equipped for raids. Keep the spare blade here.", &["assets/Face.png", "assets/Spark.png"]), slot("Event storage", "18 crystals saved for the next event.", &["assets/Spark.png"]), slot("Trade offers", "Fox mask is for Rider.", &[]), slot("Consumables", "6 potions left.", &[])]}, {"id": "g2", "name": "Blox Fruits", "place": "2753915549", "note": "", "slots": [slot("Fruit storage", "Light, ice and flame", &[])]}],
           "1002": [{"id": "g3", "name": "A Universal Time", "place": "5130598377", "note": "", "slots": [slot("Crafting", "12 crystals for the next upgrade.", &[])]}]})
}
fn places() -> Value {
    let now = millis();
    json!({"recent": [{"placeId": 5130598377i64, "name": "A Universal Time"}, {"placeId": 2753915549i64, "name": "Blox Fruits"}], "checking": [], "favorites": [{"id": "f1", "placeId": 13772394625i64, "name": "Blade Ball"},
        {"id": "f2", "placeId": 5130598377i64, "name": "Raid night", "game": "A Universal Time", "server": vip("111"), "state": "active", "looked": now - 240000.0}, {"id": "f3", "placeId": 5130598377i64, "name": "Trading", "game": "A Universal Time", "server": vip("222"), "state": "inactive", "looked": now - 240000.0},
        {"id": "f4", "placeId": 5130598377i64, "name": "Raids with friends", "game": "A Universal Time", "server": vip("111"), "state": "active", "twin": "Raid night", "looked": now - 7200000.0}, {"id": "f5", "placeId": 2753915549i64, "name": "Sea farm", "game": "Blox Fruits", "server": "https://www.roblox.com/share?code=abc&type=Server", "state": "invalid", "looked": now - 9e7}, {"id": "f6", "placeId": 2753915549i64, "name": "Second sea", "game": "Blox Fruits", "server": "https://www.roblox.com/share?code=def&type=Server"}]})
}

pub fn backend() -> Backend {
    let servers = (0..140).map(|i| json!({"id": format!("server-{i}"), "type": if i < 2 { "Private" } else { "Public" }, "name": if i < 2 { json!("Raid server") } else { Value::Null }, "playing": 1 + i * 7 % 24, "maxPlayers": 24, "ping": 40 + i * 13 % 160, "fps": 60, "region": null, "job": format!("job-{i}")})).collect();
    let state = Arc::new(Mutex::new(Demo { tags: vec![json!({"name": "Main", "color": "#FF95B9"}), json!({"name": "Trade", "color": "#FFB454"}), json!({"name": "Level 100+", "color": "#66C7FF"}), json!({"name": "Farm", "color": "#7BE0A3"})], groups: ["1 Main", "2 Storage", "3 Farming", "4 Trading"].map(str::to_owned).to_vec(), accounts: accounts(), places: places(), servers }));
    if std::env::var("CALIBURN_DEMO").is_ok_and(|v| v.contains("empty")) { state.lock().unwrap().accounts.clear() }
    Arc::new(move |op, a| answer(&state, op, a))
}
fn answer(state: &Mutex<Demo>, op: &str, a: &Value) -> Result<Value, String> {
    wait(if op.starts_with("start.") { 60 } else { 160 });
    let ids: Vec<String> = list(&a["ids"]).iter().filter_map(|x| x.as_str().map(str::to_owned)).collect();
    let all = || { let s = state.lock().unwrap(); push("accounts", json!({"all": s.accounts, "groups": s.groups, "tags": s.tags})) };
    let change = |id: &str, work: &dyn Fn(&mut Value)| { let mut s = state.lock().unwrap(); if let Some(x) = s.accounts.iter_mut().find(|x| text(x, "id") == id) { work(x); let x = x.clone(); drop(s); push("accounts", json!({"changed": [x]})) } };
    let places = || push("places", state.lock().unwrap().places.clone());
    if op == "start.accounts" && std::env::var("CALIBURN_DEMO").is_ok_and(|v| v.contains("fail")) { return Err("The account file could not be read".into()) }
    Ok(match op {
        // `clipping` in CALIBURN_DEMO: the add-on is there from the start.
        "addons.install" => { for i in 0..=20 { push("progress", json!({"name": "clipping", "done": i as f64 / 20.0, "total": 1})); wait(90) } push("addons", json!({"clipping": true, "trouble": ""})); Value::Null }
        // CALIBURN_CLIPS = a folder with sample clips
        "clips.list" => std::env::var_os("CALIBURN_CLIPS").map(std::path::PathBuf::from).map_or(json!([]), |folder| crate::core::clips::list_in(&folder, &folder.join("Clips.json"), &[])),
        "clips.rename" => {
            let file = std::path::PathBuf::from(text(a, "file"));
            return crate::core::clips::rename_in(&file, &text(a, "name"), &text(a, "tag"), &file.with_file_name("Clips.json"), &[]).map_err(|error| error.to_string())
        }
        "clips.delete" => {
            let folder = std::env::var_os("CALIBURN_CLIPS").unwrap_or_default();
            let gone = |file: &std::path::Path| file.parent() == Some(std::path::Path::new(&folder)) && std::fs::remove_file(file).is_ok();
            json!(list(&a["files"]).iter().filter(|file| !gone(std::path::Path::new(file.as_str().unwrap_or("")))).count())
        }
        "clips.programs" => json!([{"file": "C:\\Windows\\explorer.exe", "name": "Minecraft"}, {"file": "C:\\Windows\\regedit.exe", "name": "Hollow Knight"}, {"file": "C:\\Windows\\notepad.exe", "name": "Terraria"}]),
        "clips.browse" => json!({"file": "C:\\Windows\\write.exe", "name": "Celeste"}),
        "addons.uninstall" => { wait(700); push("addons", json!({"clipping": false, "trouble": ""})); Value::Null }
        "start.settings" => json!({"addons": {"clipping": std::env::var("CALIBURN_DEMO").is_ok_and(|v| v.contains("clipping")), "trouble": std::env::var("CALIBURN_TROUBLE").unwrap_or_default()}, "version": env!("CARGO_PKG_VERSION"), "settings": settings(), "theme": theme(), "pack": packs::view(&pack()), "places": state.lock().unwrap().places, "games": games(), "startup": false, "multi": {"active": true, "blocker": ""}}),
        "start.accounts" => json!({"state": "ready", "password": false, "groups": state.lock().unwrap().groups.clone(), "tags": state.lock().unwrap().tags.clone(), "accounts": state.lock().unwrap().accounts}),
        "browsers" => json!({"current": "builtin", "list": [{"id": "builtin", "name": "Built-in", "note": "Nothing to download", "ready": true}, {"id": "firefox:firefox", "name": "Mozilla Firefox", "note": "Installed", "ready": true}, {"id": "installed:msedge", "name": "Microsoft Edge", "note": "Installed", "ready": true, "extras": true}, {"id": "installed:launcher", "name": "Opera GX", "note": "Installed", "ready": true, "extras": true}, {"id": "chromium", "name": "Chromium", "note": "Downloads about 150 MB", "extras": true}, {"id": "cefsharp", "name": "CefSharp", "note": "Downloads about 170 MB", "ready": true}]}),
        "browsers.pick" | "browsers.reinstall" => { let id = text(a, "id"); if id == "chromium" || id == "cefsharp" { for i in 0..=10 { push("browser", json!({"id": id, "name": id, "share": i as f64 / 10.0})); wait(200) } push("browser", json!({"id": id, "name": id, "share": 1, "done": true})) } Value::Null }
        "accounts.edit" => { for id in &ids { change(id, &|x| if let Some(o) = a["values"].as_object() { for (k, v) in o { x[k] = v.clone() } }) } Value::Null }
        "accounts.addGroup" => { let name = text(a, "name").trim().to_owned(); if name.is_empty() { return Err("Enter a name".into()) } { let mut s = state.lock().unwrap(); if s.groups.contains(&name) { return Err("This group already exists".into()) } s.groups.push(name) } all(); Value::Null }
        "accounts.saveTag" => {
            let (old, name) = (text(a, "old"), text(a, "name").trim().to_owned());
            if name.is_empty() { return Err("Enter a name".into()) }
            let tag = json!({"name": name, "color": a["color"]});
            { let mut s = state.lock().unwrap(); if s.tags.iter().any(|t| t["name"] == tag["name"] && t["name"] != old) { return Err("This tag already exists".into()) } match s.tags.iter().position(|t| t["name"] == old) { Some(i) => s.tags[i] = tag, None => s.tags.push(tag) } }
            all();
            Value::Null
        }
        "accounts.deleteTag" => { { let mut s = state.lock().unwrap(); s.tags.retain(|t| t["name"] != a["name"]); for x in &mut s.accounts { if let Some(t) = x["tags"].as_array_mut() { t.retain(|t| *t != a["name"]) } } } all(); Value::Null }
        "accounts.tag" => { for id in &ids { change(id, &|x| { let mut t = list(&x["tags"]).to_vec(); t.retain(|t| *t != a["name"]); if flag(a, "on") { t.push(a["name"].clone()) } x["tags"] = json!(t) }) } Value::Null }
        "store.times" => match text(a, "account").as_str() { "1000" => json!({"g1": [7_980, 71_400, 268_200, 1_123_200], "g2": [0, 5_460, 41_400, 88_260]}), "1002" => json!({"g3": [0, 0, 12_600, 12_600]}), _ => json!({}) },
        "history" => {
            let row = |minutes: f64, id: &str, kind: &str, game: &str, more: &str, seconds: Option<i64>| json!({"at": (millis() - minutes * 60000.0) as i64, "id": id, "name": "KuroTrade", "kind": kind, "game": game, "place": 5130598377i64, "text": more, "seconds": seconds});
            json!([row(2.0, "1000", "back", "A Universal Time", "", None), row(3.0, "1000", "lost", "A Universal Time", "Lost the connection", Some(7523)), row(20.0, "1001", "joined", "Blox Fruits", "", None), row(41.0, "1006", "lost", "Blade Ball", "Kicked: You have been idle for too long", Some(1210)), row(44.0, "1006", "failed", "", "The game did not load", None),
                row(128.0, "1000", "joined", "A Universal Time", "", None), row(1500.0, "1002", "left", "Blade Ball", "", Some(40)), row(1511.0, "1002", "joined", "Blade Ball", "", None), row(4400.0, "9", "joined", "Tower of Hell", "", None)])
        }
        "accounts.renameGroup" => { let (from, to) = (text(a, "from"), text(a, "to")); { let mut s = state.lock().unwrap(); s.groups.retain(|g| *g != from && *g != to); if !to.is_empty() { s.groups.push(to.clone()) } for x in &mut s.accounts { if text(x, "group") == from { x["group"] = json!(if to.is_empty() { "Default" } else { &to }) } } } all(); Value::Null }
        "accounts.remove" => { GONE.lock().unwrap().push(state.lock().unwrap().accounts.clone()); state.lock().unwrap().accounts.retain(|x| !ids.contains(&text(x, "id"))); all(); Value::Null }
        "accounts.undoRemove" => {
            let before = GONE.lock().unwrap().pop().unwrap_or_default();
            let now: Vec<String> = state.lock().unwrap().accounts.iter().map(|x| text(x, "id")).collect();
            let back: Vec<String> = before.iter().map(|x| text(x, "id")).filter(|id| !now.contains(id)).collect();
            state.lock().unwrap().accounts = before;
            all();
            json!({"ids": back, "left": GONE.lock().unwrap().len(), "games": games()})
        }
        "accounts.window" => { for id in &ids { change(id, &|x| if let Some(o) = a["values"].as_object() { for (k, v) in o { x[k] = if matches!(k.as_str(), "limit" | "fps") && (v == "0" || v == "") { json!("") } else if matches!(k.as_str(), "limit" | "fps") { v.clone() } else { json!(v == true || v == "true") } } }) } Value::Null }
        "instances" => {
            let row = |i: i64, id: &str, state: &str, more: Value| { let mut v = json!({"window": 100 + i, "id": id, "memory": 812 + 260 * i, "open": 5000, "front": i == 0, "minimized": false, "away": false, "limit": null, "afk": null, "state": state, "cpu": 2.4 + i as f64 * 0.7}); for (k, x) in more.as_object().unwrap() { v[k] = x.clone() } v };
            let mut windows = vec![row(0, "1000", "playing", json!({"game": "A Universal Time", "place": "5130598377", "job": "0b1c", "private": true, "playing": 4360})), row(1, "1001", "playing", json!({"game": "A Universal Time", "place": "5130598377", "job": "0b1c", "playing": 1500, "minimized": true, "outside": true})), row(2, "1005", "playing", json!({"game": "Blox Fruits", "place": "2753915549", "job": "77aa", "playing": 9300, "away": true, "limit": 5.0, "afk": 3})),
                row(3, "1002", "rejoining", json!({"next": 4, "tries": 2})), row(4, "1006", "lost", json!({"reason": "Lost the connection", "place": "2753915549", "job": "77aa"})), row(5, "1007", "joining", json!({"game": "Blade Ball"}))];
            if std::env::var("CALIBURN_NONE").is_ok() { windows.clear() }
            json!({"windows": windows, "afk": {"waits": ""}})
        }
        "instances.do" => json!(if list(&a["windows"]).is_empty() { 6 } else { list(&a["windows"]).len() }),
        "instances.grid" => json!(6),
        "instances.sync" => { eprintln!("sync {a}"); for id in &ids { change(id, &|x| x["unsynced"] = json!(false)) } json!(1) }
        "instances.follow" => { eprintln!("follow {a}"); json!(1) }
        "timer.set" => { push("timer", json!({"at": a["at"], "ids": a["ids"], "off": a["off"], "soon": a["at"].as_i64().unwrap_or(0) - crate::core::tools::now() <= 60_000})); Value::Null }
        "timer.stop" => { push("timer", Value::Null); Value::Null }
        "instances.join" => json!({"started": 1, "failed": []}),
        "me.private" => { wait(500); json!({"value": "Friends", "options": ["All", "Friends", "NoOne"]}) }
        "me.setPrivate" => json!({"changed": ids.len(), "failed": []}),
        "discord.set" => { let link = text(a, "link"); if !link.is_empty() && !link.starts_with("https://") { return Err("This is not a Discord webhook link".into()) } json!(link) }
        "accounts.move" => {
            let mut s = state.lock().unwrap();
            let (mut moving, mut rest): (Vec<Value>, Vec<Value>) = s.accounts.drain(..).partition(|x| ids.contains(&text(x, "id")));
            let at = rest.iter().position(|x| text(x, "id") == text(a, "target")).map_or(rest.len(), |i| i + flag(a, "after") as usize);
            if a["group"].is_string() { for x in &mut moving { x["group"] = a["group"].clone() } }
            rest.splice(at..at, moving);
            s.accounts = rest;
            drop(s);
            all();
            Value::Null
        }
        "accounts.addCookies" => { let mut s = state.lock().unwrap(); let n = s.accounts.len(); let mut x = accounts()[8].clone(); x["id"] = json!(new_id()); x["user"] = json!(format!("NewAccount{n}")); x["alias"] = json!(""); s.accounts.push(x); drop(s); all(); json!({"added": ["NewAccount"], "failed": 0}) }
        "launch" => {
            for (i, id) in ids.iter().enumerate() {
                let user = state.lock().unwrap().accounts.iter().find(|x| text(x, "id") == *id).map(|x| text(x, "user")).unwrap_or_default();
                change(id, &|x| x["launching"] = json!("starting"));
                push("launch", json!({"done": i, "total": ids.len(), "id": id, "user": user}));
                wait(900);
                change(id, &|x| { x["launching"] = Value::Null; x["state"] = json!("running") });
            }
            push("launch", json!({"finished": true}));
            json!({"started": ids.len(), "failed": [], "stopped": false})
        }
        "players.windows" => json!(state.lock().unwrap().accounts.iter().filter(|x| text(x, "state") == "running").count()),
        "players.closeAll" => { let open: Vec<String> = state.lock().unwrap().accounts.iter().filter(|x| text(x, "state") == "running").map(|x| text(x, "id")).collect(); for id in &open { change(id, &|x| x["state"] = json!("idle")) } json!({"windows": open.len(), "left": 1, "still": 0}) }
        "players" => { if text(a, "do") == "close" { for id in &ids { change(id, &|x| x["state"] = json!("idle")) } } json!(if ids.is_empty() { 3 } else { ids.len() }) }
        "servers.list" => { let all = state.lock().unwrap().servers.clone(); for part in all.chunks(20) { push("servers", json!({"place": a["place"], "add": part})); wait(150) } json!({"count": 140}) }
        "cleanup.look" => { wait(400); json!({"open": std::env::var("CALIBURN_DEMO").is_ok_and(|v| v.contains("robloxopen")), "sizes": {"cache": 3_390_000_000u64, "versions": 436_000_000u64, "logs": 181_000_000u64, "browsers": 12_400_000u64}}) }
        "cleanup.run" => { wait(1500); json!({"freed": 4_019_400_000u64}) }
        "proxies.list" | "proxies.save" | "proxies.remove" | "proxies.add" => {
            static MINE: Mutex<Vec<Value>> = Mutex::new(vec![]);
            static ONCE: std::sync::Once = std::sync::Once::new();
            let mut mine = MINE.lock().unwrap();
            ONCE.call_once(|| if !std::env::var("CALIBURN_DEMO").is_ok_and(|v| v.contains("noproxies")) { *mine = vec![json!({"id": "m1", "type": "SOCKS5", "address": "proxy.example.com:1080", "login": true, "country": ""}), json!({"id": "m2", "type": "HTTP", "address": "203.0.113.7:8080", "login": false, "country": ""}), json!({"id": "m3", "type": "SOCKS4", "address": "198.51.100.24:4145", "login": false, "country": ""})] });
            match op { "proxies.save" => for i in 0..400 { let p = proxy(i); if ids.contains(&text(&p, "id")) && !mine.iter().any(|x| x["id"] == p["id"]) { mine.push(p) } }, "proxies.remove" => mine.retain(|x| !ids.contains(&text(x, "id"))), "proxies.add" => { let n = mine.len(); mine.push(json!({"id": format!("t{n}"), "type": "HTTP", "address": text(a, "text").lines().next().unwrap_or(""), "login": false, "country": ""})) } _ => {} }
            json!({"saved": *mine, "here": "DE", "added": 1, "wrong": 0})
        }
        "proxies.find" | "proxies.check" => {
            let all: Vec<Value> = if op == "proxies.check" { ["m1", "m2", "m3"].iter().map(|id| json!({"id": id})).collect() } else { (0..400).map(proxy).collect() };
            wait(500);
            if op == "proxies.find" { push("proxies", json!({"found": all, "countries": {"DE": "Germany", "US": "United States", "FR": "France", "ID": "Indonesia", "BR": "Brazil"}})) }
            for (n, part) in all.chunks(20).enumerate() { wait(220); push("proxies", json!({"tested": part.iter().enumerate().map(|(i, p)| json!([p["id"], if (n * 20 + i) % 9 == 1 { json!(180 + (n * 37 + i * 61) % 900) } else { Value::Null }])).collect::<Vec<_>>(), "done": n * 20 + part.len(), "total": all.len()})) }
            json!({"working": all.len().div_ceil(9)})
        }
        "servers.find" => state.lock().unwrap().servers[7].clone(),
        "servers.regions" => { for (i, id) in ids.iter().enumerate() { let mut s = state.lock().unwrap(); if let Some(x) = s.servers.iter_mut().find(|x| text(x, "id") == *id) { x["region"] = json!((["Frankfurt, DE", "Ashburn, US", "Singapore, SG"][i % 3])); let x = x.clone(); drop(s); push("servers", json!({"update": [x]})) } wait(60) } Value::Null }
        "places.search" => json!({"games": (["Blox Fruits", "Blade Ball", "A Universal Time", "Brookhaven RP", "Pet Simulator", "Tower of Hell", "Arsenal", "Doors"].iter().filter(|n| n.to_lowercase().contains(&text(a, "term").to_lowercase())).enumerate().map(|(i, name)| json!({"placeId": 100 + i, "name": name, "playing": 90000 >> i, "likes": 95 - i})).collect::<Vec<_>>()), "next": null}),
        "places.universe" => json!("1720936166"),
        "places.inside" => json!([{"placeId": 5130598377i64, "name": "A Universal Time"}, {"placeId": 6846458508i64, "name": "Raids"}]),
        "favorites.add" => { let name = text(a, "name"); let p = json!({"id": new_id(), "placeId": super::inspector::place_in(&text(a, "place")).parse::<i64>().unwrap_or(0), "name": if name.is_empty() { "New favorite".into() } else { name }, "server": a["job"], "state": if a["job"].is_string() { "active" } else { "" }, "looked": millis()}); if let Some(f) = state.lock().unwrap().places["favorites"].as_array_mut() { f.push(p.clone()) } places(); p }
        "favorites.rename" => { if let Some(f) = state.lock().unwrap().places["favorites"].as_array_mut() { for p in f { if p["id"] == a["id"] { p["name"] = a["name"].clone() } } } places(); Value::Null }
        "favorites.remove" => { if let Some(f) = state.lock().unwrap().places["favorites"].as_array_mut() { f.retain(|p| p["id"] != a["id"]) } places(); Value::Null }
        "favorites.check" => {
            let some: Vec<Value> = list(&state.lock().unwrap().places["favorites"]).iter().filter(|p| p["server"].is_string() && (ids.is_empty() || ids.contains(&text(p, "id"))) && (flag(a, "again") || p["looked"].is_null())).map(|p| p["id"].clone()).collect();
            state.lock().unwrap().places["checking"] = json!(some);
            if !some.is_empty() { places() }
            for (i, id) in some.iter().enumerate() { wait(500); { let mut s = state.lock().unwrap(); if let Some(f) = s.places["favorites"].as_array_mut() { for p in f { if p["id"] == *id { if p["state"].is_null() { p["state"] = json!("active") } p["looked"] = json!(millis()) } } } s.places["checking"] = json!(some[i + 1..]); } places() }
            json!({"looked": some.len(), "failed": 0})
        }
        "friends.list" => { wait(400); let row = |i: i64, name: &str, display: &str, kind: i64, text: &str| json!({"id": (900 + i).to_string(), "name": name, "display": display, "kind": kind, "text": text, "join": kind == 2 && i != 2});
            json!({"requests": 4, "friends": [row(1, "RoseKnight", "Rose", 2, "A Universal Time"), row(2, "MoonFox", "Moon", 2, ""), row(3, "BuilderKai", "Kai", 3, "Studio"), row(4, "SoraBlue", "Sora", 1, "Website"), row(5, "LunaStar", "Luna", 1, "Website"), row(6, "OldFriend", "Old friend", 0, ""), row(7, "Pixel_Cat", "Pixel", 0, ""), row(8, "Quiet1", "Quiet", 0, ""), row(9, "Zed_9", "Zed", 0, ""), row(10, "Yui", "Yui", 0, ""), row(11, "Max", "Max", 0, "")]}) }
        "backup.save" => { wait(600); json!("Caliburn backup 2026-12-29.caliburn") }
        "backup.pick" => json!("C:\\Backups\\Caliburn backup 2026-12-29.caliburn"),
        "backup.restore" => { wait(600); if text(a, "password") == "wrong" { return Err("Wrong password, or the file is damaged".into()) } json!({"added": 2, "updated": 1, "games": 3, "store": games(), "settings": settings(), "theme": theme()}) }
        "friends.requests" => { wait(300); json!((1..5).map(|i| json!({"id": (950 + i).to_string(), "name": format!("NewPlayer{i}"), "display": format!("Player {i}"), "sent": millis() - i as f64 * 9e7})).collect::<Vec<_>>()) }
        "friends.accept" => { wait(500); json!({"done": a["users"], "problem": null}) }
        "friends.decline" | "friends.remove" => { wait(400); Value::Null }
        "friends.faces" => Value::Object(list(&a["users"]).iter().map(|id| (id.as_str().unwrap_or("").to_owned(), json!("assets/Face.png"))).collect()),
        "inventory.pictures" => json!({}),
        "inventory" => { wait(700);
            let names = ["Astolfo Bow", "Black Wings", "Classic Fedora", "Cat Ears", "Dragon Scarf", "Dominus of the Stars", "Frost Crown", "Golden Headphones", "Moon Halo", "Pink Ribbon", "Rose Cape", "Sparkle Time Fedora", "Star Glasses", "Winter Hat"];
            json!({"accounts": ids.iter().enumerate().map(|(i, id)| json!({"id": id, "count": 4 + i, "more": i == 1, "worth": 5000 * i, "problem": if i == 3 { json!("Too many requests") } else { Value::Null }})).collect::<Vec<_>>(),
                "items": names.iter().enumerate().map(|(n, name)| json!({"id": (n + 1).to_string(), "name": name, "picture": "0", "price": if text(a, "kind") == "limiteds" { json!(90000 / (n + 1)) } else { Value::Null }, "have": ids.iter().enumerate().filter(|(i, _)| *i != 3 && (n % 3 == 0 || (n + i) % 3 == 1)).map(|(i, id)| (id.clone(), json!(if n == 3 && i == 0 { 3 } else { 1 }))).collect::<serde_json::Map<_, _>>()})).collect::<Vec<_>>()}) }
        "outfits" => json!(&["Default", "Pink knight", "Winter", "Maid"].iter().enumerate().map(|(i, name)| json!({"id": i.to_string(), "name": name, "icon": null})).collect::<Vec<_>>()),
        "avatar.wear" => json!([{"id": "1000", "item": {"id": "1", "name": "Pink ribbon", "price": 45, "icon": null}}, {"id": "1000", "item": {"id": "2", "name": "Knight cape", "price": null, "icon": null}}]),
        "me.info" => json!({"robux": 1204, "pin": false}),
        "me.privacy" => json!({"value": "Friends", "options": ["All", "FriendsAndFollowing", "Friends", "NoOne"]}),
        "me.enterCode" => json!({"device": "Windows, Chrome", "location": "Berlin, Germany"}),
        "clipboard.code" => json!(""),
        "browsers.manual" => json!({"inside": "chrome-win", "folder": "C:\\Caliburn\\Browsers\\Chromium"}),
        "store.photo" => json!("assets/Face.png"),
        "control.sources" => json!([{"id": "1000"}]),
        "control.join" => json!({"started": 2, "failed": []}),
        "accounts.copy" => json!(ids.len()),
        "watcher.handle" => json!(std::env::var("CALIBURN_HANDLE").unwrap_or("missing".into())),
        "version" => json!("version-0123456789abcdef"),
        "login" => { wait(800); json!("NewAccount") }
        "theme.reset" => theme(),
        "settings.set" => { if text(a, "name") == "Pack" { *PACK.lock().unwrap() = text(a, "value") } Value::Null }
        "themes.list" => { let mut all = packs::all(); all["pack"] = packs::view(&pack()); all }
        "themes.look" => packs::one(&text(a, "name")).map_err(|e| e.to_string())?,
        "themes.create" => json!(packs::create(&text(a, "name")).map_err(|e| e.to_string())?),
        "accounts.fields" => json!([{"name": "Favorite", "value": "true"}]),
        _ => Value::Null,
    })
}

/// Moves the mouse and types by itself, for tests: `move 10,20`, `click 10,20`, `right 10,20`, `down 10,20`, `up 10,20`, `wheel -100`, `type abc`, `key Escape`, `ctrl F`, `size 900,700`, `quit`.
pub fn steps(app: &mut super::app::App, ctx: &egui::Context, input: &mut egui::RawInput) {
    // `gallery`, and a second later `edit` or `play 3`, which open a clip, `leave` what is open, `minimize`, `restore`, `small` for the small bar and `large`
    let now = ctx.input(|i| i.time);
    const MINE: [&str; 8] = ["gallery", "edit", "play", "leave", "minimize", "restore", "small", "large"];
    while let Some(i) = app.steps.iter().position(|step| step.0 <= now && MINE.contains(&step.1.split(' ').next().unwrap_or(""))) {
        let step = app.steps.remove(i).1;
        let (word, rest) = step.split_once(' ').unwrap_or((&step, "0"));
        let show = |how| unsafe { _ = windows::Win32::UI::WindowsAndMessaging::ShowWindowAsync(app.window.handle, how) };
        match word {
            "gallery" => app.open_clips(),
            "leave" => app.close_top(),
            "minimize" => show(windows::Win32::UI::WindowsAndMessaging::SW_SHOWMINNOACTIVE),
            "restore" => show(windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE),
            "small" => app.show_pill(),
            "large" => app.leave_pill(),
            _ => if let Some(clip) = app.clips.named().get(rest.parse().unwrap_or(0)).cloned() { app.open_clip(&clip.0); if word == "edit" { app.open_editor() } }
        }
    }
    if app.window.away.is_some() && play(&mut app.steps, &app.window, ctx, input) { app.exiting = true }
}
/// Does what is due. Returns true when the window should close.
pub fn play(list: &mut Vec<(f64, String)>, window: &super::window::Window, ctx: &egui::Context, input: &mut egui::RawInput) -> bool {
    // For mouse messages sent to a desktop nobody sees: Windows says at once that the real mouse is not there.
    if std::env::var_os("CALIBURN_KEEP_MOUSE").is_some() { input.events.retain(|event| !matches!(event, egui::Event::PointerGone)); return false }
    use egui::{Event, Modifiers, PointerButton, pos2, vec2};
    let now = ctx.input(|i| i.time);
    input.focused = true;
    // Only what the test does counts, not the real mouse and keyboard.
    if input.events.iter().any(|e| !matches!(e, Event::WindowFocused(false) | Event::PointerGone)) { eprintln!("real input at {now:.1}: {}, in front: {}", input.events.len(), window.in_front()) }
    input.events.clear();
    let Some(i) = (0..list.len()).filter(|i| list[*i].0 <= now).min_by(|a, b| list[*a].0.total_cmp(&list[*b].0)) else { return false };
    let (time, step) = list.remove(i);
    let (word, rest) = step.split_once(' ').unwrap_or((&step, ""));
    let at = rest.split_once(',').and_then(|(x, y)| Some(pos2(x.trim().parse().ok()?, y.trim().parse().ok()?))).unwrap_or_default();
    let button = |pressed, button| Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE };
    if std::env::var("CALIBURN_DEBUG").is_ok() { eprintln!("{now:.2} {step} | modal {:?} at {:?} focus {:?}", ctx.memory(|m| m.top_modal_layer()), ctx.layer_id_at(at), ctx.memory(|m| m.focused())) }
    let mut then = |after: f64, step: String| list.push((time + after, step));
    match word {
        "move" => input.events.push(Event::PointerMoved(at)),
        "click" => { input.events.push(Event::PointerMoved(at)); then(0.04, format!("down {rest}")); then(0.1, format!("up {rest}")) }
        "right" => { input.events.extend([Event::PointerMoved(at), button(true, PointerButton::Secondary)]); then(0.06, format!("rightup {rest}")) }
        "rightup" => input.events.push(button(false, PointerButton::Secondary)),
        "down" => input.events.push(button(true, PointerButton::Primary)),
        "up" => input.events.extend([Event::PointerMoved(at), button(false, PointerButton::Primary)]),
        "wheel" => input.events.push(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, rest.parse().unwrap_or(0.0)), modifiers: Modifiers::NONE, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel }),
        "type" => input.events.push(Event::Text(rest.into())),
        "key" | "ctrl" => if let Some(key) = egui::Key::from_name(rest) { let modifiers = if word == "ctrl" { Modifiers::CTRL | Modifiers::COMMAND } else { Modifiers::NONE }; for pressed in [true, false] { input.events.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }) } }
        "size" => { let [x, y, ..] = window.bounds(); window.place([x, y, at.x as i32, at.y as i32], false) }
        "quit" => {}
        // The card on the screen: `ask 1000,0` with accounts, `card file.png`, `yes`, `no`
        "ask" => push("outside", json!(rest.split(',').enumerate().map(|(i, id)| json!({"window": 900 + i, "id": id.trim(), "other": id.trim() == "0", "at": 0})).collect::<Vec<_>>())),
        // The same while the window is minimized: asks, clicks Yes and opens the window again.
        "asleep" => {
            use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
            let (window, file) = (window.handle.0 as isize, rest.to_owned());
            std::thread::spawn(move || {
                let show = |how| unsafe { _ = ShowWindowAsync(HWND(window as _), how) };
                show(SW_SHOWMINNOACTIVE);
                wait(1200);
                eprintln!("minimized {}", unsafe { IsIconic(HWND(window as _)).as_bool() });
                push("outside", json!([{"window": 950, "id": "1002", "other": false, "at": 0}]));
                wait(1800);
                *super::notice::check::SHOT[0].lock().unwrap() = Some(file);
                wait(200);
                super::notice::check::mouse(true, &[0x0200, 0x0201, 0x0202]);
                wait(1500);
                eprintln!("opened again");
                show(SW_SHOWNOACTIVATE)
            });
        }
        "card" => *super::notice::check::SHOT[0].lock().unwrap() = Some(rest.into()),
        // News about clips: `clip on`, `clip saved`, `clip empty`, `clip lost`, then `clipcard file.png` and `open`
        "clip" => push("clip", json!({"kind": rest, "id": 1, "game": "Blox Fruits", "at": 0, "file": std::env::var("CALIBURN_CLIPS").map_or("C:\\Clips".into(), |folder| folder) + "\\Blox Fruits 2027-01-01 21-14-05.mp4"})),
        // What is said while the app closes: `closing saving`, `closing sending`, `closing lost`
        "closing" => push("closing", json!(rest)),
        // As if a clip was being sent: `busy 3000`, then `close`, which is what the X does, or `taskbar`, which is what Windows asks for
        "busy" => crate::core::clipping::seem_busy(rest.parse().unwrap_or(3000)),
        "close" => push("exit", json!(null)),
        "taskbar" | "sleepy" => {
            use windows::Win32::{Foundation::{HWND, LPARAM, WPARAM}, UI::WindowsAndMessaging::*};
            let (window, sleepy) = (window.handle.0 as isize, word == "sleepy");
            std::thread::spawn(move || unsafe {
                if sleepy { _ = ShowWindowAsync(HWND(window as _), SW_SHOWMINNOACTIVE); wait(700) }
                eprintln!("asked to close, minimized {}", IsIconic(HWND(window as _)).as_bool());
                _ = PostMessageW(Some(HWND(window as _)), WM_CLOSE, WPARAM(0), LPARAM(0))
            });
        }
        "clipcard" => *super::notice::check::SHOT[1].lock().unwrap() = Some(rest.into()),
        "open" => super::notice::check::mouse_on(1, true, &[0x0200, 0x0201, 0x0202]),
        "dismiss" => super::notice::check::mouse_on(1, false, &[0x0200, 0x0201, 0x0202]),
        // The keys that are held for the hotkey: `hold 17,70`, `hold`
        "hold" => *super::addons::PRETEND.lock().unwrap() = Some(rest.split(',').filter_map(|key| key.trim().parse().ok()).collect()),
        "over" => super::notice::check::mouse(rest == "yes", &[0x0200]),
        "yes" | "no" => super::notice::check::mouse(word == "yes", &[0x0200, 0x0201, 0x0202]),
        _ => eprintln!("unknown step {step}"),
    }
    if word == "quit" { ctx.send_viewport_cmd(egui::ViewportCommand::Close) }
    word == "quit"
}

/// Wakes the window for the next step, and prints how many pictures were made in every five seconds and what one of them cost.
pub fn count(app: &super::app::App, ctx: &egui::Context, frame: &eframe::Frame) {
    if let Some(next) = app.steps.iter().map(|s| s.0).chain(app.shots.iter().map(|s| s.0)).min_by(f64::total_cmp) { super::motion::wake(ctx, next - ctx.input(|i| i.time)) }
    thread_local!(static FRONT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    let front = app.window.in_front();
    if FRONT.replace(front) != front { eprintln!("{:.2} s: in front {front}, {:?}", ctx.input(|i| i.time), app.window.mode) }
    thread_local!(static SEEN: std::cell::Cell<(f64, u32, f32)> = const { std::cell::Cell::new((0.0, 0, 0.0)) });
    if std::env::var("CALIBURN_COUNT").is_err() { return }
    let (since, pictures, cost) = SEEN.get();
    let (now, last) = (ctx.input(|i| i.time), frame.info().cpu_usage.unwrap_or(0.0));
    if now - since < 5.0 { return SEEN.set((since, pictures + 1, cost + last)) }
    eprintln!("{now:.0} s: {:.1} pictures a second, {:.2} ms each", pictures as f64 / (now - since), cost / pictures.max(1) as f32 * 1000.0);
    SEEN.set((now, 0, 0.0));
}
