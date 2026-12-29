using Newtonsoft.Json;
using Newtonsoft.Json.Linq;
using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Linq;
using System.Net.Http;
using System.Threading.Tasks;

namespace Caliburn
{
    /// <summary>Profile pictures, outfits and wearing an avatar.</summary>
    public static class Avatars
    {
        private static readonly ConcurrentDictionary<long, string> Heads = new ConcurrentDictionary<long, string>();

        public static async Task<Dictionary<string, string>> Headshots(IEnumerable<long> users)
        {
            var wanted = users.Distinct().ToList();

            if (!Settings.On("General", "DisableImages"))
                foreach (var part in Ui.Chunks(wanted.Where(user => !Heads.ContainsKey(user)).ToList(), 100))
                {
                    var found = new Dictionary<long, string>();
                    Places.Thumbnails(await Http.Get($"https://thumbnails.roblox.com/v1/users/avatar-headshot?userIds={string.Join(",", part)}&size=150x150&format=Png&isCircular=false"), found);
                    foreach (var head in found) Heads[head.Key] = head.Value;
                }

            return wanted.Where(Heads.ContainsKey).ToDictionary(user => user.ToString(), user => Heads[user]);
        }

        public static async Task<object> Outfits(string name)
        {
            long user = await Account.FindUser(name);
            var outfits = new List<(long Id, string Name)>();
            string token = string.Empty;

            do
            {
                var reply = await Http.Get($"https://avatar.roblox.com/v2/avatar/users/{user}/outfits?paginationToken={Uri.EscapeDataString(token)}&itemsPerPage=50&isEditable=true");
                if (!reply.Ok) throw new Problem(reply.Reason);

                foreach (var item in reply.Json?["data"] as JArray ?? new JArray()) outfits.Add(((long)item["id"], (string)item["name"]));
                token = (string)reply.Json?["paginationToken"] ?? string.Empty;
            }
            while (token.Length > 0 && outfits.Count < 500);

            var pictures = new Dictionary<long, string>();

            if (!Settings.On("General", "DisableImages"))
                foreach (var part in Ui.Chunks(outfits.Select(outfit => outfit.Id).ToList(), 50))
                    Places.Thumbnails(await Http.Get($"https://thumbnails.roblox.com/v1/users/outfits?userOutfitIds={string.Join(",", part)}&size=420x420&format=Png"), pictures);

            return outfits.Select(outfit => new { id = outfit.Id.ToString(), name = outfit.Name, icon = pictures.TryGetValue(outfit.Id, out string url) ? url : null });
        }

        /// <summary>The JSON of an outfit. Older and newer answers use other names, so it is brought into one shape.</summary>
        public static async Task<string> Outfit(string id)
        {
            if (!long.TryParse(id, out long outfit)) throw new Problem("Pick an outfit");

            var reply = await Http.Get($"https://avatar.roblox.com/v3/outfits/{outfit}/details");
            if (!reply.Ok) reply = await Http.Get($"https://avatar.roblox.com/v1/outfits/{outfit}/details");
            if (!reply.Ok) throw new Problem(reply.Reason);

            return reply.Json.ToString(Formatting.Indented);
        }

        public static async Task<string> Wearing(Account account)
        {
            var reply = await Http.Get($"https://avatar.roblox.com/v2/avatar/users/{account.UserID}/avatar");
            return reply.Ok ? reply.Json.ToString(Formatting.Indented) : throw new Problem(reply.Reason);
        }

        /// <summary>Puts an avatar on. Returns the items the account does not own.</summary>
        public static async Task<List<object>> Wear(Account account, string json)
        {
            JObject avatar;
            try { avatar = JObject.Parse(json); }
            catch (JsonException) { throw new Problem("This is not avatar JSON"); }

            if (avatar["playerAvatarType"] is JToken type)
                await account.Do(HttpMethod.Post, "https://avatar.roblox.com/v1/avatar/set-player-avatar-type", new { playerAvatarType = (string)type });

            if ((avatar["scales"] ?? avatar["scale"]) is JObject scales)
                await account.Do(HttpMethod.Post, "https://avatar.roblox.com/v1/avatar/set-scales", scales.ToString(Formatting.None));

            foreach (string name in new[] { "bodyColors", "bodyColor3s" })
                if (avatar[name] is JObject colors)
                    await account.Do(HttpMethod.Post, $"https://avatar.roblox.com/v{(colors.Properties().Any(color => color.Name.EndsWith("3")) ? 2 : 1)}/avatar/set-body-colors", colors.ToString(Formatting.None));

            if (!(avatar["assets"] is JArray assets)) return new List<object>();

            var reply = await account.Do(HttpMethod.Post, "https://avatar.roblox.com/v2/avatar/set-wearing-assets", new JObject { ["assets"] = assets }.ToString(Formatting.None));
            var missing = (reply.Json?["invalidAssetIds"] as JArray)?.Select(id => (long)id).ToList() ?? new List<long>();

            return missing.Count == 0 ? new List<object>() : await Items(missing, account);
        }

        private static async Task<List<object>> Items(List<long> ids, Account account)
        {
            var pictures = new Dictionary<long, string>();
            if (!Settings.On("General", "DisableImages"))
                Places.Thumbnails(await Http.Get($"https://thumbnails.roblox.com/v1/assets?assetIds={string.Join(",", ids.Take(100))}&size=150x150&format=Png"), pictures);

            var items = new List<object>();

            foreach (long id in ids)
            {
                var reply = await Http.Get($"https://economy.roblox.com/v2/assets/{id}/details", account);
                bool sale = (bool?)reply.Json?["IsForSale"] == true || (bool?)reply.Json?["IsPublicDomain"] == true;

                items.Add(new
                {
                    id = id.ToString(),
                    name = (string)reply.Json?["Name"] ?? "Unknown",
                    price = sale ? (long?)reply.Json?["PriceInRobux"] ?? 0 : (long?)null,
                    icon = pictures.TryGetValue(id, out string url) ? url : null
                });
            }

            return items;
        }

        /// <summary>Buys a missing item after the user agreed to the exact price.</summary>
        public static async Task<bool> Buy(Account account, string id)
        {
            if (!long.TryParse(id, out long asset)) throw new Problem("This item does not exist");

            var details = await Http.Get($"https://economy.roblox.com/v2/assets/{asset}/details", account);
            long? product = (long?)details.Json?["ProductId"], seller = (long?)details.Json?["Creator"]?["Id"];
            string name = (string)details.Json?["Name"];

            if (!details.Ok || !(product > 0) || seller == null) throw new Problem("This item can't be bought here. Open its page instead");

            long price = (long?)details.Json["PriceInRobux"] ?? 0;
            if (!await Ui.Ask("Buy item", $"Buy {name} for {price:N0} Robux with {account.Username}? This can't be undone.", $"Buy for {price:N0} R$", "Cancel", remember: false, danger: true, icon: "alert")) return false;

            var reply = await account.Do(HttpMethod.Post, $"https://economy.roblox.com/v1/purchases/products/{product}", new { expectedCurrency = 1, expectedPrice = price, expectedSellerId = seller });
            if ((bool?)reply.Json?["purchased"] != true) throw new Problem((string)reply.Json?["errorMsg"] ?? "Roblox did not sell this item");

            return true;
        }
    }
}
