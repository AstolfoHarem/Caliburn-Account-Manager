using Newtonsoft.Json;
using Newtonsoft.Json.Linq;
using System;
using System.Collections.Generic;
using System.Linq;
using System.Net.Http;
using System.Text.RegularExpressions;
using System.Threading.Tasks;

namespace Caliburn
{
    public enum Session { Unknown, Good, Expired }

    /// <summary>One saved account. The saved names match the original manager, so its files keep working in both.</summary>
    public class Account
    {
        public const string SavedPlace = "SavedPlaceId", SavedJob = "SavedJobId", FavoriteField = "Favorite", NoRefresh = "NoCookieRefresh";
        public const int AliasLimit = 50, DescriptionLimit = 5000;

        private static readonly Random Random = new Random();

        public bool Valid = true;
        public string SecurityToken;
        public string Username;
        public DateTime LastUse;
        public string Alias = string.Empty;
        public string Description = string.Empty;
        public string Password = string.Empty;
        public string Group = "Default";
        public long UserID;
        public Dictionary<string, string> Fields = new Dictionary<string, string>();
        public DateTime LastAttemptedRefresh;
        public string BrowserTrackerID;

        [JsonIgnore] public string CSRFToken;
        [JsonIgnore] public DateTime PinUnlocked;
        [JsonIgnore] public Presence Presence;
        [JsonIgnore] public Session Session;
        [JsonIgnore] public string Launching;

        [JsonIgnore] public string Id => UserID.ToString();
        [JsonIgnore] public string Shown => string.IsNullOrWhiteSpace(Alias) ? Username : Alias;

        public string Field(string name) => Fields != null && Fields.TryGetValue(name, out string value) ? value ?? string.Empty : string.Empty;

        public void SetField(string name, string value)
        {
            Fields ??= new Dictionary<string, string>();

            lock (Accounts.Gate)
                if (string.IsNullOrEmpty(value)) Fields.Remove(name); else Fields[name] = value;
        }

        /// <summary>The number that ties a Roblox window to this account.</summary>
        public string Tracker
        {
            get
            {
                if (string.IsNullOrEmpty(BrowserTrackerID))
                    lock (Random)
                        BrowserTrackerID = Random.Next(100000, 175000).ToString() + Random.Next(100000, 900000);

                return BrowserTrackerID;
            }
        }

        private void Used()
        {
            LastUse = DateTime.Now;
            Session = Session.Good;
            Accounts.LastValid = this;
            Accounts.Changed(this);
        }

        private void Expired()
        {
            Session = Session.Expired;
            Accounts.Changed(this);
        }

        public Problem ExpiredProblem => new Problem($"{Username} is signed out. Log in again to use it");

        // Signing in

        /// <summary>Looks up who a cookie belongs to. Null when Roblox refuses it.</summary>
        public static async Task<Account> FromCookie(string cookie, string json = null)
        {
            var account = new Account { SecurityToken = cookie.Trim() };

            if (string.IsNullOrEmpty(json))
            {
                var reply = await Http.Get("https://users.roblox.com/v1/users/authenticated", account);
                if (reply.Offline || reply.Status == 429) throw new Problem(reply.Reason);
                if (!reply.Ok) return null;
                json = reply.Body;
            }

            if (!(TryParse(json) is JObject data)) return null;

            account.UserID = (long?)(data["id"] ?? data["UserId"]) ?? 0;
            account.Username = (string)(data["name"] ?? data["Name"]);
            account.LastUse = DateTime.Now;
            account.Session = Session.Good;

            return account.UserID > 0 && !string.IsNullOrEmpty(account.Username) ? account : null;
        }

        /// <summary>Asks Roblox whether the saved login still works. Being offline never counts as signed out.</summary>
        public async Task<Session> CheckSession()
        {
            var reply = await Http.Get("https://users.roblox.com/v1/users/authenticated", this);

            if (reply.Ok)
            {
                Session = Session.Good;
                string name = (string)reply.Json?["name"];

                if (!string.IsNullOrEmpty(name) && name != Username)
                {
                    Username = name;
                    Accounts.Save();
                }
            }
            else if (reply.Status == 401)
                Session = Session.Expired;

            Accounts.Changed(this);
            return Session;
        }

        /// <summary>Roblox sometimes hands out a fresh cookie. Keeping it avoids being signed out later.</summary>
        public void Renew(string cookie)
        {
            if (string.IsNullOrEmpty(cookie) || !cookie.StartsWith("_|WARNING") || cookie == SecurityToken) return;

            SecurityToken = cookie;
            CSRFToken = null;
            Accounts.Save();
        }

        public async Task<string> GetTicket()
        {
            var reply = await Http.Post("https://auth.roblox.com/v1/authentication-ticket/", this, new { }, referer: "https://www.roblox.com/games/4924922222/Brookhaven-RP");
            string ticket = reply.Header("rbx-authentication-ticket");

            if (reply.Status == 401)
            {
                Expired();
                throw ExpiredProblem;
            }

            if (string.IsNullOrEmpty(ticket)) throw new Problem($"{Username}: {reply.Reason}");

            Used();
            return ticket;
        }

        /// <summary>Sends a change to Roblox as this account and explains what went wrong if it fails.</summary>
        public async Task<Reply> Do(HttpMethod method, string url, object json = null, IDictionary<string, string> form = null, string referer = "https://www.roblox.com/my/account")
        {
            var reply = await Http.Send(method, url, this, json, form, referer);

            if (reply.Status == 401)
            {
                await CheckSession();
                if (Session == Session.Expired) throw ExpiredProblem;
            }

            if (!reply.Ok) throw new Problem($"{Username}: {reply.Reason}");

            Used();
            return reply;
        }

        // Account settings

        public async Task<bool> PinLocked()
        {
            if (DateTime.Now < PinUnlocked) return false;

            var reply = await Http.Get("https://auth.roblox.com/v1/account/pin", this, "https://www.roblox.com/");
            if (reply.Status == 401) { Expired(); throw ExpiredProblem; }

            return reply.Json is JObject pin && (bool?)pin["isEnabled"] == true && !(((double?)pin["unlockedUntil"] ?? 0) > 0);
        }

        private async Task NeedPin()
        {
            if (await PinLocked()) throw new Problem($"Unlock the PIN of {Username} first");
        }

        public async Task UnlockPin(string pin)
        {
            if (!Regex.IsMatch(pin ?? string.Empty, @"^\d{4}$")) throw new Problem("A PIN has 4 digits");
            if (!await PinLocked()) return;

            var reply = await Do(HttpMethod.Post, "https://auth.roblox.com/v1/account/pin/unlock", form: new Dictionary<string, string> { ["pin"] = pin });
            double seconds = (double?)reply.Json?["unlockedUntil"] ?? 0;

            if (seconds <= 0) throw new Problem("Roblox did not accept this PIN");
            PinUnlocked = DateTime.Now.AddSeconds(seconds);
        }

        public async Task ChangePassword(string current, string next)
        {
            if (string.IsNullOrEmpty(current) || string.IsNullOrEmpty(next)) throw new Problem("Enter the current and the new password");
            await NeedPin();

            var reply = await Do(HttpMethod.Post, "https://auth.roblox.com/v2/user/passwords/change", form: new Dictionary<string, string> { ["currentPassword"] = current, ["newPassword"] = next });

            if (Settings.On("General", "SavePasswords")) Password = next;

            string cookie = reply.Cookie(Http.CookieName);
            if (cookie.Length > 0) Renew(cookie); else await CheckSession();

            Accounts.Save();
            if (Session == Session.Expired) throw new Problem("Password changed. Log in again with the new one");
        }

        public async Task ChangeEmail(string password, string email)
        {
            if (string.IsNullOrEmpty(password) || !Regex.IsMatch(email ?? string.Empty, @"^\S+@\S+\.\S+$")) throw new Problem("Enter the password and the new email");
            await NeedPin();
            await Do(HttpMethod.Post, "https://accountsettings.roblox.com/v1/email", form: new Dictionary<string, string> { ["password"] = password, ["emailAddress"] = email });
        }

        public async Task SetDisplayName(string name)
        {
            if (string.IsNullOrWhiteSpace(name)) throw new Problem("Enter a display name");
            await Do(new HttpMethod("PATCH"), $"https://users.roblox.com/v1/users/{UserID}/display-names", new { newDisplayName = name.Trim() });
        }

        /// <summary>Signs out every other device. Also how an old cookie is renewed.</summary>
        public async Task SignOutOthers()
        {
            await NeedPin();

            var reply = await Do(HttpMethod.Post, "https://auth.roblox.com/v1/logoutfromallsessionsandreauthenticate", new { });
            string cookie = reply.Cookie(Http.CookieName);

            if (cookie.Length > 0) { Renew(cookie); return; }

            await CheckSession();
            if (Session == Session.Expired) throw new Problem($"{Username} was signed out everywhere. Log in again");
        }

        private const string Privacy = "https://apis.roblox.com/user-settings-api/v1/user-settings";

        /// <summary>The current value of a privacy setting and the values Roblox offers this account.</summary>
        public async Task<(string Value, string[] Options)> GetPrivacy(string name)
        {
            var reply = await Http.Get($"{Privacy}/settings-and-options", this, "https://www.roblox.com/my/account");

            if (reply.Status == 401) { await CheckSession(); throw Session == Session.Expired ? ExpiredProblem : new Problem(reply.Reason); }
            if (!(reply.Json?[name] is JObject setting)) throw new Problem(reply.Ok ? "Roblox no longer offers this setting" : reply.Reason);

            string Text(JToken token) => token is JObject item ? Text(item["optionValue"] ?? item["option"] ?? item["value"]) : (string)token;

            var options = (setting["options"] as JArray)?.Select(Text).Where(option => !string.IsNullOrEmpty(option)).Distinct().ToArray() ?? new string[0];
            return (Text(setting["currentValue"]) ?? string.Empty, options);
        }

        public async Task SetPrivacy(string name, string value)
        {
            await NeedPin();
            await Do(HttpMethod.Post, Privacy, new Dictionary<string, string> { [name] = value });
        }

        // Other people

        public static async Task<long> FindUser(string name)
        {
            name = (name ?? string.Empty).Trim().TrimStart('@');
            if (name.Length == 0) throw new Problem("Enter a username");

            var reply = await Http.Post("https://users.roblox.com/v1/usernames/users", null, new { usernames = new[] { name }, excludeBannedUsers = false });
            if (!reply.Ok) throw new Problem(reply.Reason);

            return (long?)(reply.Json?["data"] as JArray)?.FirstOrDefault()?["id"] ?? throw new Problem($"No user is called {name}");
        }

        public async Task AddFriend(string name) => await Do(HttpMethod.Post, $"https://friends.roblox.com/v1/users/{await FindUser(name)}/request-friendship", new { });

        private const string Blocking = "https://apis.roblox.com/user-blocking-api/v1/users";

        private Task<Reply> Block(long user, bool block) => Do(HttpMethod.Post, $"{Blocking}/{user}/{(block ? "block-user" : "unblock-user")}", new { });

        public async Task<List<long>> Blocked()
        {
            var users = new List<long>();
            string cursor = string.Empty;

            do
            {
                var reply = await Http.Get($"{Blocking}/get-blocked-users?count=50&cursor={Uri.EscapeDataString(cursor)}", this);
                if (!reply.Ok) throw new Problem($"{Username}: {reply.Reason}");

                var list = reply.Json?["data"] ?? reply.Json;
                foreach (var user in (list?["blockedUserIds"] ?? list?["blockedUsers"]) as JArray ?? new JArray())
                    users.Add((long)(user is JObject item ? item["userId"] ?? item["blockedUserId"] ?? item["id"] : user));

                cursor = (string)list?["cursor"] ?? string.Empty;
            }
            while (cursor.Length > 0 && users.Count < 5000);

            return users.Distinct().ToList();
        }

        /// <summary>Blocks a user, or unblocks them when they already are. Returns true when now blocked.</summary>
        public async Task<bool> ToggleBlock(string name)
        {
            await NeedPin();

            long user = await FindUser(name);
            bool block = !(await Blocked()).Contains(user);

            await Block(user, block);
            return block;
        }

        public async Task<int> UnblockAll()
        {
            await NeedPin();
            var users = await Blocked();
            int done = 0;

            foreach (long user in users)
            {
                try { await Block(user, false); done++; }
                catch (Problem)
                {
                    await Task.Delay(20000); // Roblox limits how fast this can go
                    await Block(user, false);
                    done++;
                }

                await Task.Delay(250);
            }

            return done;
        }

        // Quick Log In

        public async Task<(string Device, string Location)> EnterCode(string code)
        {
            var reply = await Do(HttpMethod.Post, "https://apis.roblox.com/auth-token-service/v1/login/enterCode", new { code });
            return ((string)reply.Json?["deviceInfo"] ?? "Unknown", (string)reply.Json?["location"] ?? "Unknown");
        }

        public Task ConfirmCode(string code) => Do(HttpMethod.Post, "https://apis.roblox.com/auth-token-service/v1/login/validateCode", new { code });

        // Details

        public async Task<long?> Robux() => (long?)(await Http.Get($"https://economy.roblox.com/v1/users/{UserID}/currency", this)).Json?["robux"];

        public async Task<string> Details()
        {
            var user = Http.Get($"https://users.roblox.com/v1/users/{UserID}", this);
            var email = Http.Get("https://accountsettings.roblox.com/v1/email", this);
            var premium = Http.Get($"https://premiumfeatures.roblox.com/v1/users/{UserID}/validate-membership", this);
            var robux = Robux();

            await Task.WhenAll(user, email, premium, robux);

            var info = user.Result.Json as JObject;
            string age = DateTime.TryParse((string)info?["created"], out var created) ? $"{(DateTime.UtcNow - created.ToUniversalTime()).TotalDays:F1}" : "UNKNOWN";

            return string.Join(Environment.NewLine,
                $"Username: {Username}",
                $"UserId: {UserID}",
                $"Robux: {robux.Result?.ToString() ?? "UNKNOWN"}",
                $"Account Age: {age}",
                $"Email Status: {email.Result.Body}",
                $"User Info: {info}",
                $"Other: {{\"IsPremium\": {(premium.Result.Ok ? premium.Result.Body : "null")}}}",
                $"Fields: {JsonConvert.SerializeObject(Fields)}",
                string.Empty);
        }

        private static JToken TryParse(string json)
        {
            try { return JToken.Parse(json); }
            catch (JsonException) { return null; }
        }
    }
}
