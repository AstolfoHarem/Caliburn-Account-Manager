using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace Caliburn
{
    /// <summary>Account Control: join the same server, follow one account, limit windows and relaunch.</summary>
    public static class AccountControl
    {
        private static readonly Dictionary<long, DateTime> LastRelaunch = new Dictionary<long, DateTime>();
        private static readonly SemaphoreSlim Joining = new SemaphoreSlim(1);
        private static DateTime NextLimit, NextFollow, NextRelaunch;
        private static int Following, Relaunching;
        private static string FollowSource = string.Empty;
        private static Presence FollowServer;
        private static string LastStatus;

        private static string Get(string name) => Settings.Get("AccountControl", name);
        private static bool On(string name) => Settings.On("AccountControl", name);

        private static void Status(string text)
        {
            if (text == LastStatus) return;
            LastStatus = text;
            Ui.Push("control", new { status = text });
        }

        private static List<Account> Targets(Account source)
        {
            var ids = new HashSet<string>(Get("SyncTargets").Split(','));
            return Accounts.All.Where(account => ids.Contains(account.Id) && account != source).ToList();
        }

        // Which server

        /// <summary>
        /// Where accounts of this PC are playing. Their own Roblox logs are the quickest source;
        /// after that each account is asked about itself, since its privacy settings may hide it from others.
        /// </summary>
        public static async Task<Dictionary<long, Presence>> Find(IList<Account> accounts)
        {
            var running = accounts.Where(Launcher.Running).Select(account => account.UserID);
            var found = await Task.Run(() => FromLogs(running));

            var rest = accounts.Where(account => !found.ContainsKey(account.UserID) && account.Session != Session.Expired).ToList();

            foreach (var presence in await Presence.Get(rest.Select(account => account.UserID)))
                if (presence.Value.Joinable) found[presence.Key] = presence.Value;

            foreach (var account in rest.Where(account => !found.ContainsKey(account.UserID)))
                if (await Presence.Get(account.UserID, account) is Presence own) found[account.UserID] = own;

            return found;
        }

        private static readonly Regex Join = new Regex("! Joining game '([0-9a-fA-F-]{36})' place ([0-9]+)", RegexOptions.Compiled);
        private static readonly Regex User = new Regex(@"userid:(\d+)", RegexOptions.Compiled | RegexOptions.IgnoreCase);

        public static Dictionary<long, Presence> FromLogs(IEnumerable<long> users)
        {
            var wanted = new HashSet<long>(users);
            var found = new Dictionary<long, Presence>();
            string folder = Path.Combine(Paths.RobloxData, "logs");
            if (wanted.Count == 0 || !Directory.Exists(folder)) return found;

            foreach (var log in new DirectoryInfo(folder).GetFiles("*_Player_*_last.log").OrderByDescending(file => file.LastWriteTimeUtc).Take(64))
            {
                if (wanted.All(found.ContainsKey)) break;

                var inside = new Dictionary<long, Presence>();
                long place = 0;
                string job = null;

                try
                {
                    using var reader = new StreamReader(new FileStream(log.FullName, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete));

                    for (string line; (line = reader.ReadLine()) != null;)
                    {
                        var join = Join.Match(line);
                        if (join.Success) { job = join.Groups[1].Value; place = long.Parse(join.Groups[2].Value); continue; }
                        if (job == null) continue;

                        var user = User.Match(line);
                        if (user.Success && long.TryParse(user.Groups[1].Value, out long id) && wanted.Contains(id))
                            inside[id] = new Presence { User = id, Type = PresenceType.InGame, Place = place, Job = job };
                    }
                }
                catch (IOException) { }
                catch (UnauthorizedAccessException) { }

                foreach (var entry in inside.Where(entry => !found.ContainsKey(entry.Key))) found[entry.Key] = entry.Value;
            }

            return found;
        }

        /// <summary>The accounts that are in a server others could join.</summary>
        public static async Task<object> Sources()
        {
            var accounts = Accounts.All;
            var found = await Find(accounts);
            var live = accounts.Where(account => found.TryGetValue(account.UserID, out var presence) && presence.Joinable).ToList();

            foreach (var account in live) { account.Presence = Merge(account.Presence, found[account.UserID]); Accounts.Changed(account); }
            return live.OrderBy(account => account.Username).Select(account => new { id = account.Id, place = found[account.UserID].Place?.ToString(), job = found[account.UserID].Job });
        }

        private static Presence Merge(Presence old, Presence now)
        {
            now.Text ??= old != null && old.Place == now.Place ? old.Text : null;
            return now;
        }

        // Join the same server

        public static async Task<object> JoinSource()
        {
            var source = Accounts.Need(Get("SyncSource"));
            var targets = Targets(source);
            if (targets.Count == 0) throw new Problem("Pick the accounts that should join");
            CheckMulti();

            var found = await Find(new[] { source });
            if (!found.TryGetValue(source.UserID, out var server) || !server.Joinable) throw new Problem($"{source.Username} is not in a server others can join");

            await Joining.WaitAsync();
            try { return await Send(targets, server); }
            finally { Joining.Release(); }
        }

        private static void CheckMulti()
        {
            if (!Settings.On("General", "EnableMultiRbx")) throw new Problem("Turn on Multi Roblox in Settings first");
            if (!MultiRoblox.Update()) throw new Problem($"Multi Roblox is not on. {MultiRoblox.Reason}");
        }

        private static async Task<object> Send(List<Account> targets, Presence server)
        {
            int started = 0, finished = 0;
            var failed = new List<object>();

            // Half a second apart: Windows drops links that arrive all at once.
            await Task.WhenAll(targets.Select(async (account, index) =>
            {
                await Task.Delay(index * 500);
                string problem = null;

                try { await Launcher.Launch(account, new Destination { Place = server.Place.Value, Job = server.Job }, closeLast: false); }
                catch (Problem error) { problem = error.Message; }

                lock (failed)
                {
                    if (problem == null) started++; else failed.Add(new { id = account.Id, user = account.Username, problem });
                    Status($"Sent {++finished} of {targets.Count}");
                }
            }));

            return new { started, failed };
        }

        // Timers

        public static void Tick(List<Player> players)
        {
            var now = DateTime.Now;

            if (now >= NextLimit) { NextLimit = now.AddSeconds(2); Limit(players); }

            if (now >= NextFollow)
            {
                NextFollow = now.AddSeconds(5);
                if (On("PersistenceFollow") && Interlocked.CompareExchange(ref Following, 1, 0) == 0)
                    Ui.Background("Follow", async () => { try { await Follow(); } finally { Following = 0; } });
                else if (!On("PersistenceFollow")) FollowServer = null;
            }

            if (now >= NextRelaunch)
            {
                NextRelaunch = now.AddSeconds(10);
                if (On("AutoRelaunch") && Interlocked.CompareExchange(ref Relaunching, 1, 0) == 0)
                    Ui.Background("Relaunch", async () => { try { await Relaunch(); } finally { Relaunching = 0; } });
            }
        }

        private static void Limit(List<Player> players)
        {
            if (On("AutoMinimize"))
                foreach (var player in players) Players.Minimize(player);

            int limit = (int)Settings.Number("AccountControl", "MaximumInstances", 0, 100);

            if (On("AutoCloseExcess") && limit > 0)
                foreach (var player in players.OrderByDescending(player => player.Started).Take(Math.Max(players.Count - limit, 0)))
                    Players.Kill(player, $"more than {limit} windows");
        }

        /// <summary>Sends the picked accounts along whenever the source account changes servers.</summary>
        private static async Task Follow()
        {
            var source = Accounts.Find(Get("SyncSource"));
            if (source == null) { Status("Pick an account to follow"); return; }

            if (FollowSource != source.Id) { FollowSource = source.Id; FollowServer = null; }

            var found = await Find(new[] { source });
            if (!found.TryGetValue(source.UserID, out var server) || !server.Joinable) { Status($"Waiting for {source.Username} to join a server"); return; }

            if (FollowServer == null) { FollowServer = server; Status($"Following {source.Username}"); return; }
            if (FollowServer.Place == server.Place && string.Equals(FollowServer.Job, server.Job, StringComparison.OrdinalIgnoreCase)) return;

            var targets = Targets(source);
            if (targets.Count == 0) { FollowServer = server; Status("No accounts are picked to follow"); return; }

            if (!Joining.Wait(0)) return;

            try
            {
                CheckMulti();
                FollowServer = server;
                Log.Info($"{source.Username} moved to place {server.Place}, sending {targets.Count}");
                await Send(targets, server);
                Status($"{source.Username} moved. Sent {Ui.Plural(targets.Count, "account")}");
            }
            catch (Problem problem) { Status(problem.Message); }
            finally { Joining.Release(); }
        }

        /// <summary>Starts the picked accounts again when they are no longer in a game.</summary>
        private static async Task Relaunch()
        {
            var destination = Destination.PlaceIn(Get("RelaunchPlaceId")) == null ? null : await Destination.Parse(Get("RelaunchPlaceId"), Get("RelaunchJobId"));
            if (destination == null) { Ui.Push("control", new { relaunch = "Enter a Place ID to relaunch into" }); return; }

            var accounts = Targets(null);
            if (accounts.Count == 0) { Ui.Push("control", new { relaunch = "Pick the accounts to relaunch" }); return; }

            var found = await Find(accounts);
            double wait = Settings.Number("AccountControl", "RelaunchDelay", 10, 3600);
            int started = 0;

            foreach (var account in accounts)
            {
                if (found.TryGetValue(account.UserID, out var presence) && presence.Type == PresenceType.InGame) continue;
                if (account.Session == Session.Expired) continue;
                if (LastRelaunch.TryGetValue(account.UserID, out var last) && (DateTime.Now - last).TotalSeconds < wait) continue;

                LastRelaunch[account.UserID] = DateTime.Now;

                try { await Launcher.Launch(account, destination); started++; }
                catch (Problem problem) { Log.Warn(problem.Message); }
            }

            Ui.Push("control", new { relaunch = started > 0 ? $"Relaunched {Ui.Plural(started, "account")} at {DateTime.Now:t}" : $"Everyone is in a game. Checked at {DateTime.Now:t}" });
        }
    }
}
