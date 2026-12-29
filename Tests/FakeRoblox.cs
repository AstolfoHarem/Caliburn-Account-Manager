using Newtonsoft.Json;
using Newtonsoft.Json.Linq;
using System;
using System.Collections.Generic;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace Caliburn.Tests
{
    /// <summary>A made-up user of the pretend Roblox.</summary>
    public sealed class Person
    {
        public long Id;
        public string Name, Cookie, Password = "Password1", Pin, Privacy = "NoOne", Display;
        public long Robux = 100;
        public bool Unlocked;
        public HashSet<long> Blocked = new HashSet<long>();
        public int Presence;
        public long Place;
        public string Job;
    }

    /// <summary>Answers the requests of the app the way Roblox does, for made-up users. No request leaves the computer unless <see cref="Real"/> is set, and then only ones without a login.</summary>
    public sealed class FakeRoblox : DelegatingHandler
    {
        public const string Warning = "_|WARNING:-DO-NOT-SHARE-THIS.--Sharing-this-will-allow-someone-to-log-in-as-you-and-to-steal-your-ROBUX-and-items.|_";
        public const string Csrf = "csrf-token-of-the-test";

        public readonly List<Person> People = new List<Person>();
        public readonly List<string> Seen = new List<string>();
        public readonly List<string> Bodies = new List<string>();
        public bool Real, Offline;
        public int LimitNext;
        public string Purchased;

        private int Fresh;

        public FakeRoblox() : base(new HttpClientHandler { UseCookies = false, AllowAutoRedirect = false, AutomaticDecompression = DecompressionMethods.GZip | DecompressionMethods.Deflate }) { }

        public Person Add(long id, string name)
        {
            var person = new Person { Id = id, Name = name, Cookie = NewCookie() };
            People.Add(person);
            return person;
        }

        public string NewCookie()
        {
            var random = new Random(++Fresh);
            return Warning + string.Concat(Enumerable.Range(0, 600).Select(_ => "0123456789ABCDEF"[random.Next(16)]));
        }

        private static HttpResponseMessage Json(object value, int status = 200) => new HttpResponseMessage((HttpStatusCode)status) { Content = new StringContent(value as string ?? JsonConvert.SerializeObject(value), Encoding.UTF8, "application/json") };
        private static HttpResponseMessage Error(int status, string message) => Json(new { errors = new[] { new { code = 0, message } } }, status);

        protected override async Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken stop)
        {
            string cookie = request.Headers.TryGetValues("Cookie", out var cookies) ? cookies.First().Substring(Http.CookieName.Length + 1) : null;
            string body = request.Content == null ? string.Empty : await request.Content.ReadAsStringAsync();
            string url = $"{request.Method} {request.RequestUri.Host}{request.RequestUri.AbsolutePath}";

            lock (Seen) { Seen.Add(url); Bodies.Add(body); }

            if (Offline) throw new HttpRequestException("offline");
            if (cookie != null && request.RequestUri.Host != "roblox.com" && !request.RequestUri.Host.EndsWith(".roblox.com")) throw new InvalidOperationException("A cookie left Roblox");
            if (LimitNext > 0) { LimitNext--; return Error(429, "Too many requests"); }

            var me = cookie == null ? null : People.FirstOrDefault(person => person.Cookie == cookie);

            if (cookie == null && Real && request.RequestUri.Host != "presence.roblox.com" && !(url.EndsWith("/usernames/users") && People.Any(person => body.Contains($"\"{person.Name}\""))))
            {
                var copy = new HttpRequestMessage(request.Method, request.RequestUri) { Content = request.Content == null ? null : new StringContent(body, Encoding.UTF8, "application/json") };
                foreach (var header in request.Headers) copy.Headers.TryAddWithoutValidation(header.Key, header.Value);
                return await base.SendAsync(copy, stop);
            }

            if (cookie != null && me == null) return Error(401, "User is not authenticated");

            if (request.Method != HttpMethod.Get && me != null && (!request.Headers.TryGetValues("X-CSRF-TOKEN", out var token) || token.First() != Csrf))
            {
                var refused = Error(403, "XSRF token invalid");
                refused.Headers.Add("x-csrf-token", Csrf);
                return refused;
            }

            await Task.Delay(5, stop);
            return Answer(url, request.RequestUri.Query, body, me) ?? Error(404, $"Nothing here: {url}");
        }

        private static string Form(string body, string name) => WebUtility.UrlDecode(body.Split('&').Select(part => part.Split('=')).FirstOrDefault(part => part[0] == name)?[1] ?? string.Empty);

        private static HttpResponseMessage WithCookie(HttpResponseMessage reply, string cookie)
        {
            reply.Headers.TryAddWithoutValidation("Set-Cookie", $"{Http.CookieName}={cookie}; domain=.roblox.com; path=/; secure; HttpOnly");
            return reply;
        }

        private HttpResponseMessage Answer(string url, string query, string body, Person me)
        {
            var json = body.StartsWith("{") ? JObject.Parse(body) : null;
            var match = Match.Empty;
            bool Is(string pattern) => (match = Regex.Match(url, $"^{pattern}$")).Success;
            string Query(string name) => System.Web.HttpUtility.ParseQueryString(query)[name];

            // Signing in

            if (Is("GET users.roblox.com/v1/users/authenticated")) return me == null ? Error(401, "User is not authenticated") : Json(new { id = me.Id, name = me.Name, displayName = me.Display ?? me.Name });

            if (Is("POST auth.roblox.com/v1/authentication-ticket/"))
            {
                var reply = Json("{}");
                reply.Headers.Add("rbx-authentication-ticket", $"TICKET{me.Id}");
                return reply;
            }

            if (Is("GET auth.roblox.com/v1/account/pin")) return Json(new { isEnabled = me.Pin != null, unlockedUntil = me.Unlocked ? 300.0 : (double?)null });

            if (Is("POST auth.roblox.com/v1/account/pin/unlock"))
            {
                if (Form(body, "pin") != me.Pin) return Error(400, "Incorrect PIN");
                me.Unlocked = true;
                return Json(new { unlockedUntil = 300.0 });
            }

            if (Is("POST auth.roblox.com/v2/user/passwords/change"))
            {
                if (Form(body, "currentPassword") != me.Password) return Error(400, "Incorrect password");
                me.Password = Form(body, "newPassword");
                return WithCookie(Json("{}"), me.Cookie = NewCookie());
            }

            if (Is("POST auth.roblox.com/v1/logoutfromallsessionsandreauthenticate")) return WithCookie(Json("{}"), me.Cookie = NewCookie());
            if (Is("GET accountsettings.roblox.com/v1/email")) return Json(new { emailAddress = "t***@example.com", verified = true });
            if (Is("POST accountsettings.roblox.com/v1/email")) return Form(body, "password") == me.Password ? Json("{}") : Error(400, "Incorrect password");
            if (Is(@"PATCH users.roblox.com/v1/users/(\d+)/display-names")) { me.Display = (string)json["newDisplayName"]; return Json("{}"); }

            if (Is("GET apis.roblox.com/user-settings-api/v1/user-settings/settings-and-options"))
            {
                var options = new[] { "All", "FriendsAndFollowers", "Friends", "NoOne" }.Select(option => new { option = new { optionValue = option } });
                return Json(new { whoCanJoinMeInExperiences = new { currentValue = me.Privacy, options }, privateServerPrivacy = new { currentValue = me.Privacy, options } });
            }

            if (Is("POST apis.roblox.com/user-settings-api/v1/user-settings")) { me.Privacy = (string)json.Properties().First().Value; return Json("{}"); }
            if (Is("POST apis.roblox.com/auth-token-service/v1/login/enterCode")) return (string)json["code"] == "ABC123" ? Json(new { deviceInfo = "Pretend PC", location = "Nowhere" }) : Error(400, "This code is not valid");
            if (Is("POST apis.roblox.com/auth-token-service/v1/login/validateCode")) return Json("{}");

            // People

            if (Is("POST users.roblox.com/v1/usernames/users"))
            {
                var found = People.Where(person => json["usernames"].Any(name => string.Equals((string)name, person.Name, StringComparison.OrdinalIgnoreCase)));
                return Json(new { data = found.Select(person => new { id = person.Id, name = person.Name }) });
            }

            if (Is(@"GET users.roblox.com/v1/users/(\d+)")) return Json(new { id = long.Parse(match.Groups[1].Value), created = DateTime.UtcNow.AddDays(-100) });
            if (Is(@"POST friends.roblox.com/v1/users/(\d+)/request-friendship")) return long.Parse(match.Groups[1].Value) == me.Id ? Error(400, "You can't add yourself") : Json(new { success = true });
            if (Is("GET apis.roblox.com/user-blocking-api/v1/users/get-blocked-users")) return Json(new { data = new { blockedUserIds = me.Blocked, cursor = (string)null } });
            if (Is(@"POST apis.roblox.com/user-blocking-api/v1/users/(\d+)/block-user")) { me.Blocked.Add(long.Parse(match.Groups[1].Value)); return Json("{}"); }
            if (Is(@"POST apis.roblox.com/user-blocking-api/v1/users/(\d+)/unblock-user")) { me.Blocked.Remove(long.Parse(match.Groups[1].Value)); return Json("{}"); }

            if (Is("POST presence.roblox.com/v1/presence/users"))
                return Json(new
                {
                    userPresences = json["userIds"].Select(id => People.FirstOrDefault(person => person.Id == (long)id)).Where(person => person != null).Select(person => new
                    {
                        userId = person.Id, userPresenceType = person.Presence, lastLocation = person.Presence == 2 ? "Pretend Game" : "Website",
                        placeId = person.Place > 0 ? person.Place : (long?)null, gameId = person.Job
                    })
                });

            // Money

            if (Is(@"GET economy.roblox.com/v1/users/(\d+)/currency")) return Json(new { robux = me.Robux });
            if (Is(@"GET premiumfeatures.roblox.com/v1/users/(\d+)/validate-membership")) return Json("false");

            if (Is(@"GET economy.roblox.com/v2/assets/(\d+)/details"))
            {
                long id = long.Parse(match.Groups[1].Value);
                if (id == 404) return Error(400, "Invalid asset");
                return Json(new { AssetId = id, ProductId = id + 1, Name = $"Thing {id}", PriceInRobux = 25, IsForSale = true, Creator = new { Id = 7, Name = "Maker" } });
            }

            if (Is(@"POST economy.roblox.com/v1/purchases/products/(\d+)"))
            {
                if ((long)json["expectedPrice"] > me.Robux) return Json(new { purchased = false, errorMsg = "Not enough Robux" });
                me.Robux -= (long)json["expectedPrice"];
                Purchased = match.Groups[1].Value;
                return Json(new { purchased = true });
            }

            // Avatars

            if (Is("POST avatar.roblox.com/v1/avatar/.*|POST avatar.roblox.com/v2/avatar/set-body-colors")) return Json(new { success = true });
            if (Is("POST avatar.roblox.com/v2/avatar/set-wearing-assets")) return Json(new { invalidAssets = new object[0], invalidAssetIds = json["assets"].Select(asset => (long)asset["id"]).Where(id => id >= 900), success = true });
            if (Is(@"GET avatar.roblox.com/v2/avatar/users/(\d+)/outfits")) return Json(new { data = Query("paginationToken") == "" ? new[] { new { id = 11, name = "First" }, new { id = 12, name = "Second" } } : new[] { new { id = 13, name = "Third" } }, paginationToken = Query("paginationToken") == "" ? "more" : "" });
            if (Is(@"GET avatar.roblox.com/v3/outfits/(\d+)/details")) return Json(new { id = 11, name = "First", assets = new[] { new { id = 5 }, new { id = 901 } }, bodyColor3s = new { headColor3 = "FFFFFF" }, scale = new { height = 1.0 }, playerAvatarType = "R15" });
            if (Is(@"GET avatar.roblox.com/v2/avatar/users/(\d+)/avatar")) return Json(new { playerAvatarType = "R15", assets = new[] { new { id = 5 } } });

            // Games

            if (Is(@"GET apis.roblox.com/universes/v1/places/(\d+)/universe")) return Json(new { universeId = match.Groups[1].Value == "404" ? null : (long?)long.Parse(match.Groups[1].Value) + 1000 });
            if (Is(@"GET develop.roblox.com/v1/universes/(\d+)/places")) return Json(new { data = new[] { new { id = 1818, name = "Main" }, new { id = 1819, name = "Other" } }, nextPageCursor = (string)null });

            if (Is("GET apis.roblox.com/search-api/omni-search"))
                return Json(new { nextPageToken = "next", searchResults = new[] { new { contents = new[] { new { rootPlaceId = 1818, universeId = 2818, name = "Found", creatorName = "Maker", playerCount = 5, totalUpVotes = 90, totalDownVotes = 10 } } } } });

            if (Is("POST apis.roblox.com/sharelinks/v1/resolve-link"))
                return (string)json["linkId"] switch
                {
                    "old" => Json(new { privateServerInviteData = (object)null }),
                    "wrong" => Json(new { privateServerInviteData = new { status = "Invalid" } }),
                    "ended" => Json(new { privateServerInviteData = new { status = "Expired", universeId = 2818, linkCode = "OFF2" } }),
                    "universe" => Json(new { privateServerInviteData = new { status = "Valid", universeId = 2820, linkCode = "LINK20" } }),
                    _ => Json(new { privateServerInviteData = new { status = "Valid", placeId = 1818, linkCode = "LINK77" } })
                };

            if (Is("GET games.roblox.com/v1/games")) return Json(new { data = new[] { new { rootPlaceId = long.Parse(Query("universeIds")) - 1000 } } });

            if (Is("GET www.roblox.com/games/404")) return Error(404, "Not found");

            if (Is(@"GET www.roblox.com/games/(\d+)"))
            {
                var moved = new HttpResponseMessage(HttpStatusCode.Found) { Content = new StringContent(string.Empty) };
                moved.Headers.Location = new Uri($"/games/{match.Groups[1].Value}/Pretend-Game{query}", UriKind.Relative);
                return moved;
            }

            // Codes that start with OFF belong to servers that were turned off.
            if (Is(@"GET www.roblox.com/games/(\d+)/Pretend-Game"))
            {
                string link = Query("privateServerLinkCode");
                bool works = me != null && !link.StartsWith("OFF");
                return Json((me == null ? string.Empty : $"<meta name=\"user-data\" data-userid=\"{me.Id}\" data-name=\"{me.Name}\">") + $"<div data-private-server-link-code=\"{(works ? link : string.Empty)}\"></div>" +
                    (works ? $"<script>Roblox.GameLauncher.joinPrivateGame({match.Groups[1].Value}, 'aaaaaaaa-1111-2222-3333-bbbbbbbbbbbb', '{link}')</script>" : string.Empty));
            }

            // Servers

            if (Is(@"GET games.roblox.com/v1/games/(\d+)/private-servers")) return Json(new { data = new[] { new { vipServerId = 5, name = "Mine", maxPlayers = 10, playing = 0, accessCode = "aaaaaaaa-1111-2222-3333-bbbbbbbbbbbb", owner = new { id = me.Id, name = me.Name } } }, nextPageCursor = (string)null });

            if (Is(@"GET games.roblox.com/v1/games/(\d+)/servers/Public"))
            {
                int page = string.IsNullOrEmpty(Query("cursor")) ? 0 : int.Parse(Query("cursor"));
                var servers = Enumerable.Range(0, 20).Select(i => new { id = Server(page * 20 + i), maxPlayers = 10, playing = 1 + i % 10, playerTokens = new[] { $"TOKEN{page * 20 + i}" }, fps = 59.9, ping = 80 + i });
                return Json(new { data = servers, nextPageCursor = page < 2 ? (page + 1).ToString() : null });
            }

            if (Is("POST thumbnails.roblox.com/v1/batch"))
                return Json(new { data = JArray.Parse(body).Select(item => new { requestId = (string)item["requestId"], imageUrl = (string)item["token"] == "TOKEN33" ? "https://tr.rbxcdn.com/wanted" : "https://tr.rbxcdn.com/other" }) });

            if (Is("GET thumbnails.roblox.com/v1/users/avatar-headshot")) return Json(new { data = Query("userIds").Split(',').Select(id => new { targetId = long.Parse(id), state = "Completed", imageUrl = "https://tr.rbxcdn.com/wanted" }) });
            if (Is("GET thumbnails.roblox.com/.*")) return Json(new { data = new object[0] });

            if (Is("POST gamejoin.roblox.com/v1/join-game")) return Json(new { status = 2 });
            if (Is("POST gamejoin.roblox.com/v1/join-game-instance"))
                return (string)json["gameId"] == Server(3) ? Json(new { status = 22, message = "Full" }) : Json(new { status = 2, joinScript = new { MachineAddress = "10.0.0.1", ServerPort = 5000, UdmuxEndpoints = new[] { new { Address = "127.0.0.1", Port = 5000 } } } });

            if (Is("GET ip-api.com/json/.*")) return Json(new { city = "Frankfurt", countryCode = "DE" });
            if (Is("GET clientsettingscdn.roblox.com/v2/client-version/WindowsPlayer")) return Json(new { clientVersionUpload = "version-pretend" });

            return null;
        }

        public static string Server(int number) => $"00000000-0000-0000-0000-{number:D12}";
    }
}
