//! Friends of an account: who is where, and requests that wait for an answer.
use super::account::{Account, With};
use super::http::Ask;
use super::tools::{Json, Stop, escape, lock, pause};
use super::{Fail, Out, presence, problem};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Mutex;

const FRIENDS: &str = "https://friends.roblox.com/v1";
/// Names do not change often, so each one is asked for once.
static NAMES: Mutex<Option<HashMap<i64, (String, String)>>> = Mutex::new(None);

fn read(account: &Account, url: String) -> Out<Value> {
    let reply = Ask::get(url).by(account).send()?;
    if reply.status == 401 { return account.expired_problem() }
    if reply.ok() { Ok(reply.json()) } else { problem(reply.reason()) }
}

/// Username and display name of these users. Roblox leaves them out of the lists of friends.
fn names(users: &[i64]) -> Out<HashMap<i64, (String, String)>> {
    let missing: Vec<i64> = { let known = lock(&NAMES); users.iter().copied().filter(|user| known.as_ref().is_none_or(|known| !known.contains_key(user))).collect() };

    for part in missing.chunks(100) {
        let reply = Ask::post("https://users.roblox.com/v1/users").json(json!({ "userIds": part, "excludeBannedUsers": false })).send()?;
        if !reply.ok() { return problem(reply.reason()) }
        let mut known = lock(&NAMES);
        let known = known.get_or_insert_default();
        for user in reply.json()["data"].items() { if let Some(id) = user["id"].whole() { known.insert(id, (user["name"].words(), user["displayName"].words())); } }
    }

    let known = lock(&NAMES);
    Ok(users.iter().filter_map(|user| Some((*user, known.as_ref()?.get(user)?.clone()))).collect())
}

fn ids(account: &Account) -> Out<Vec<i64>> {
    let all = read(account, format!("{FRIENDS}/users/{}/friends", account.user_id))?;
    let mut found: Vec<i64> = all["data"].items().iter().filter_map(|friend| friend["id"].whole()).collect();

    // The short list ends at 200. Someone with more has them on pages.
    let mut cursor = String::new();
    while found.len() >= 200 {
        let Ok(page) = read(account, format!("{FRIENDS}/users/{}/friends/find?limit=50&cursor={}", account.user_id, escape(&cursor))) else { break };
        for friend in page["PageItems"].items() { if let Some(id) = friend["id"].whole() && !found.contains(&id) { found.push(id) } }
        cursor = page["NextCursor"].words();
        if cursor.is_empty() || found.len() >= 5000 { break }
    }
    Ok(found)
}

/// Everybody on the list, the ones in a game first.
pub fn list(account: &Account) -> Out<Value> {
    let (friends, waiting) = std::thread::scope(|threads| {
        let waiting = threads.spawn(|| read(account, format!("{FRIENDS}/user/friend-requests/count")).ok().and_then(|count| count["count"].whole()));
        (ids(account), waiting.join().ok().flatten())
    });
    let friends = friends?;
    let (names, here) = (names(&friends)?, presence::get(&friends, Some(account))?);

    let mut rows: Vec<Value> = friends.iter().map(|user| {
        let (name, display) = names.get(user).cloned().unwrap_or_default();
        let here = here.get(user);
        json!({ "id": user.to_string(), "name": name, "display": display, "kind": here.map_or(0, |here| here.kind as i32), "text": here.and_then(|here| here.text.clone()), "join": here.is_some_and(|here| here.joinable()) })
    }).collect();
    let order = |row: &Value| (match row["kind"].whole() { Some(2) => 0, Some(3) => 1, Some(1) => 2, _ => 3 }, row["display"].words().to_lowercase());
    rows.sort_by_cached_key(order);

    Ok(json!({ "friends": rows, "requests": waiting }))
}

/// Who wants to be a friend, the newest first.
pub fn requests(account: &Account) -> Out<Value> {
    let mut found: Vec<(i64, Option<String>)> = vec![];
    let mut cursor = String::new();

    loop {
        let page = read(account, format!("{FRIENDS}/my/friends/requests?limit=100&sortOrder=Desc&cursor={}", escape(&cursor)))?;
        found.extend(page["data"].items().iter().filter_map(|user| Some((user["id"].whole()?, user["friendRequest"]["sentAt"].text()))));
        cursor = page["nextPageCursor"].words();
        if cursor.is_empty() || found.len() >= 500 { break }
    }

    let names = names(&found.iter().map(|user| user.0).collect::<Vec<_>>())?;
    Ok(found.into_iter().map(|(user, sent)| {
        let (name, display) = names.get(&user).cloned().unwrap_or_default();
        let sent = sent.and_then(|sent| chrono::DateTime::parse_from_rfc3339(&sent).ok()).map(|sent| sent.timestamp_millis());
        json!({ "id": user.to_string(), "name": name, "display": display, "sent": sent })
    }).collect())
}

fn send(account: &Account, url: String) -> Out { account.act("POST", &url, With::Json(json!({}))).map(|_| ()) }
pub fn remove(account: &Account, user: i64) -> Out { send(account, format!("{FRIENDS}/users/{user}/unfriend")) }
pub fn decline(account: &Account, user: i64) -> Out { send(account, format!("{FRIENDS}/users/{user}/decline-friend-request")) }
pub fn decline_all(account: &Account) -> Out { send(account, format!("{FRIENDS}/user/friend-requests/decline-all")) }

/// Accepts one after the other. Tells how many worked, and why it stopped.
pub fn accept(account: &Account, users: &[i64], stop: &Stop) -> Out<Value> {
    let (mut done, mut wrong) = (vec![], None);

    for user in users {
        if stop.stopped() { break }
        if !done.is_empty() { pause(300) }
        match send(account, format!("{FRIENDS}/users/{user}/accept-friend-request")) {
            Ok(()) => done.push(user.to_string()),
            Err(Fail::Problem(text)) => { wrong = Some(text); break }
            Err(error) => return Err(error),
        }
    }

    if done.is_empty() && let Some(text) = wrong { return problem(text) }
    Ok(json!({ "done": done, "problem": wrong }))
}
