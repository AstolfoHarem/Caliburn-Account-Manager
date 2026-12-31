//! Where a user is right now, as Roblox tells it.
use super::account::Account;
use super::accounts::{self, Login};
use super::http::{Ask, Reply, resting};
use super::tools::Json;
use super::{Out, log, problem, settings};
use serde_json::json;
use std::collections::HashMap;

const URL: &str = "https://presence.roblox.com/v1/presence/users";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Kind { #[default] Offline, Online, InGame, InStudio }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Presence { pub user: i64, pub kind: Kind, pub text: Option<String>, pub place: Option<i64>, pub job: Option<String> }

impl Presence {
    pub fn joinable(&self) -> bool { self.kind == Kind::InGame && self.place.is_some_and(|place| place > 0) && self.job.as_ref().is_some_and(|job| !job.trim().is_empty()) }
}

/// Looks up users. Roblox needs a login for this, so any working account is used when none is given.
pub fn get(users: &[i64], login: Option<&Account>) -> Out<HashMap<i64, Presence>> { Ok(look(users, login, false)?.0) }

/// The same, and what went wrong when there was no answer. Without one nobody knows where these users are.
pub fn look(users: &[i64], login: Option<&Account>, quietly: bool) -> Out<(HashMap<i64, Presence>, Option<Reply>)> {
    let mut found = HashMap::new();
    let any = if login.is_none() { accounts::any_login() } else { None };
    let Some(login) = login.or(any.as_deref()) else { return Ok((found, None)) };

    let mut wanted = users.to_vec();
    wanted.sort();
    wanted.dedup();

    for part in wanted.chunks(50) {
        let resting = quietly && resting(URL).is_some();
        let reply = Ask::post(URL).by(login).json(json!({ "userIds": part })).quietly(quietly).send()?;
        if !reply.ok() { if !resting { log::warn(&format!("Presence: {}", reply.reason())) } return Ok((found, Some(reply))) }

        for item in reply.json()["userPresences"].items() {
            let Some(user) = item["userId"].whole() else { continue };
            let kind = match item["userPresenceType"].whole().unwrap_or(0) { ..=0 => Kind::Offline, 1 => Kind::Online, 2 => Kind::InGame, _ => Kind::InStudio };
            found.insert(user, Presence { user, kind, text: item["lastLocation"].text(), place: item["placeId"].whole(), job: item["gameId"].text() });
        }
    }

    Ok((found, None))
}

/// It just left its game here, so what Roblox said before is over. The next look tells the rest.
pub fn left(account: &Account) {
    if account.edit(|data| { let over = data.presence.as_ref().is_some_and(|presence| presence.kind == Kind::InGame); if over { data.presence = None } over }) { accounts::changed(account.user_id) }
}

pub fn of(user: i64, login: Option<&Account>) -> Out<Option<Presence>> { Ok(get(&[user], login)?.remove(&user)) }

/// Refreshes the dots in the list. Asked = somebody pressed the button for it.
pub fn update(accounts: &[Login], asked: bool) -> Out {
    if accounts.is_empty() || !settings::on("General", "ShowPresence") { return Ok(()) }
    let (mut found, trouble) = look(&accounts.iter().map(|account| account.user_id).collect::<Vec<_>>(), None, !asked)?;

    for account in accounts {
        if let Some(presence) = found.remove(&account.user_id) {
            if account.edit(|data| { let new = Some(presence); let other = data.presence != new; data.presence = new; other }) { accounts::changed(account.user_id) }
        }
    }

    match trouble { Some(reply) if asked => problem(reply.reason()), _ => Ok(()) }
}
