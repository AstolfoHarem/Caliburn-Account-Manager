//! Finds and hides cookies, tickets and access codes in a text.
use regex::Regex;

fn cookies() -> &'static Regex { regex!(&format!(r"{WARNING}[\w\-\.]+")) }

const WARNING: &str = r"_\|WARNING:-DO-NOT-SHARE-THIS\.--Sharing-this-will-allow-someone-to-log-in-as-you-and-to-steal-your-ROBUX-and-items\.\|";

/// Every Roblox cookie inside a text.
pub fn find(text: &str) -> Vec<&str> { cookies().find_iter(text).map(|found| found.as_str()).collect() }

/// The same text without cookies, tickets, codes of private servers and links to a Discord webhook.
pub fn hide(text: &str) -> String {
    let hidden = regex!(&format!(r"(?:{WARNING})?[\w\-\.]*[A-F0-9]{{200,}}[\w\-\.]*|(gameinfo:)[^\s+]+|(?i:(accessCode|linkCode|privateServerLinkCode|[?&]code|%26code|%3Fcode)(=|%3D))[\w\-]+|(/api/(?:v\d+/)?webhooks/)[\w\-/]+"));
    hidden.replace_all(&cookies().replace_all(text, "[hidden]"), "$1$2$3$4[hidden]").into_owned()
}
