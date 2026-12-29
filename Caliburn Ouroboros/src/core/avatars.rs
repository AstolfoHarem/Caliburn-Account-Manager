//! Profile pictures, outfits and wearing an avatar.
use super::account::{Account, With, find_user};
use super::http::Ask;
use super::places::{joined, thumbnails};
use super::tools::{Json, escape, lock, pretty};
use super::{Out, local, problem, settings, ui};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::Mutex;

static HEADS: Mutex<Option<HashMap<i64, String>>> = Mutex::new(None);

/// The picture of each user, by id.
pub fn headshots(users: &[i64]) -> Out<Value> {
    if !settings::on("General", "DisableImages") {
        let mut missing = users.to_vec();
        missing.sort();
        missing.dedup();
        { let heads = lock(&HEADS); missing.retain(|user| heads.as_ref().is_none_or(|heads| !heads.contains_key(user))) }

        for part in missing.chunks(100) {
            let mut found = HashMap::new();
            thumbnails(&Ask::get(format!("https://thumbnails.roblox.com/v1/users/avatar-headshot?userIds={}&size=150x150&format=Png&isCircular=false", joined(part))).quietly(true).send()?, &mut found);
            lock(&HEADS).get_or_insert_default().extend(found);
        }
    }

    let heads = lock(&HEADS);
    Ok(Value::Object(users.iter().filter_map(|user| Some((user.to_string(), heads.as_ref()?.get(user)?.as_str().into()))).collect::<Map<_, _>>()))
}

pub fn outfits(name: &str) -> Out<Value> {
    let user = find_user(name)?;
    let mut outfits: Vec<(i64, Option<String>)> = vec![];
    let mut token = String::new();

    loop {
        let reply = Ask::get(format!("https://avatar.roblox.com/v2/avatar/users/{user}/outfits?paginationToken={}&itemsPerPage=50&isEditable=true", escape(&token))).send()?;
        if !reply.ok() { return problem(reply.reason()) }

        let page = reply.json();
        outfits.extend(page["data"].items().iter().filter_map(|item| Some((item["id"].whole()?, item["name"].text()))));
        token = page["paginationToken"].words();
        if token.is_empty() || outfits.len() >= 500 { break }
    }

    let mut pictures = HashMap::new();

    if !settings::on("General", "DisableImages") {
        for part in outfits.iter().map(|outfit| outfit.0).collect::<Vec<_>>().chunks(50) {
            thumbnails(&Ask::get(format!("https://thumbnails.roblox.com/v1/users/outfits?userOutfitIds={}&size=420x420&format=Png", joined(part))).send()?, &mut pictures);
        }
    }

    Ok(outfits.iter().map(|(id, name)| json!({ "id": id.to_string(), "name": name, "icon": pictures.get(id) })).collect())
}

/// The JSON of an outfit. Older and newer answers use other names.
pub fn outfit(id: &str) -> Out<String> {
    let Ok(outfit) = id.trim().parse::<i64>() else { return problem("Pick an outfit") };

    let mut reply = Ask::get(format!("https://avatar.roblox.com/v3/outfits/{outfit}/details")).send()?;
    if !reply.ok() { reply = Ask::get(format!("https://avatar.roblox.com/v1/outfits/{outfit}/details")).send()? }
    if reply.ok() { Ok(pretty(&reply.json())) } else { problem(reply.reason()) }
}

pub fn wearing(account: &Account) -> Out<String> {
    let reply = Ask::get(format!("https://avatar.roblox.com/v2/avatar/users/{}/avatar", account.user_id)).send()?;
    if reply.ok() { Ok(pretty(&reply.json())) } else { problem(reply.reason()) }
}

/// Puts an avatar on. Returns the items the account does not own.
pub fn wear(account: &Account, avatar: &str) -> Out<Vec<Value>> {
    let Ok(Value::Object(avatar)) = serde_json::from_str::<Value>(avatar) else { return problem("This is not avatar JSON") };
    let set = |version: u32, what: &str, value: Value| account.act("POST", &format!("https://avatar.roblox.com/v{version}/avatar/{what}"), With::Json(value));

    if let Some(kind) = avatar.get("playerAvatarType").and_then(Json::text) { set(1, "set-player-avatar-type", json!({ "playerAvatarType": kind }))?; }
    if let Some(scales) = avatar.get("scales").or(avatar.get("scale")).filter(|scales| scales.is_object()) { set(1, "set-scales", scales.clone())?; }

    for name in ["bodyColors", "bodyColor3s"] {
        if let Some(Value::Object(colors)) = avatar.get(name) { set(if colors.keys().any(|color| color.ends_with('3')) { 2 } else { 1 }, "set-body-colors", Value::Object(colors.clone()))?; }
    }

    let Some(assets) = avatar.get("assets").filter(|assets| assets.is_array()) else { return Ok(vec![]) };
    let reply = set(2, "set-wearing-assets", json!({ "assets": assets }))?;
    let missing: Vec<_> = reply.json()["invalidAssetIds"].items().iter().filter_map(Json::whole).collect();

    if missing.is_empty() { Ok(vec![]) } else { items(&missing, account) }
}

fn items(ids: &[i64], account: &Account) -> Out<Vec<Value>> {
    let mut pictures = HashMap::new();
    if !settings::on("General", "DisableImages") {
        thumbnails(&Ask::get(format!("https://thumbnails.roblox.com/v1/assets?assetIds={}&size=150x150&format=Png", joined(&ids[..ids.len().min(100)]))).send()?, &mut pictures);
    }

    ids.iter().map(|id| {
        let item = Ask::get(format!("https://economy.roblox.com/v2/assets/{id}/details")).by(account).send()?.json();
        let sale = item["IsForSale"].yes() || item["IsPublicDomain"].yes();

        Ok(json!({
            "id": id.to_string(),
            "name": item["Name"].text().unwrap_or_else(|| "Unknown".into()),
            "price": sale.then(|| item["PriceInRobux"].whole().unwrap_or(0)),
            "icon": pictures.get(id),
        }))
    }).collect()
}

/// Buys a missing item after the user agreed to the exact price.
pub fn buy(account: &Account, id: &str) -> Out<bool> {
    let Ok(asset) = id.trim().parse::<i64>() else { return problem("This item does not exist") };

    let reply = Ask::get(format!("https://economy.roblox.com/v2/assets/{asset}/details")).by(account).send()?;
    let details = reply.json();
    let (product, seller) = (details["ProductId"].whole().filter(|product| *product > 0), details["Creator"]["Id"].whole());
    let (true, Some(product), Some(seller)) = (reply.ok(), product, seller) else { return problem("This item can't be bought here. Open its page instead") };

    let price = details["PriceInRobux"].whole().unwrap_or(0);
    let shown = local::thousands(price);
    let text = format!("Buy {} for {shown} Robux with {}? This can't be undone.", details["Name"].words(), account.username());
    if !ui::ask(ui::Question { title: "Buy item", text: &text, yes: &format!("Buy for {shown} R$"), no: "Cancel", remember: false, danger: true, icon: Some("alert"), ..Default::default() }) { return Ok(false) }

    let order = json!({ "expectedCurrency": 1, "expectedPrice": price, "expectedSellerId": seller });
    let result = account.act("POST", &format!("https://economy.roblox.com/v1/purchases/products/{product}"), With::Json(order))?.json();
    if result["purchased"].yes() { Ok(true) } else { problem(result["errorMsg"].text().unwrap_or_else(|| "Roblox did not sell this item".into())) }
}
