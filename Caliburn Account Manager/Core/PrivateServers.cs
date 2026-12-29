using Newtonsoft.Json.Linq;
using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Linq;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace Caliburn
{
    /// <summary>Finds out whether the saved private servers can still be joined.</summary>
    public static class PrivateServers
    {
        public const string Active = "active", Inactive = "inactive", Invalid = "invalid";

        /// <summary>The favorites that are being checked right now.</summary>
        public static readonly ConcurrentDictionary<string, bool> Checking = new ConcurrentDictionary<string, bool>();

        private static readonly SemaphoreSlim AtOnce = new SemaphoreSlim(3);
        private static readonly TimeSpan Fresh = TimeSpan.FromMinutes(30);

        /// <summary>Checks the given favorites, or all of them. Without "again" the ones that were checked a short while ago are left out.</summary>
        public static async Task<object> Check(ICollection<string> ids, bool again)
        {
            long old = DateTimeOffset.UtcNow.Subtract(Fresh).ToUnixTimeMilliseconds();
            var wanted = Places.PrivateFavorites().Where(place => (ids == null || ids.Contains(place.id)) && (again || place.looked < old) && Checking.TryAdd(place.id, true)).ToList();
            if (wanted.Count == 0) return new { looked = 0, failed = 0, problem = (string)null };

            Places.Push();
            string problem = null;
            int failed = 0;

            await Task.WhenAll(wanted.Select(async place =>
            {
                await AtOnce.WaitAsync();

                try
                {
                    var (state, code) = await Look(place);
                    await Places.Found(place.id, state, code);
                }
                catch (Problem reason)
                {
                    // Nothing is known, so what was found before stays.
                    Interlocked.Increment(ref failed);
                    problem = reason.Message;
                }
                finally
                {
                    AtOnce.Release();
                    Checking.TryRemove(place.id, out _);
                    Places.Push();
                }
            }));

            if (failed > 0) Log.Warn($"Private servers: {failed} could not be checked. {problem}");
            return new { looked = wanted.Count - failed, failed, problem };
        }

        private static List<Account> Logins(int most)
        {
            var first = Accounts.AnyLogin() ?? throw new Problem("Private servers can only be checked with a signed in account");
            return new[] { first }.Concat(Accounts.All.Where(account => account != first && account.Session != Session.Expired).OrderByDescending(account => account.LastUse)).Take(most).ToList();
        }

        /// <summary>A problem is thrown when Roblox gave no clear answer.</summary>
        private static async Task<(string State, string Code)> Look(Place place)
        {
            var (share, link, access) = Destination.CodesIn(place.server);
            if (share.Length > 0) return await LookAtShare(share);
            if (link.Length > 0) return (await LookAtLink(place.placeId, link), null);
            if (access.Length > 0) return (await LookInLists(place.placeId, access), null);
            return (Invalid, null);
        }

        private static async Task<(string, string)> LookAtShare(string share)
        {
            var reply = await Destination.AskShare(share, "Server", Logins(1)[0]);
            if (reply.Status == 400 || reply.Status == 404) return (Invalid, null);
            if (!reply.Ok) throw new Problem(reply.Reason);

            if (!(reply.Json?["privateServerInviteData"] is JObject server)) return (Invalid, null);

            string status = (string)server["status"];
            return (status == "Invalid" ? Invalid : status == "Expired" ? Inactive : Active, (string)server["linkCode"]);
        }

        /// <summary>The game's page repeats the link code when the signed in user can use it.</summary>
        private static async Task<string> LookAtLink(long placeId, string link)
        {
            bool refused = false;
            string problem = null;

            foreach (var login in Logins(3))
            {
                var reply = await new Destination { Place = placeId, LinkCode = link }.OpenPage(login);
                if (reply.Status == 404) return Invalid;
                if (!reply.Ok) { problem = reply.Reason; continue; }

                var repeated = Regex.Match(reply.Body, "data-private-server-link-code=\"([^\"]*)\"");
                if (repeated.Success && repeated.Groups[1].Value.Length > 0 || Destination.AccessCodeIn(reply.Body).Length > 0) return Active;

                if (repeated.Success && Regex.IsMatch(reply.Body, $"data-userid=\"?{login.UserID}\\b")) refused = true;
                else problem = "Roblox did not say whether the link works";
            }

            return refused ? Inactive : throw new Problem(problem);
        }

        /// <summary>Servers saved from the list have no link. They work as long as one account still has them in its list.</summary>
        private static async Task<string> LookInLists(long placeId, string access)
        {
            foreach (var login in Logins(20))
            {
                string cursor = string.Empty;

                do
                {
                    var reply = await Http.Get($"https://games.roblox.com/v1/games/{placeId}/private-servers?limit=100&sortOrder=Asc&cursor={Uri.EscapeDataString(cursor)}", login);
                    if (reply.Status == 400 || reply.Status == 404) return Invalid;
                    if (!reply.Ok) throw new Problem(reply.Reason);

                    if ((reply.Json?["data"] as JArray ?? new JArray()).Any(server => string.Equals((string)server["accessCode"], access, StringComparison.OrdinalIgnoreCase))) return Active;
                    cursor = (string)reply.Json?["nextPageCursor"] ?? string.Empty;
                }
                while (cursor.Length > 0);
            }

            return Inactive;
        }
    }
}
