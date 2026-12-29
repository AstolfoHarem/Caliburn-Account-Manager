//! What accounts own on Roblox, side by side.
use super::account::Account;
use super::accounts::Login;
use super::http::Ask;
use super::places::{joined, thumbnails};
use super::tools::{Json, escape, lock, together};
use super::{Fail, Out, problem, settings};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::Mutex;

/// More than this is not read, so a collector does not keep Roblox busy for minutes.
const PAGES: usize = 20;
/// The items of one account, and whether there are more.
type Owned = (Vec<Item>, bool);
const KINDS: [(&str, &str); 7] = [
    ("accessories", "Hat,FaceAccessory,NeckAccessory,ShoulderAccessory,FrontAccessory,BackAccessory,WaistAccessory"),
    ("hair", "HairAccessory"),
    ("clothing", "Shirt,Pants,TShirt,TShirtAccessory,ShirtAccessory,PantsAccessory,JacketAccessory,SweaterAccessory,ShortsAccessory,DressSkirtAccessory,LeftShoeAccessory,RightShoeAccessory"),
    ("heads", "DynamicHead,Head,Face,EyebrowAccessory,EyelashAccessory"),
    ("gear", "Gear"),
    ("emotes", "EmoteAnimation"),
    ("animations", "ClimbAnimation,FallAnimation,IdleAnimation,JumpAnimation,RunAnimation,SwimAnimation,WalkAnimation"),
];

/// One thing somebody owns. The picture can belong to another asset.
struct Item { id: i64, name: String, picture: i64, price: Option<i64> }

fn read(account: &Account, url: String) -> Out<Value> {
    let reply = Ask::get(url).by(account).send()?;
    if reply.status == 401 { return account.expired_problem() }
    if reply.ok() { Ok(reply.json()) } else { problem(reply.reason()) }
}

fn passes(account: &Account) -> Out<Owned> {
    let mut found: Vec<Item> = vec![];

    for _ in 0..PAGES {
        let last = found.last().map(|item| format!("&exclusiveStartId={}", item.id)).unwrap_or_default();
        let page = read(account, format!("https://apis.roblox.com/game-passes/v1/users/{}/game-passes?count=100{last}", account.user_id))?;
        let before = found.len();
        for pass in page["gamePasses"].items() { if let Some(id) = pass["gamePassId"].whole() && !found.iter().any(|item| item.id == id) { found.push(Item { id, name: pass["name"].words(), picture: pass["iconAssetId"].whole().unwrap_or(0), price: pass["price"].whole() }) } }
        if found.len() < before + 100 { return Ok((found, false)) }
    }
    Ok((found, true))
}

fn owned(account: &Account, kind: &str) -> Out<Owned> {
    if kind == "passes" { return passes(account) }
    let limited = kind == "limiteds";
    let list = if limited { format!("v1/users/{}/assets/collectibles?", account.user_id) } else {
        let Some((_, types)) = KINDS.iter().find(|known| known.0 == kind) else { return problem("Pick what to compare") };
        format!("v2/users/{}/inventory?assetTypes={types}&", account.user_id)
    };
    let (mut found, mut cursor) = (vec![], String::new());

    for _ in 0..PAGES {
        let page = read(account, format!("https://inventory.roblox.com/{list}limit=100&sortOrder=Desc&cursor={}", escape(&cursor)))?;
        found.extend(page["data"].items().iter().filter_map(|item| Some(Item { id: item["assetId"].whole()?, name: item["name"].text().or_else(|| item["assetName"].text()).unwrap_or_default(), picture: item["assetId"].whole()?, price: if limited { item["recentAveragePrice"].whole() } else { None } })));
        cursor = page["nextPageCursor"].words();
        if cursor.is_empty() { return Ok((found, false)) }
    }
    Ok((found, true))
}

/// Everything these accounts own of one kind, with who has how many of it.
pub fn compare(accounts: &[Login], kind: &str) -> Out<Value> {
    let results = together(accounts, |account| owned(account, kind));
    let mut items: Vec<(Item, Map<String, Value>)> = vec![];
    let mut places: HashMap<i64, usize> = HashMap::new();
    let mut people = vec![];

    for (account, result) in accounts.iter().zip(results) {
        let (own, more, wrong) = match result { Ok((own, more)) => (own, more, None), Err(Fail::Problem(text)) => (vec![], false, Some(text)), Err(error) => return Err(error) };
        people.push(json!({ "id": account.id(), "count": own.len(), "more": more, "worth": own.iter().filter_map(|item| item.price).sum::<i64>(), "problem": wrong }));

        for item in own {
            let place = *places.entry(item.id).or_insert_with(|| { items.push((Item { name: item.name.clone(), ..item }, Map::new())); items.len() - 1 });
            let have = &mut items[place].1;
            let count = have.get(&account.id()).and_then(Json::whole).unwrap_or(0) + 1;
            have.insert(account.id(), count.into());
        }
    }

    if people.iter().all(|person| person["problem"].is_string()) && let Some(text) = people.first().and_then(|person| person["problem"].text()) { return problem(text) }
    items.sort_by_cached_key(|(item, _)| (std::cmp::Reverse(if kind == "limiteds" { item.price.unwrap_or(0) } else { 0 }), item.name.to_lowercase()));
    let items: Vec<_> = items.into_iter().map(|(item, have)| json!({ "id": item.id.to_string(), "name": item.name, "picture": item.picture.to_string(), "price": item.price, "have": have })).collect();
    Ok(json!({ "accounts": people, "items": items }))
}

/// The pictures of items, by the id of the asset.
pub fn pictures(assets: &[i64]) -> Out<Value> {
    static KNOWN: Mutex<Option<HashMap<i64, String>>> = Mutex::new(None);
    if settings::on("General", "DisableImages") { return Ok(json!({})) }
    let missing: Vec<i64> = { let known = lock(&KNOWN); assets.iter().copied().filter(|asset| *asset > 0 && known.as_ref().is_none_or(|known| !known.contains_key(asset))).collect() };

    for part in missing.chunks(100) {
        let mut found = HashMap::new();
        thumbnails(&Ask::get(format!("https://thumbnails.roblox.com/v1/assets?assetIds={}&size=150x150&format=Png", joined(part))).quietly(true).send()?, &mut found);
        lock(&KNOWN).get_or_insert_default().extend(found);
    }

    let known = lock(&KNOWN);
    Ok(Value::Object(assets.iter().filter_map(|asset| Some((asset.to_string(), known.as_ref()?.get(asset)?.as_str().into()))).collect()))
}
