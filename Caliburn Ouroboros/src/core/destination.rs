//! Where to go: a game, one server of it, a private server, or wherever a user is.
use super::account::Account;
use super::http::{Ask, Reply, follow, host, is_roblox};
use super::tools::Json;
use super::{Out, accounts, places, problem, settings};
use serde_json::json;

#[derive(Clone, Debug, Default)]
pub struct Destination { pub place: i64, pub job: String, pub follow: i64, pub link_code: String, pub access_code: String }

/// What a text names: the code of a share link, of a private server link, or an access code. Empty when it has none.
pub struct Codes { pub share: String, pub link: String, pub access: String }

/// The code and the type of a share link.
fn share_in(text: &str) -> Option<(String, String)> {
    let query = regex!(r"(?i)roblox\.com/(?:[a-z\-]+/)?share(?:-links)?\?(.*)").captures(text)?.get(1)?.as_str();
    Some((code(query, regex!(r"(?i).*\bcode=([\w\-]+)"))?, code(query, regex!(r"(?i).*\btype=(\w+)"))?))
}

fn code(text: &str, pattern: &regex::Regex) -> Option<String> { Some(pattern.captures(text)?.get(1)?.as_str().into()) }
fn link_in(text: &str) -> Option<String> { code(text, regex!(r"(?i)(?:privateServerLinkCode|linkCode)=([\w\-]+)")) }
fn access_in(text: &str) -> Option<String> { text.get(..4).filter(|start| start.eq_ignore_ascii_case("VIP:")).map(|_| text[4..].trim().into()) }

pub fn codes_in(text: &str) -> Codes {
    let text = text.trim();
    Codes { share: share_in(text).unwrap_or_default().0, link: link_in(text).unwrap_or_default(), access: access_in(text).unwrap_or_default() }
}

pub fn place_in(text: &str) -> Option<i64> {
    let found = regex!(r"(?i)^\s*(\d{1,19})\s*$|/games/(\d+)|\bplaceId=(\d+)").captures(text)?;
    found.iter().skip(1).flatten().next()?.as_str().parse().ok().filter(|place| *place > 0)
}

pub fn access_code_in(page: &str) -> String { code(page, regex!(r"(?i)joinPrivateGame\(\d+,\s*'(\w+-\w+-\w+-\w+-\w+)'")).unwrap_or_default() }

/// Asks Roblox what is behind a share link.
pub fn ask_share(code: &str, kind: &str, login: Option<&Account>) -> Out<Reply> {
    let any = if login.is_none() { accounts::any_login() } else { None };
    let Some(login) = login.or(any.as_deref()) else { return problem("Share links need a signed in account") };
    Ask::post("https://apis.roblox.com/sharelinks/v1/resolve-link").by(login).json(json!({ "linkId": code, "linkType": kind })).send()
}

impl Destination {
    pub fn to_place(place: i64) -> Self { Destination { place, ..Default::default() } }
    pub fn private(&self) -> bool { !self.link_code.is_empty() || !self.access_code.is_empty() }

    /// Reads what was typed: a number, a game link, the name of a recent game, a server, a private server link or a share link.
    pub fn parse(place: &str, job: &str, login: Option<&Account>) -> Out<Self> {
        let (place, mut job) = (place.trim(), job.trim());

        if let Some((code, kind)) = share_in(job).or_else(|| share_in(place)) { return Self::open_share(&code, &kind, login) }

        let private = regex!("(?i)privateServerLinkCode=");
        if private.is_match(place) && !private.is_match(job) { job = place }

        let Some(number) = place_in(job).or_else(|| place_in(place)).or_else(|| places::recent_by_name(place)) else { return problem("Enter a Place ID or a game link") };
        let mut result = Self::to_place(number);

        if let Some(code) = link_in(job) { result.link_code = code }
        else if let Some(code) = access_in(job) { result.access_code = code }
        else if !job.is_empty() {
            let Some(server) = regex!(r"[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}").find(job) else { return problem("This is not a Job ID or a private server link") };
            result.job = server.as_str().into();
        }

        Ok(result)
    }

    fn open_share(code: &str, kind: &str, login: Option<&Account>) -> Out<Self> {
        let reply = ask_share(code, kind, login)?;
        if !reply.ok() { return problem(reply.reason()) }

        let all = reply.json();
        let server = &all["privateServerInviteData"];
        let game = if all["experienceInviteData"].is_null() { &all["experienceDetailsInviteData"] } else { &all["experienceInviteData"] };

        match server["status"].as_str() {
            Some("Expired") => return problem("This private server is inactive"),
            Some("Invalid") => return problem("This private server link is invalid"),
            _ => {}
        }

        let number = |name: &str| server[name].whole().or_else(|| game[name].whole()).unwrap_or(0);
        let mut result = Destination { place: number("placeId"), link_code: server["linkCode"].words(), job: game["instanceId"].words(), ..Default::default() };

        // Some links only tell the universe. Its first place is where Roblox goes.
        let universe = number("universeId");
        if result.place <= 0 && universe > 0 { result.place = places::root(universe)? }

        if result.place <= 0 { return problem("This share link has expired or is not for a game") }
        Ok(result)
    }

    /// Reads where a Roblox was sent from the command it was started with.
    pub fn of_command(command: &str) -> Self {
        let command = regex!("%([0-9A-Fa-f]{2})").replace_all(command, |code: &regex::Captures| u8::from_str_radix(&code[1], 16).ok().filter(u8::is_ascii).map(|byte| char::from(byte).to_string()).unwrap_or_default());
        let number = |pattern: &regex::Regex| code(&command, pattern).and_then(|number| number.parse().ok()).unwrap_or(0);
        Destination {
            place: number(regex!(r"[?&]placeId=(\d+)")),
            follow: number(regex!(r"RequestFollowUser.*[?&]userId=(\d+)")),
            job: code(&command, regex!(r"[?&]gameId=([\w\-]+)")).unwrap_or_default(),
            link_code: code(&command, regex!(r"[?&]linkCode=([\w\-]+)")).unwrap_or_default(),
            access_code: code(&command, regex!(r"[?&]accessCode=([\w\-]+)")).unwrap_or_default(),
        }
    }

    /// The page of a game, opened with the private server link.
    pub fn open_page(&self, account: &Account) -> Out<Reply> {
        let mut url = format!("https://www.roblox.com/games/{}?privateServerLinkCode={}", self.place, self.link_code);
        let mut hops = 0;

        loop {
            let reply = Ask::get(&url).by(account).referer("https://www.roblox.com/games/4924922222/Brookhaven-RP").send()?;
            hops += 1;
            if hops == 4 || !(300..400).contains(&reply.status) { return Ok(reply) }

            match follow(&url, &reply.header("Location")) {
                Some(next) if host(&next).is_some_and(|(scheme, host)| scheme == "https" && is_roblox(&host)) => url = next,
                _ => return Ok(reply),
            }
        }
    }

    /// The access code is written on the game's page, for people who may join. Without it the link code is enough.
    pub fn find_access_code(&mut self, account: &Account) -> Out {
        if !self.link_code.is_empty() && self.access_code.is_empty() { self.access_code = access_code_in(&self.open_page(account)?.body) }
        Ok(())
    }

    pub fn url(&self, tracker: &str) -> String {
        const LAUNCHER: &str = "https://assetgame.roblox.com/game/PlaceLauncher.ashx?request=";
        let Destination { place, job, follow, link_code, access_code } = self;
        let part = |name: &str, value: &str| if value.is_empty() { String::new() } else { format!("&{name}={value}") };

        if self.private() { return format!("{LAUNCHER}RequestPrivateGame&browserTrackerId={tracker}&placeId={place}{}{}", part("accessCode", access_code), part("linkCode", link_code)) }
        if *follow > 0 { return format!("{LAUNCHER}RequestFollowUser&browserTrackerId={tracker}&userId={follow}") }

        let (kind, teleport) = (if job.is_empty() { "" } else { "Job" }, if settings::on("General", "IsTeleport") { "&isTeleport=true" } else { "" });
        format!("{LAUNCHER}RequestGame{kind}&browserTrackerId={tracker}&placeId={place}{}&isPlayTogetherGame=false{teleport}", part("gameId", job))
    }
}
