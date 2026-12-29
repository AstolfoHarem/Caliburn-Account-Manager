using Newtonsoft.Json.Linq;
using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;

namespace Caliburn
{
    public enum PresenceType { Offline, Online, InGame, InStudio }

    /// <summary>Where a user is right now, as Roblox tells it.</summary>
    public sealed class Presence
    {
        public long User;
        public PresenceType Type;
        public string Text;
        public long? Place;
        public string Job;

        public bool Joinable => Type == PresenceType.InGame && Place > 0 && !string.IsNullOrWhiteSpace(Job);

        /// <summary>Looks up users. Roblox needs a login for this, so any working account is used when none is given.</summary>
        public static async Task<Dictionary<long, Presence>> Get(IEnumerable<long> users, Account login = null)
        {
            var found = new Dictionary<long, Presence>();
            login ??= Accounts.AnyLogin();
            if (login == null) return found;

            foreach (var part in Ui.Chunks(users.Distinct().ToList(), 50))
            {
                var reply = await Http.Post("https://presence.roblox.com/v1/presence/users", login, new { userIds = part });
                if (!reply.Ok) { Log.Warn($"Presence: {reply.Reason}"); break; }

                foreach (var item in reply.Json?["userPresences"] as JArray ?? new JArray())
                {
                    var presence = new Presence
                    {
                        User = (long)item["userId"],
                        Type = (PresenceType)Math.Min((int?)item["userPresenceType"] ?? 0, 3),
                        Text = (string)item["lastLocation"],
                        Place = (long?)item["placeId"],
                        Job = (string)item["gameId"]
                    };

                    found[presence.User] = presence;
                }
            }

            return found;
        }

        public static async Task<Presence> Get(long user, Account login = null) => (await Get(new[] { user }, login)).TryGetValue(user, out var presence) ? presence : null;

        /// <summary>Refreshes the dots in the list.</summary>
        public static async Task Update(IList<Account> accounts)
        {
            if (accounts.Count == 0 || !Settings.On("General", "ShowPresence")) return;

            var found = await Get(accounts.Select(account => account.UserID));

            foreach (var account in accounts)
                if (found.TryGetValue(account.UserID, out var presence))
                {
                    account.Presence = presence;
                    Accounts.Changed(account);
                }
        }
    }
}
