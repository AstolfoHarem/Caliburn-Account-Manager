using Newtonsoft.Json.Linq;
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net.Http;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace Caliburn
{
    /// <summary>Where to go: a game, one server of it, a private server, or wherever a user is.</summary>
    public sealed class Destination
    {
        public long Place;
        public string Job = string.Empty;
        public long Follow;
        public string LinkCode = string.Empty, AccessCode = string.Empty;

        public bool Private => LinkCode.Length > 0 || AccessCode.Length > 0;

        /// <summary>Reads what was typed: a number, a game link, the name of a recent game, a server, a private server link or a share link.</summary>
        public static async Task<Destination> Parse(string place, string job, Account login = null)
        {
            place = (place ?? string.Empty).Trim();
            job = (job ?? string.Empty).Trim();

            var result = new Destination();

            foreach (string text in new[] { job, place })
            {
                var share = Regex.Match(text, ShareLink, RegexOptions.IgnoreCase);
                if (!share.Success) continue;

                await result.OpenShare(share.Groups[1].Value, share.Groups[2].Value, login);
                return result;
            }

            if (Regex.IsMatch(place, "privateServerLinkCode=", RegexOptions.IgnoreCase) && !Regex.IsMatch(job, "privateServerLinkCode=", RegexOptions.IgnoreCase)) job = place;

            result.Place = PlaceIn(job) ?? PlaceIn(place) ?? Places.RecentByName(place) ?? throw new Problem("Enter a Place ID or a game link");

            var link = Regex.Match(job, PrivateLink, RegexOptions.IgnoreCase);

            if (link.Success) result.LinkCode = link.Groups[1].Value;
            else if (job.StartsWith("VIP:", StringComparison.OrdinalIgnoreCase)) result.AccessCode = job.Substring(4).Trim();
            else if (job.Length > 0)
            {
                var server = Regex.Match(job, @"[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}");
                result.Job = server.Success ? server.Value : throw new Problem("This is not a Job ID or a private server link");
            }

            return result;
        }

        public static long? PlaceIn(string text)
        {
            var match = Regex.Match(text ?? string.Empty, @"^\s*(\d{1,19})\s*$|/games/(\d+)|\bplaceId=(\d+)", RegexOptions.IgnoreCase);
            return match.Success && long.TryParse(match.Groups.Cast<Group>().Skip(1).First(group => group.Success).Value, out long place) && place > 0 ? place : (long?)null;
        }

        private const string ShareLink = @"roblox\.com/(?:[a-z\-]+/)?share(?:-links)?\?(?=.*\bcode=([\w\-]+))(?=.*\btype=(\w+))";
        private const string PrivateLink = @"(?:privateServerLinkCode|linkCode)=([\w\-]+)";

        private static string Code(string text, string pattern) => Regex.Match(text ?? string.Empty, pattern, RegexOptions.IgnoreCase) is Match match && match.Success ? match.Groups[1].Value : string.Empty;

        /// <summary>The code of a share link, of a private server link, or an access code. Empty when the text has none.</summary>
        public static (string Share, string Link, string Access) CodesIn(string text)
        {
            text = (text ?? string.Empty).Trim();
            return (Code(text, ShareLink), Code(text, PrivateLink), text.StartsWith("VIP:", StringComparison.OrdinalIgnoreCase) ? text.Substring(4).Trim() : string.Empty);
        }

        /// <summary>Asks Roblox what is behind a share link.</summary>
        public static Task<Reply> AskShare(string code, string type, Account login) =>
            Http.Post("https://apis.roblox.com/sharelinks/v1/resolve-link", login ?? Accounts.AnyLogin() ?? throw new Problem("Share links need a signed in account"), new { linkId = code, linkType = type });

        private async Task OpenShare(string code, string type, Account login)
        {
            var reply = await AskShare(code, type, login);
            if (!reply.Ok) throw new Problem(reply.Reason);

            var server = reply.Json?["privateServerInviteData"] as JObject;
            var game = (reply.Json?["experienceInviteData"] ?? reply.Json?["experienceDetailsInviteData"]) as JObject;

            switch ((string)server?["status"])
            {
                case "Expired": throw new Problem("This private server is inactive");
                case "Invalid": throw new Problem("This private server link is invalid");
            }

            Place = (long?)(server?["placeId"] ?? game?["placeId"]) ?? 0;
            LinkCode = (string)server?["linkCode"] ?? string.Empty;
            Job = (string)game?["instanceId"] ?? string.Empty;

            // Some links only tell the universe. Its first place is where Roblox goes.
            if (Place <= 0 && (long?)(server?["universeId"] ?? game?["universeId"]) is long universe && universe > 0) Place = await Places.Root(universe);

            if (Place <= 0) throw new Problem("This share link has expired or is not for a game");
        }

        /// <summary>The page of a game, opened with the private server link.</summary>
        public async Task<Reply> OpenPage(Account account)
        {
            string url = $"https://www.roblox.com/games/{Place}?privateServerLinkCode={LinkCode}";
            Reply reply = null;

            for (int hop = 0; hop < 4; hop++)
            {
                reply = await Http.Get(url, account, "https://www.roblox.com/games/4924922222/Brookhaven-RP");
                if (reply.Status < 300 || reply.Status >= 400 || !Uri.TryCreate(new Uri(url), reply.Header("Location"), out var next) || next.Scheme != "https" || !Http.IsRoblox(next.Host)) break;
                url = next.ToString();
            }

            return reply;
        }

        public static string AccessCodeIn(string page) => Code(page, @"joinPrivateGame\(\d+\,\s*'(\w+\-\w+\-\w+\-\w+\-\w+)'");

        /// <summary>The access code is written on the game's page, for people who may join. Without it the link code is enough.</summary>
        public async Task FindAccessCode(Account account)
        {
            if (LinkCode.Length > 0 && AccessCode.Length == 0) AccessCode = AccessCodeIn((await OpenPage(account)).Body);
        }

        public string Url(string tracker)
        {
            const string launcher = "https://assetgame.roblox.com/game/PlaceLauncher.ashx?request=";

            if (Private) return $"{launcher}RequestPrivateGame&browserTrackerId={tracker}&placeId={Place}{(AccessCode.Length > 0 ? $"&accessCode={AccessCode}" : string.Empty)}{(LinkCode.Length > 0 ? $"&linkCode={LinkCode}" : string.Empty)}";
            if (Follow > 0) return $"{launcher}RequestFollowUser&browserTrackerId={tracker}&userId={Follow}";

            string teleport = Settings.On("General", "IsTeleport") ? "&isTeleport=true" : string.Empty;
            return $"{launcher}RequestGame{(Job.Length > 0 ? "Job" : string.Empty)}&browserTrackerId={tracker}&placeId={Place}{(Job.Length > 0 ? $"&gameId={Job}" : string.Empty)}&isPlayTogetherGame=false{teleport}";
        }

        public Destination Copy() => (Destination)MemberwiseClone();
    }

    /// <summary>Starts Roblox for one or many accounts.</summary>
    public static class Launcher
    {
        private static CancellationTokenSource Queue;
        private static readonly SemaphoreSlim Preparing = new SemaphoreSlim(1);
        private static HashSet<string> RunningTrackers = new HashSet<string>();

        /// <summary>Opens a link or a program. Tests replace this so Roblox never really starts.</summary>
        public static Action<ProcessStartInfo> Start = info => Process.Start(info)?.Dispose();

        /// <summary>The installed Roblox version, or the one typed into the arguments window.</summary>
        public static string Version = string.Empty;

        public static bool Running(Account account) => !string.IsNullOrEmpty(account.BrowserTrackerID) && RunningTrackers.Contains(account.BrowserTrackerID);
        public static bool Busy => Queue != null;

        public static void Watch(IEnumerable<Player> players)
        {
            var now = new HashSet<string>(players.Select(player => player.Tracker).Where(tracker => tracker.Length > 0));
            var before = RunningTrackers;
            if (now.SetEquals(before)) return;

            RunningTrackers = now;

            foreach (var account in Accounts.All.Where(account => !string.IsNullOrEmpty(account.BrowserTrackerID) && now.Contains(account.BrowserTrackerID) != before.Contains(account.BrowserTrackerID)))
                Accounts.Changed(account);
        }

        public static void Cancel() => Queue?.Cancel();

        /// <summary>Starts accounts one after another and tells the window how far it is.</summary>
        public static async Task<object> LaunchAll(IList<Account> accounts, Func<Account, Destination> destination)
        {
            Cancel();

            var stop = Queue = new CancellationTokenSource();
            var failed = new List<object>();
            int started = 0;

            foreach (var account in accounts) Show(account, "waiting");

            try
            {
                for (int i = 0; i < accounts.Count && !stop.IsCancellationRequested; i++)
                {
                    var account = accounts[i];
                    Show(account, "starting");
                    Ui.Push("launch", new { done = i, total = accounts.Count, id = account.Id, user = account.Username });

                    try
                    {
                        await Launch(account, destination(account));
                        started++;

                        if (i + 1 < accounts.Count)
                        {
                            if (Settings.On("General", "AsyncJoin")) await WaitForWindow(account, stop.Token);
                            else await Task.Delay(TimeSpan.FromSeconds(Settings.Number("General", "AccountJoinDelay", 0, 3600)), stop.Token);
                        }
                    }
                    catch (Problem problem) { failed.Add(new { id = account.Id, user = account.Username, problem = problem.Message }); }
                    finally { Show(account, null); }
                }
            }
            catch (OperationCanceledException) { }
            finally
            {
                foreach (var account in accounts) Show(account, null);
                Ui.Push("launch", new { done = accounts.Count, total = accounts.Count, finished = true });
                if (Queue == stop) Queue = null;
            }

            return new { started, failed, stopped = stop.IsCancellationRequested };
        }

        private static void Show(Account account, string state)
        {
            if (account.Launching == state) return;
            account.Launching = state;
            Accounts.Changed(account);
        }

        /// <summary>The next account can go as soon as this one has its window.</summary>
        private static async Task WaitForWindow(Account account, CancellationToken stop)
        {
            for (var until = DateTime.Now.AddSeconds(60); DateTime.Now < until; await Task.Delay(300, stop))
                if (Players.Of(account).Any(player => player.Window != IntPtr.Zero)) return;
        }

        public static async Task Launch(Account account, Destination destination, bool closeLast = true)
        {
            destination = destination.Copy();

            await Preparing.WaitAsync();
            try { ClientSettings.Apply(); }
            catch (Exception error) { Log.Error("Client settings could not be written", error); }
            finally { Preparing.Release(); }

            string tracker = account.Tracker;

            if (destination.Job.Length == 0 && destination.Follow == 0 && !destination.Private && Settings.On("General", "ShuffleJobId"))
                destination.Job = await Servers.Shuffle(destination.Place) ?? string.Empty;

            if (destination.Private)
            {
                await destination.FindAccessCode(account);
                await CheckPrivateServers(account);
            }

            string ticket = await account.GetTicket();

            if (closeLast && Settings.On("General", "AutoCloseLastProcess"))
                foreach (var player in Players.Of(account))
                    await Players.Close(player);

            await MultiRoblox.Prepare();

            string url = destination.Url(tracker);
            ProcessStartInfo info;

            if (Settings.On("General", "UseOldJoin"))
            {
                string folder = ClientSettings.RobloxFolder(Version) ?? ClientSettings.RobloxFolder() ?? throw new Problem("Roblox was not found. Install it first");
                info = new ProcessStartInfo(Path.Combine(folder, "RobloxPlayerBeta.exe"), $"--app -t {ticket} -j \"{url}\" -b {tracker} --launchtime={Now} --rloc en_us --gloc en_us") { UseShellExecute = false, WorkingDirectory = folder };
            }
            else
                info = new ProcessStartInfo(Link(ticket, url, tracker)) { UseShellExecute = true };

            try { await Task.Run(() => Start(info)); }
            catch (Exception error) when (error is System.ComponentModel.Win32Exception || error is FileNotFoundException)
            {
                Log.Error($"{account.Username} could not be started", error);
                throw new Problem("Roblox could not be started. Try installing it again");
            }

            Log.Info($"Started {account.Username} for place {destination.Place}{(destination.Follow > 0 ? $", following {destination.Follow}" : string.Empty)} {destination.Job}");
            Accounts.Save();

            Ui.Background("Window position", () => Players.RestorePosition(account));
        }

        private static long Now => DateTimeOffset.UtcNow.ToUnixTimeMilliseconds();

        public static string Link(string ticket, string url, string tracker) =>
            $"roblox-player:1+launchmode:{(url == null ? "app" : "play")}+gameinfo:{ticket}+launchtime:{Now}{(url == null ? string.Empty : $"+placelauncherurl:{Uri.EscapeDataString(url)}")}+browsertrackerid:{tracker}+robloxLocale:en_us+gameLocale:en_us+channel:+LaunchExp:InApp";

        /// <summary>Offers to change the setting that would stop an account from joining a private server.</summary>
        private static async Task CheckPrivateServers(Account account)
        {
            try
            {
                var (value, options) = await account.GetPrivacy("privateServerPrivacy");
                string everyone = options.FirstOrDefault(option => Regex.IsMatch(option, "^(all|everyone)", RegexOptions.IgnoreCase));

                if (value.Length == 0 || everyone == null || value == everyone) return;

                if (await Ui.Ask("Private servers", $"The privacy settings of {account.Username} may stop it from joining private servers. Allow everyone to invite it?", "Change", "Leave", icon: "lock"))
                    await account.SetPrivacy("privateServerPrivacy", everyone);
            }
            catch (Problem problem) { Log.Warn($"Private server setting: {problem.Message}"); }
        }

        /// <summary>Whether a user can be followed into a game right now.</summary>
        public static async Task<Destination> FollowUser(string name)
        {
            long user = await Account.FindUser(name);
            var presence = await Presence.Get(user);

            if ((presence == null || presence.Type != PresenceType.InGame || !(presence.Place > 0)) && !await Ui.Ask("Not in a game", $"{name} is not in a game or has joins turned off. Try to join anyway?", "Join", "Cancel", icon: "user"))
                throw new OperationCanceledException();

            return new Destination { Follow = user };
        }

        public static async Task LoadVersion()
        {
            var reply = await Http.Get("https://clientsettingscdn.roblox.com/v2/client-version/WindowsPlayer");
            if (!reply.Ok) reply = await Http.Get("https://clientsettings.roblox.com/v1/client-version/WindowsPlayer");
            if (Version.Length == 0) Version = (string)reply.Json?["clientVersionUpload"] ?? string.Empty;
        }
    }
}
