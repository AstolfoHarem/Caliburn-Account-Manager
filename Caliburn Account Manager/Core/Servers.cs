using Newtonsoft.Json.Linq;
using System;
using System.Collections.Generic;
using System.Linq;
using System.Net.NetworkInformation;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace Caliburn
{
    public sealed class Server
    {
        public string id, type, region, name;
        public int playing, maxPlayers, ping;
        public double fps;
        /// <summary>What to put in the Job ID box to join it.</summary>
        public string job;

        internal string Address;
    }

    /// <summary>The servers of a game: list, regions, finding a player and picking one at random.</summary>
    public static class Servers
    {
        private static readonly object Gate = new object();
        private static readonly Dictionary<string, Server> Listed = new Dictionary<string, Server>();
        private static CancellationTokenSource Current;
        private static long ListedPlace;

        private static readonly Dictionary<int, string> JoinErrors = new Dictionary<int, string> { [6] = "Server full", [11] = "Server closed", [12] = "No access", [22] = "Server full" };

        public static void Cancel() => Current?.Cancel();

        private static CancellationToken Begin()
        {
            Cancel();
            return (Current = new CancellationTokenSource()).Token;
        }

        private static Server Read(JToken item, string type) => new Server
        {
            id = (string)item["id"],
            type = type,
            name = (string)item["name"],
            playing = (int?)item["playing"] ?? 0,
            maxPlayers = (int?)item["maxPlayers"] ?? 0,
            ping = (int?)item["ping"] ?? 0,
            fps = Math.Round((double?)item["fps"] ?? 0),
            job = type == "Private" ? $"VIP:{(string)item["accessCode"]}" : (string)item["id"]
        };

        /// <summary>One page after another. Waits when Roblox asks to slow down.</summary>
        private static async Task<JObject> Page(string url, Account account, CancellationToken stop)
        {
            for (int attempt = 0; ; attempt++)
            {
                var reply = await Http.Get(url, account, stop: stop);
                stop.ThrowIfCancellationRequested();

                if (reply.Ok && reply.Json is JObject page) return page;
                if (reply.Status != 429 || attempt == 5) throw new Problem(reply.Reason);

                Ui.Push("servers", new { waiting = true });
                await Task.Delay(3000 * (attempt + 1), stop);
            }
        }

        /// <summary>Sends the server list to the window page by page.</summary>
        public static async Task<object> List(long place, Account account)
        {
            var stop = Begin();
            int count = 0;

            lock (Gate) { Listed.Clear(); ListedPlace = place; }

            void Add(IEnumerable<Server> servers)
            {
                var page = servers.Where(server => !string.IsNullOrEmpty(server.id)).ToList();
                lock (Gate) foreach (var server in page) Listed[server.id] = server;
                count += page.Count;
                Ui.Push("servers", new { place, add = page });
            }

            try
            {
                if (account != null)
                    try
                    {
                        string next = string.Empty;

                        do
                        {
                            var page = await Page($"https://games.roblox.com/v1/games/{place}/private-servers?limit=100&sortOrder=Asc&cursor={Uri.EscapeDataString(next)}", account, stop);
                            Add((page["data"] as JArray ?? new JArray()).Select(item => { item["id"] ??= $"vip-{(string)item["vipServerId"]}"; return Read(item, "Private"); }));
                            next = (string)page["nextPageCursor"] ?? string.Empty;
                        }
                        while (next.Length > 0);
                    }
                    catch (Problem problem) { Log.Warn($"Private servers: {problem.Message}"); }

                string cursor = string.Empty;

                do
                {
                    var page = await Page($"https://games.roblox.com/v1/games/{place}/servers/Public?sortOrder=Asc&limit=100&cursor={Uri.EscapeDataString(cursor)}", null, stop);
                    Add((page["data"] as JArray ?? new JArray()).Select(item => Read(item, "Public")));
                    cursor = (string)page["nextPageCursor"] ?? string.Empty;
                }
                while (cursor.Length > 0);
            }
            catch (OperationCanceledException) { return new { count, stopped = true }; }

            return new { count, stopped = false };
        }

        /// <summary>A random server with room, or the emptiest one.</summary>
        public static async Task<string> Shuffle(long place)
        {
            bool lowest = Settings.On("General", "ShuffleChoosesLowestServer");
            int pages = lowest ? 1 : (int)Settings.Number("General", "ShufflePageCount", 1, 100);
            var open = new List<Server>();
            string cursor = string.Empty;

            for (int i = 0; i < pages; i++)
            {
                var reply = await Http.Get($"https://games.roblox.com/v1/games/{place}/servers/Public?sortOrder=Asc&limit=100&cursor={Uri.EscapeDataString(cursor)}");
                if (!reply.Ok) break;

                open.AddRange((reply.Json?["data"] as JArray ?? new JArray()).Select(item => Read(item, "Public")).Where(server => server.playing > 0 && server.playing < server.maxPlayers));
                cursor = (string)reply.Json?["nextPageCursor"] ?? string.Empty;
                if (cursor.Length == 0) break;
            }

            if (open.Count == 0) return null;
            return lowest ? open.OrderBy(server => server.playing).First().id : open[new Random().Next(open.Count)].id;
        }

        /// <summary>Goes through the servers and compares player pictures with the one of the user.</summary>
        public static async Task<Server> FindPlayer(long place, string name)
        {
            var stop = Begin();
            long user = await Account.FindUser(name);

            var picture = await Http.Get($"https://thumbnails.roblox.com/v1/users/avatar-headshot?size=48x48&format=Png&userIds={user}", stop: stop);
            string wanted = (string)(picture.Json?["data"] as JArray)?.FirstOrDefault()?["imageUrl"];
            if (string.IsNullOrEmpty(wanted)) throw new Problem("The picture of this user could not be loaded");

            string cursor = string.Empty;
            int searched = 0;

            do
            {
                var page = await Page($"https://games.roblox.com/v1/games/{place}/servers/Public?limit=100&cursor={Uri.EscapeDataString(cursor)}", null, stop);
                var tokens = new List<(string Token, Server Server)>();

                foreach (var item in page["data"] as JArray ?? new JArray())
                {
                    var server = Read(item, "Public");
                    foreach (var token in item["playerTokens"] as JArray ?? new JArray()) tokens.Add(((string)token, server));
                    searched++;
                }

                foreach (var part in Ui.Chunks(tokens, 100))
                {
                    var body = part.Select((entry, i) => new { requestId = i.ToString(), type = "AvatarHeadShot", targetId = 0, token = entry.Token, format = "png", size = "48x48" });
                    var reply = await Http.Post("https://thumbnails.roblox.com/v1/batch", null, body, stop: stop);
                    stop.ThrowIfCancellationRequested();

                    foreach (var item in reply.Json?["data"] as JArray ?? new JArray())
                        if ((string)item["imageUrl"] == wanted && int.TryParse((string)item["requestId"], out int index))
                        {
                            var found = part[index].Server;
                            lock (Gate) { ListedPlace = place; Listed[found.id] = found; }
                            return found;
                        }
                }

                Ui.Push("servers", new { searched });
                cursor = (string)page["nextPageCursor"] ?? string.Empty;
                if (cursor.Length > 0) await Task.Delay(750, stop);
            }
            while (cursor.Length > 0);

            return null;
        }

        // Regions

        /// <summary>Finds out where servers are. At most 16 at a time, or Roblox stops answering.</summary>
        public static async Task Regions(IEnumerable<string> ids, long mainPlace)
        {
            var account = Accounts.AnyLogin() ?? throw new Problem("Regions need a signed in account");
            List<Server> servers;
            long place;

            lock (Gate)
            {
                servers = ids.Take(16).Where(Listed.ContainsKey).Select(id => Listed[id]).Where(server => server.type == "Public").ToList();
                place = ListedPlace;
            }

            bool inside = mainPlace > 0 && mainPlace != place;

            // Places inside a universe can only be asked about after joining its main place.
            if (inside) await Http.Post("https://gamejoin.roblox.com/v1/join-game", account, new { placeId = mainPlace }, agent: "Roblox/WinInet");

            foreach (var server in servers.Where(server => server.Address == null)) server.region = "Loading";
            Ui.Push("servers", new { update = servers });

            foreach (var server in servers)
            {
                try
                {
                    if (server.Address == null) await FindRegion(server, account, place, inside);
                    if (server.Address != null) await Ping(server);
                }
                catch (Exception error) when (!(error is OutOfMemoryException))
                {
                    if (server.Address == null) server.region = "Failed";
                    Log.Warn($"Region: {error.Message}");
                }

                Ui.Push("servers", new { update = new[] { server } });
            }
        }

        private static async Task FindRegion(Server server, Account account, long place, bool inside)
        {
            object body = inside ? (object)new { gameId = server.id, placeId = place, isTeleport = true } : new { gameId = server.id, placeId = place };
            var reply = await Http.Post("https://gamejoin.roblox.com/v1/join-game-instance", account, body, agent: "Roblox/WinInet");

            if (!reply.Ok) { server.region = reply.Reason; return; }

            var script = reply.Json?["joinScript"] as JObject;
            string address = (string)(script?["UdmuxEndpoints"] as JArray)?.FirstOrDefault()?["Address"] ?? (string)script?["MachineAddress"];

            if (string.IsNullOrEmpty(address))
            {
                int status = (int?)reply.Json?["status"] ?? 0;
                server.region = JoinErrors.TryGetValue(status, out string problem) ? problem : (string)reply.Json?["message"] ?? $"Error {status}";
                return;
            }

            var lookup = await Http.Get(Settings.Get("General", "IPApiLink").Replace("<ip>", address));
            if (!(lookup.Json is JObject info)) { server.region = "Lookup failed"; return; }

            info["address"] = address;
            info["port"] = script["ServerPort"];

            server.region = Regex.Replace(Settings.Get("General", "ServerRegionFormat"), @"<(\w+)>", match => (string)info[match.Groups[1].Value] ?? "?");
            server.Address = address;
        }

        private static async Task Ping(Server server)
        {
            using var ping = new Ping();

            for (int i = 0; i < 4; i++)
            {
                var reply = await ping.SendPingAsync(server.Address, 400);
                if (reply.Status != IPStatus.Success) continue;
                server.ping = (int)reply.RoundtripTime;
                return;
            }
        }
    }
}
