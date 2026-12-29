//! Finds out whether the saved private servers can still be joined.
use super::accounts::{self, Login};
use super::destination::{Destination, access_code_in, ask_share, codes_in};
use super::http::Ask;
use super::places::{self, Place};
use super::tools::{Gate, Json, escape, lock, now, same_text};
use super::{Fail, Out, log, problem};
use serde_json::{Value, json};
use std::sync::Mutex;

pub const ACTIVE: &str = "active";
pub const INACTIVE: &str = "inactive";
pub const INVALID: &str = "invalid";
const FRESH: i64 = 30 * 60 * 1000;

/// The favorites that are being checked right now.
static CHECKING: Mutex<Vec<String>> = Mutex::new(Vec::new());
static AT_ONCE: Gate = Gate::new(3);

pub fn checking() -> Vec<String> { lock(&CHECKING).clone() }

/// Checks the given favorites, or all of them. Without "again" the ones that were checked a short while ago are left out.
pub fn check(ids: Option<&[String]>, again: bool) -> Out<Value> {
    let old = now() - FRESH;
    let mut wanted = places::private_favorites();

    {
        let mut checking = lock(&CHECKING);
        wanted.retain(|place| {
            let id = place.id.clone().unwrap_or_default();
            let new = ids.is_none_or(|ids| ids.contains(&id)) && (again || place.looked < old) && !checking.contains(&id);
            if new { checking.push(id) }
            new
        });
    }

    if wanted.is_empty() { return Ok(json!({ "looked": 0, "failed": 0, "problem": null })) }

    places::push();
    let (waiting, failures) = (Mutex::new(wanted.iter()), Mutex::new(vec![]));

    std::thread::scope(|threads| {
        for _ in 0..wanted.len().min(3) {
            threads.spawn(|| loop {
                let Some(place) = lock(&waiting).next() else { return };
                let id = place.id.as_deref().unwrap_or_default();
                let inside = AT_ONCE.enter();

                // When nothing is known, what was found before stays.
                let result = super::ui::guarded(|| { let (state, code) = look(place)?; places::found(id, state, code) });

                match result {
                    Ok(()) => {}
                    Err(Fail::Problem(text)) => lock(&failures).push(text),
                    Err(error) => { log::error("Private server", &error); lock(&failures).push("Something went wrong. Details are in log.txt".into()) }
                }

                drop(inside);
                lock(&CHECKING).retain(|checked| checked != id);
                places::push();
            });
        }
    });

    let failures = std::mem::take(&mut *lock(&failures));
    if let Some(last) = failures.last() { log::warn(&format!("Private servers: {} could not be checked. {last}", failures.len())) }
    Ok(json!({ "looked": wanted.len() - failures.len(), "failed": failures.len(), "problem": failures.last() }))
}

fn logins(most: usize) -> Out<Vec<Login>> {
    let Some(first) = accounts::any_login() else { return problem("Private servers can only be checked with a signed in account") };
    let others = accounts::by_last_use().into_iter().filter(|account| account.user_id != first.user_id && !account.expired());
    Ok([first.clone()].into_iter().chain(others).take(most).collect())
}

/// The state and the link code behind a share link. A problem means that Roblox gave no clear answer.
fn look(place: &Place) -> Out<(&'static str, Option<String>)> {
    let codes = codes_in(place.server.as_deref().unwrap_or_default());
    if !codes.share.is_empty() { return look_at_share(&codes.share) }
    if !codes.link.is_empty() { return Ok((look_at_link(place.place_id, &codes.link)?, None)) }
    if !codes.access.is_empty() { return Ok((look_in_lists(place.place_id, &codes.access)?, None)) }
    Ok((INVALID, None))
}

fn look_at_share(share: &str) -> Out<(&'static str, Option<String>)> {
    let reply = ask_share(share, "Server", logins(1)?.first().map(|login| &**login))?;
    if reply.status == 400 || reply.status == 404 { return Ok((INVALID, None)) }
    if !reply.ok() { return problem(reply.reason()) }

    let server = &reply.json()["privateServerInviteData"];
    if !server.is_object() { return Ok((INVALID, None)) }

    let state = match server["status"].as_str() { Some("Invalid") => INVALID, Some("Expired") => INACTIVE, _ => ACTIVE };
    Ok((state, server["linkCode"].text()))
}

/// The game's page repeats the link code when the signed in user can use it.
fn look_at_link(place: i64, link: &str) -> Out<&'static str> {
    let (mut refused, mut reason) = (false, String::new());

    for login in logins(3)? {
        let reply = Destination { place, link_code: link.into(), ..Default::default() }.open_page(&login)?;
        if reply.status == 404 { return Ok(INVALID) }
        if !reply.ok() { reason = reply.reason(); continue }

        let repeated = regex!("data-private-server-link-code=\"([^\"]*)\"").captures(&reply.body).map(|found| found[1].to_string());
        if repeated.as_ref().is_some_and(|code| !code.is_empty()) || !access_code_in(&reply.body).is_empty() { return Ok(ACTIVE) }

        let signed_in = regex!(r#"data-userid="?(\d+)"#).captures_iter(&reply.body).any(|user| user[1] == login.id());
        if repeated.is_some() && signed_in { refused = true } else { reason = "Roblox did not say whether the link works".into() }
    }

    if refused { Ok(INACTIVE) } else { problem(reason) }
}

/// Servers saved from the list have no link. They work as long as one account still has them in its list.
fn look_in_lists(place: i64, access: &str) -> Out<&'static str> {
    for login in logins(20)? {
        let mut cursor = String::new();

        loop {
            let reply = Ask::get(format!("https://games.roblox.com/v1/games/{place}/private-servers?limit=100&sortOrder=Asc&cursor={}", escape(&cursor))).by(&login).send()?;
            if reply.status == 400 || reply.status == 404 { return Ok(INVALID) }
            if !reply.ok() { return problem(reply.reason()) }

            let page = reply.json();
            if page["data"].items().iter().any(|server| server["accessCode"].text().is_some_and(|code| same_text(&code, access))) { return Ok(ACTIVE) }

            cursor = page["nextPageCursor"].words();
            if cursor.is_empty() { break }
        }
    }

    Ok(INACTIVE)
}
