using Newtonsoft.Json;
using Newtonsoft.Json.Linq;
using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;
using System.Threading.Tasks;

namespace Caliburn
{
    public sealed class Place
    {
        public long placeId;
        public long universeId;
        public string name;
        public string icon;
        public string creator;
        public long playing;
        public int? likes;
        /// <summary>Private server link of a favorite.</summary>
        public string server;
        public string id;

        /// <summary>What the last check of a private server found: active, inactive or invalid. Empty when it was never checked.</summary>
        public string state;
        /// <summary>When that was, in milliseconds since 1970.</summary>
        public long looked;
        /// <summary>The link code behind a share link.</summary>
        public string code;
        /// <summary>The game of a private server, which has a name of its own.</summary>
        public string game;
        /// <summary>The name of an earlier favorite that is the same server.</summary>
        public string twin;
    }

    /// <summary>Game names and pictures, recent games, favorites, search and universes.</summary>
    public static class Places
    {
        private static readonly object Gate = new object();
        private static readonly ConcurrentDictionary<long, Place> Known = new ConcurrentDictionary<long, Place>();
        private static List<Place> Recent = new List<Place>(), Favorites = new List<Place>();

        // Files. Old ones keep the name inside "Details", new ones are flat; both can be read.

        public static void Load()
        {
            Recent = Read(Paths.Recent);
            Favorites = Read(Paths.Favorites);
            foreach (var place in Favorites) place.id ??= NewId();
            FindTwins();
        }

        private static string NewId() => Guid.NewGuid().ToString("N").Substring(0, 12);

        private static List<Place> Read(string file)
        {
            if (!File.Exists(file)) return new List<Place>();

            try
            {
                return JArray.Parse(File.ReadAllText(file)).OfType<JObject>().Select(item => new Place
                {
                    placeId = (long?)(item["placeId"] ?? item["PlaceID"] ?? item["Details"]?["placeId"]) ?? 0,
                    universeId = (long?)(item["universeId"] ?? item["Details"]?["universeId"]) ?? 0,
                    name = (string)(item["name"] ?? item["Name"] ?? item["Details"]?["name"]) ?? "Unknown",
                    icon = (string)(item["icon"] ?? item["ImageUrl"]),
                    server = (string)(item["server"] ?? item["PrivateServer"]) is string link && link.Length > 0 ? link : null,
                    id = (string)item["id"],
                    state = (string)item["state"],
                    looked = (long?)item["looked"] ?? 0,
                    code = (string)item["code"],
                    game = (string)item["game"]
                }).Where(place => place.placeId > 0).ToList();
            }
            catch (Exception error) when (error is JsonException || error is FormatException || error is ArgumentException)
            {
                File.Copy(file, file + ".bak", true);
                Log.Error($"{Path.GetFileName(file)} could not be read", error);
                return new List<Place>();
            }
        }

        private static void Write(string file, List<Place> places) => Paths.WriteSafely(file, JsonConvert.SerializeObject(places, Formatting.Indented, new JsonSerializerSettings { NullValueHandling = NullValueHandling.Ignore, DefaultValueHandling = DefaultValueHandling.Ignore }));

        public static int Import(string folder)
        {
            int added = 0;

            lock (Gate)
            {
                foreach (var place in Read(Path.Combine(folder, "FavoriteGames.json")))
                    if (!Favorites.Any(saved => saved.placeId == place.placeId && saved.server == place.server)) { place.id = NewId(); Favorites.Add(place); added++; }

                foreach (var place in Read(Path.Combine(folder, "RecentGames.json")))
                    if (!Recent.Any(saved => saved.placeId == place.placeId)) Recent.Add(place);

                if (added > 0) { FindTwins(); Write(Paths.Favorites, Favorites); }
                Write(Paths.Recent, Recent);
            }

            Push();
            return added;
        }

        public static object View()
        {
            lock (Gate) return new { recent = Recent.AsEnumerable().Reverse().ToList(), favorites = Favorites.ToList(), checking = PrivateServers.Checking.Keys.ToList() };
        }

        public static void Push() => Ui.Push("places", View());

        // Recent games

        public static long? RecentByName(string name)
        {
            lock (Gate) return name.Length == 0 ? null : Recent.Concat(Favorites).LastOrDefault(place => string.Equals(place.name, name, StringComparison.OrdinalIgnoreCase))?.placeId;
        }

        public static async Task Remember(long placeId)
        {
            var place = await Get(placeId);
            if (place == null) return;

            lock (Gate)
            {
                Recent.RemoveAll(saved => saved.placeId == placeId);
                Recent.Add(new Place { placeId = placeId, universeId = place.universeId, name = place.name, icon = place.icon });

                int limit = (int)Settings.Number("General", "MaxRecentGames", 0, 100);
                if (Recent.Count > limit) Recent.RemoveRange(0, Recent.Count - limit);

                Write(Paths.Recent, Recent);
            }

            Push();
        }

        public static void Forget(long placeId)
        {
            lock (Gate)
            {
                Recent.RemoveAll(place => place.placeId == placeId);
                Write(Paths.Recent, Recent);
            }

            Push();
        }

        // Favorites

        public static async Task<Place> AddFavorite(long placeId, string server, string name = null, string code = null)
        {
            var place = await Get(placeId) ?? throw new Problem("Roblox does not know this game");
            Place favorite;

            lock (Gate)
            {
                server = string.IsNullOrWhiteSpace(server) ? null : server.Trim();
                favorite = new Place { id = NewId(), placeId = placeId, universeId = place.universeId, icon = place.icon, server = server, game = server == null ? null : place.name, code = string.IsNullOrEmpty(code) ? null : code, name = string.IsNullOrWhiteSpace(name) ? server == null ? place.name : $"{place.name} (VIP)" : name.Trim() };

                if (Favorites.FirstOrDefault(saved => Same(saved, favorite)) is Place twin) throw new Problem(server == null ? "This game is already a favorite" : $"Already saved as {twin.name}");

                Favorites.Add(favorite);
                Write(Paths.Favorites, Favorites);
            }

            Push();
            if (server != null) Ui.Background("Private server check", () => PrivateServers.Check(new[] { favorite.id }, true));
            return favorite;
        }

        public static void RenameFavorite(string id, string name)
        {
            if (string.IsNullOrWhiteSpace(name)) throw new Problem("Enter a name");

            lock (Gate)
            {
                var place = Favorites.FirstOrDefault(saved => saved.id == id) ?? throw new Problem("This favorite is gone");
                place.name = name.Trim();
                FindTwins();
                Write(Paths.Favorites, Favorites);
            }

            Push();
        }

        public static void RemoveFavorite(string id)
        {
            lock (Gate)
            {
                Favorites.RemoveAll(place => place.id == id);
                FindTwins();
                Write(Paths.Favorites, Favorites);
            }

            Push();
        }

        // Private servers

        public static List<Place> PrivateFavorites() { lock (Gate) return Favorites.Where(place => place.server != null).ToList(); }

        /// <summary>Everything that names the server of a favorite. A link can be written in more than one way.</summary>
        private static IEnumerable<string> Keys(Place place)
        {
            var (share, link, access) = Destination.CodesIn(place.server);
            if (share.Length > 0) yield return "share " + share;
            if (link.Length > 0) yield return "link " + link;
            if (access.Length > 0) yield return "access " + access;
            if (!string.IsNullOrEmpty(place.code)) yield return "link " + place.code;
        }

        private static bool Same(Place one, Place other)
        {
            if (one.server == null || other.server == null) return one.server == other.server && one.placeId == other.placeId;
            return one.server == other.server && one.placeId == other.placeId || Keys(one).Intersect(Keys(other), StringComparer.OrdinalIgnoreCase).Any();
        }

        private static void FindTwins()
        {
            for (int i = 0; i < Favorites.Count; i++) Favorites[i].twin = Favorites.Take(i).FirstOrDefault(earlier => Same(earlier, Favorites[i]))?.name;
        }

        public static async Task Found(string id, string state, string code)
        {
            var game = await Get(PrivateFavorites().FirstOrDefault(place => place.id == id)?.placeId ?? 0);

            lock (Gate)
            {
                var place = Favorites.FirstOrDefault(saved => saved.id == id);
                if (place == null) return;

                place.state = state;
                place.looked = DateTimeOffset.UtcNow.ToUnixTimeMilliseconds();
                if (!string.IsNullOrEmpty(code)) place.code = code;
                if (game != null) { place.game = game.name; place.icon = game.icon ?? place.icon; }
                FindTwins();
                Write(Paths.Favorites, Favorites);
            }
        }

        // Details

        /// <summary>The first place of a universe, or 0.</summary>
        public static async Task<long> Root(long universe) => (long?)((await Http.Get($"https://games.roblox.com/v1/games?universeIds={universe}")).Json?["data"] as JArray)?.FirstOrDefault()?["rootPlaceId"] ?? 0;

        public static async Task<long> Universe(long placeId)
        {
            var reply = await Http.Get($"https://apis.roblox.com/universes/v1/places/{placeId}/universe");
            if (reply.Offline) throw new Problem(reply.Reason);
            return (long?)reply.Json?["universeId"] ?? 0;
        }

        /// <summary>Name, icon and universe of a place. Null when Roblox does not know it.</summary>
        public static async Task<Place> Get(long placeId)
        {
            if (placeId <= 0) return null;
            if (Known.TryGetValue(placeId, out var known)) return known;

            var asset = Http.Get($"https://economy.roblox.com/v2/assets/{placeId}/details");
            var universe = Universe(placeId);
            var icons = Icons(new[] { placeId });
            await Task.WhenAll(asset, universe, icons);

            string name = (string)asset.Result.Json?["Name"];

            if (string.IsNullOrEmpty(name) && universe.Result > 0)
                name = (string)((await Http.Get($"https://games.roblox.com/v1/games?universeIds={universe.Result}")).Json?["data"] as JArray)?.FirstOrDefault()?["name"];

            if (string.IsNullOrEmpty(name)) return null;

            icons.Result.TryGetValue(placeId, out string icon);
            return Known[placeId] = new Place { placeId = placeId, universeId = universe.Result, name = name, icon = icon };
        }

        public static async Task<Dictionary<long, string>> Icons(IEnumerable<long> places)
        {
            var icons = new Dictionary<long, string>();
            if (Settings.On("General", "DisableImages")) return icons;

            foreach (var part in Ui.Chunks(places.Where(place => place > 0).Distinct().ToList(), 50))
                Thumbnails(await Http.Get($"https://thumbnails.roblox.com/v1/places/gameicons?placeIds={string.Join(",", part)}&returnPolicy=PlaceHolder&size=150x150&format=Png&isCircular=false"), icons);

            return icons;
        }

        public static void Thumbnails(Reply reply, Dictionary<long, string> into)
        {
            foreach (var item in reply.Json?["data"] as JArray ?? new JArray())
                if ((string)item["imageUrl"] is string url && url.Length > 0) into[(long)item["targetId"]] = url;
        }

        // Search

        public static async Task<object> Search(string term, string page)
        {
            term = (term ?? string.Empty).Trim();
            var found = new List<Place>();
            string next = null;

            if (term.Length > 0)
            {
                var reply = await Http.Get($"https://apis.roblox.com/search-api/omni-search?searchQuery={Uri.EscapeDataString(term)}&pageToken={Uri.EscapeDataString(page ?? string.Empty)}&sessionId={Guid.NewGuid()}&pageType=all");
                if (!reply.Ok) throw new Problem(reply.Reason);

                foreach (var group in reply.Json?["searchResults"] as JArray ?? new JArray())
                    foreach (var game in group["contents"] as JArray ?? new JArray())
                        if (game["rootPlaceId"] != null) found.Add(Read(game));

                next = (string)reply.Json?["nextPageToken"];
            }
            else
            {
                var reply = await Http.Get($"https://apis.roblox.com/explore-api/v1/get-sorts?sessionId={Guid.NewGuid()}");
                if (!reply.Ok) throw new Problem(reply.Reason);

                foreach (var sort in reply.Json?["sorts"] as JArray ?? new JArray())
                    foreach (var game in sort["games"] as JArray ?? new JArray())
                        if (game["rootPlaceId"] != null) found.Add(Read(game));

                found = found.OrderByDescending(place => place.playing).ToList();
            }

            found = found.Where(place => place.placeId > 0).GroupBy(place => place.placeId).Select(group => group.First()).Take(120).ToList();

            var icons = await Icons(found.Select(place => place.placeId));
            foreach (var place in found) if (icons.TryGetValue(place.placeId, out string icon)) place.icon = icon;

            return new { games = found, next = string.IsNullOrEmpty(next) ? null : next };
        }

        private static Place Read(JToken game)
        {
            double up = (double?)game["totalUpVotes"] ?? 0, down = (double?)game["totalDownVotes"] ?? 0;

            return new Place
            {
                placeId = (long?)game["rootPlaceId"] ?? 0,
                universeId = (long?)game["universeId"] ?? 0,
                name = (string)game["name"],
                creator = (string)game["creatorName"],
                playing = (long?)game["playerCount"] ?? 0,
                likes = up + down > 0 ? (int)Math.Round(up / (up + down) * 100) : (int?)null
            };
        }

        /// <summary>Every place that belongs to a universe.</summary>
        public static async Task<List<Place>> InUniverse(long universe)
        {
            var places = new List<Place>();
            string cursor = string.Empty;

            do
            {
                var reply = await Http.Get($"https://develop.roblox.com/v1/universes/{universe}/places?isUniverseCreation=false&sortOrder=Asc&limit=100&cursor={Uri.EscapeDataString(cursor)}");
                if (!reply.Ok) { if (places.Count > 0) break; throw new Problem(reply.Reason); }

                foreach (var place in reply.Json?["data"] as JArray ?? new JArray())
                    places.Add(new Place { placeId = (long)place["id"], universeId = universe, name = (string)place["name"] });

                cursor = (string)reply.Json?["nextPageCursor"] ?? string.Empty;
            }
            while (cursor.Length > 0 && places.Count < 500);

            var icons = await Icons(places.Select(place => place.placeId));
            foreach (var place in places) if (icons.TryGetValue(place.placeId, out string icon)) place.icon = icon;

            return places;
        }

        /// <summary>The game's name without tags, for short labels.</summary>
        public static string Short(string name) => Regex.Replace(name ?? string.Empty, @"\s?\[[^\]]*\]\s?|\s?\([^)]*\)\s?", " ").Trim() is string text && text.Length > 0 ? text : name;
    }
}
