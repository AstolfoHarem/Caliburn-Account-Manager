using Newtonsoft.Json;
using Newtonsoft.Json.Linq;
using Sodium;
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net.Http;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using static Caliburn.Tests.Runner;

namespace Caliburn.Tests
{
    public static class Checks
    {
        private static void Set(string section, string name, string value) => Settings.Set(section, name, value);
        private static JObject Of(object value) => JObject.FromObject(value);
        private static int Asked(string part) { lock (Roblox.Seen) return Roblox.Seen.Count(url => url.Contains(part)); }

        private static async Task<List<Account>> Fresh(params string[] names)
        {
            foreach (var process in Process.GetProcessesByName(Runner.Player)) try { process.Kill(); process.WaitForExit(2000); } catch { }

            Accounts.Remove(Accounts.All.Select(account => account.Id).ToList());
            Roblox.People.Clear();
            lock (Roblox.Seen) { Roblox.Seen.Clear(); Roblox.Bodies.Clear(); }
            lock (Events) Events.Clear();
            lock (Answers) Answers.Clear();
            lock (Questions) Questions.Clear();
            lock (Started) Started.Clear();
            Roblox.Offline = false;
            Roblox.LimitNext = 0;

            Set("General", "AccountJoinDelay", "0");
            Set("General", "EnableMultiRbx", "false");

            for (int i = 0; i < names.Length; i++) await Accounts.Add(Roblox.Add(100 + i, names[i]).Cookie, "Password1");
            return Accounts.All;
        }

        public static async Task Files()
        {
            // The password format written by the original manager, made with its own steps.
            const string json = "[{\"Valid\":true,\"SecurityToken\":\"old\",\"Username\":\"OldUser\",\"LastUse\":\"2026-01-02T03:04:05\",\"Group\":\"2 Farm\",\"UserID\":77,\"Fields\":{\"SavedPlaceId\":\"1818\"},\"LastAttemptedRefresh\":\"0001-01-01T00:00:00\",\"BrowserTrackerID\":\"123\",\"Alias\":\"Alt\",\"Description\":\"Text\",\"Password\":\"secret\"}]";
            byte[] hash = Cryptography.Hash("test1234"), salt = PasswordHash.ArgonGenerateSalt(), nonce = SecretBox.GenerateNonce();
            byte[] key = PasswordHash.ArgonHashBinary(hash, salt, PasswordHash.StrengthArgon.Moderate, 32);
            byte[] old = System.Text.Encoding.ASCII.GetBytes("Roblox Account Manager created by ".PadRight(64, '.')).Concat(salt).Concat(nonce).Concat(SecretBox.Create(json, nonce, key)).ToArray();

            Check("reads a password file of the original", Cryptography.Unlock(old, hash) == json);
            Check("reads its own password file", Cryptography.Unlock(Cryptography.Lock("ünïcode ✨", hash), hash) == "ünïcode ✨");
            Check("reads its own Windows file", Cryptography.Read(Cryptography.Protect("[]")) == "[]");

            string folder = Path.Combine(Folder, "other");
            Directory.CreateDirectory(folder);
            File.WriteAllBytes(Path.Combine(folder, "AccountData.json"), old);
            File.WriteAllText(Path.Combine(folder, "FavoriteGames.json"), "[{\"Details\":{\"placeId\":1818,\"name\":\"Old favorite\"},\"PrivateServer\":\"\"}]");
            File.WriteAllText(Path.Combine(folder, "RecentGames.json"), "[{\"Details\":{\"placeId\":1819,\"name\":\"Old recent\"},\"ImageUrl\":\"\"}]");

            await Fresh();
            Check("asks for the password of another manager", (bool)Of(Accounts.Import(folder, null))["locked"]);
            await Refused("refuses a wrong password", "Wrong password", async () => { await Task.Yield(); Accounts.Import(folder, "wrong"); });
            var result = Of(Accounts.Import(folder, "test1234"));
            var account = Accounts.Find("77");
            Check("imports accounts and favorites", (int)result["added"] == 1 && (int)result["games"] == 1, result);
            Check("keeps every value", account.Username == "OldUser" && account.Alias == "Alt" && account.Password == "secret" && account.Group == "2 Farm" && account.Field("SavedPlaceId") == "1818" && account.BrowserTrackerID == "123");
            Check("leaves the other folder alone", File.ReadAllBytes(Path.Combine(folder, "AccountData.json")).SequenceEqual(old) && Directory.GetFiles(folder).Length == 3);
            Check("imports twice without copies", (int)Of(Accounts.Import(folder, "test1234"))["added"] == 0 && Accounts.Count == 1);

            Accounts.Protect("abcd", null);
            Check("locks with a password", Cryptography.HasPassword(File.ReadAllBytes(Paths.Accounts)));
            await Refused("asks for the current password", "Wrong password", async () => { await Task.Yield(); Accounts.Protect("", "nope"); });
            Accounts.Load();
            Check("starts locked", Accounts.Status == Accounts.State.Locked);
            Accounts.SaveNow();
            Check("never overwrites a locked file", Cryptography.HasPassword(File.ReadAllBytes(Paths.Accounts)));
            await Refused("does not open with a wrong password", "Wrong password", async () => { await Task.Yield(); Accounts.Unlock("wrong"); });
            Accounts.Unlock("abcd");
            Check("opens again", Accounts.Status == Accounts.State.Ready && Accounts.Find("77")?.Password == "secret");
            Accounts.Protect("", "abcd");
            Check("goes back to Windows protection", Cryptography.Read(File.ReadAllBytes(Paths.Accounts)).Contains("OldUser"));
            Check("the backup follows", Cryptography.Read(File.ReadAllBytes(Paths.Accounts + ".backup")).Contains("OldUser"));

            File.WriteAllText(Paths.Accounts, "broken");
            Accounts.Load();
            Check("a broken file is kept aside", Accounts.Status == Accounts.State.Broken && File.ReadAllText(Paths.Accounts + ".bak") == "broken");
            Accounts.UseBackup();
            Check("the backup opens", Accounts.Status == Accounts.State.Ready && Accounts.Find("77") != null);

            Set("General", "SavedJobId", "x=1; # \"quoted\"");
            Set("General", "SavedPlaceId", "");
            Set("Watcher", "ExpectedWindowTitle", " Roblox ");
            Settings.Load();
            Check("settings survive a restart", Settings.Get("General", "SavedJobId") == "x=1; # \"quoted\"" && Settings.Get("General", "SavedPlaceId") == "", Settings.Get("General", "SavedJobId"));
            Set("General", "SavedJobId", "");

            Theme.Save(new Dictionary<string, string> { ["FormsBG"] = "#123456", ["ButtonsBG"] = "red", ["Nope"] = "#111111" });
            Check("theme keeps valid colors only", Theme.Load()["FormsBG"] == "#123456" && Theme.Load()["ButtonsBG"] != "red" && !File.ReadAllText(Paths.Theme).Contains("Nope"));
            Theme.Reset();
        }

        public static async Task Logins()
        {
            var accounts = await Fresh();
            var one = Roblox.Add(1, "First");
            var two = Roblox.Add(2, "Second");

            var result = Of(await Accounts.AddCookies($"text {one.Cookie}\r\n{two.Cookie}\n{one.Cookie}\n{Roblox.NewCookie()}"));
            Check("adds every cookie once", Accounts.Count == 2 && (int)result["failed"] == 1 && result["added"].Count() == 2, result);
            await Refused("explains a text without cookies", "no Roblox cookie", () => Accounts.AddCookies("hello"));

            var view = JsonConvert.SerializeObject(Accounts.All.Select(Accounts.View));
            Accounts.All[0].Password = "HiddenPassword";
            Check("the page never gets cookies or passwords", !view.Contains("WARNING") && !JsonConvert.SerializeObject(Accounts.View(Accounts.All[0])).Contains("HiddenPassword"));

            string saved = Cryptography.Read(File.ReadAllBytes(Paths.Accounts));
            Check("saves to disk", saved.Contains("First") && saved.Contains(two.Cookie));

            string previous = two.Cookie;
            two.Cookie = Roblox.NewCookie();
            await Accounts.CheckSessions(Accounts.All);
            Check("notices a signed out account", Accounts.Find("2").Session == Session.Expired && Accounts.Find("1").Session == Session.Good);
            await Accounts.Add(two.Cookie);
            Check("logging in again replaces the cookie", Accounts.Count == 2 && Accounts.Find("2").SecurityToken == two.Cookie && Accounts.Find("2").Session == Session.Good);

            Roblox.Offline = true;
            await Accounts.CheckSessions(Accounts.All);
            Check("being offline is not signed out", Accounts.All.All(account => account.Session == Session.Good));
            Check("explains being offline", ((string)Of(await Accounts.AddCookies(one.Cookie))["problem"]).Contains("No connection"));
            Roblox.Offline = false;

            Accounts.Find("1").LastUse = DateTime.Now.AddDays(-30);
            Accounts.Find("2").SetField(Account.NoRefresh, "true");
            Accounts.Find("2").LastUse = DateTime.Now.AddDays(-30);
            string old = one.Cookie;
            var refresh = Accounts.RefreshCookies();
            await Until(() => Asked("logoutfromallsessions") > 0 && one.Cookie == Accounts.Find("1").SecurityToken);
            Check("renews old cookies", one.Cookie != old && Accounts.Find("1").SecurityToken == one.Cookie);
            Check("skips accounts that keep theirs", Accounts.Find("2").SecurityToken == two.Cookie);
            await refresh;

            Log.Error($"test {one.Cookie} gameinfo:SECRET+ accessCode=abc-def");
            string log = File.ReadAllText(Paths.Log);
            Check("the log has no cookies or tickets", !log.Contains(one.Cookie) && !log.Contains("SECRET") && !log.Contains("abc-def") && !log.Contains("TICKET"), log.Substring(Math.Max(0, log.Length - 300)));

            Exception outside = null;
            try { await Http.Get("https://example.com/", Accounts.Find("1")); } catch (InvalidOperationException error) { outside = error; }
            Check("cookies only go to roblox.com", outside != null && !Http.IsRoblox("notroblox.com") && !Http.IsRoblox("roblox.com.example.com"));
        }

        public static async Task Listing()
        {
            await Fresh("bravo", "Alpha", "123", "delta");
            Accounts.Edit(new[] { "100", "101" }, JObject.Parse("{\"group\":\"1 Mains\",\"alias\":\"A\",\"fav\":true}"));
            Check("edits several at once", Accounts.All.Count(account => account.Group == "1 Mains" && account.Alias == "A" && account.Field("Favorite") == "true") == 2);
            await Refused("limits the alias", "too long", async () => { await Task.Yield(); Accounts.Edit(new[] { "100" }, new JObject { ["alias"] = new string('x', 51) }); });

            Accounts.Move(new[] { "103" }, "100", false, null);
            Check("moves into the group of another", Accounts.All[0].Id == "103" && Accounts.Find("103").Group == "1 Mains");
            Accounts.Move(new[] { "100", "103" }, "102", true, null);
            Check("moves several behind another", string.Join(",", Accounts.All.Select(account => account.Id)) == "101,102,103,100", string.Join(",", Accounts.All.Select(account => account.Id)));
            Accounts.SortByName();
            Check("sorts by name", string.Join(",", Accounts.All.Select(account => account.Username)) == "123,Alpha,bravo,delta", string.Join(",", Accounts.All.Select(account => account.Username)));
            Accounts.RenameGroup("1 Mains", "");
            Check("a removed group moves to Default", Accounts.Find("101").Group == "Default");

            Accounts.Edit(new[] { "100" }, JObject.Parse("{\"savedPlace\":\"1818\",\"savedJob\":\"\"}"));
            Check("forgets saved games", Accounts.ClearSavedGames() == 1 && Accounts.Find("100").Field(Account.SavedPlace) == "");

            Accounts.Remove(new[] { "100" });
            Check("removes", Accounts.Count == 3);
            await Task.Delay(700);
            Check("the change is on disk", !Cryptography.Read(File.ReadAllBytes(Paths.Accounts)).Contains("bravo"));

            // 300 changes in a burst become a few messages and a few writes.
            lock (Events) Events.Clear();
            for (int i = 0; i < 300; i++) Accounts.Changed(Accounts.Find("101"));
            await Task.Delay(300);
            Check("bundles changes for the window", Events.Count(entry => entry.Name == "accounts") <= 3, Events.Count);
        }

        public static async Task Destinations()
        {
            await Fresh("One");
            const string job = "11111111-2222-3333-4444-555555555555";

            Check("place number", (await Destination.Parse(" 1818 ", "")).Place == 1818);
            Check("game link", (await Destination.Parse("https://www.roblox.com/games/1818/Some-Name?x=1", "")).Place == 1818);
            Check("link in another language", (await Destination.Parse("https://www.roblox.com/de/games/1818/Name", "")).Place == 1818);
            Check("start link", (await Destination.Parse($"https://www.roblox.com/games/start?placeId=1818&launchData=x", job)).Place == 1818);
            Check("job id", (await Destination.Parse("1818", job)).Url("9").Contains($"RequestGameJob&browserTrackerId=9&placeId=1818&gameId={job}"));
            Check("private server link", (await Destination.Parse("1818", "https://www.roblox.com/games/1818/Name?privateServerLinkCode=1234567")) is Destination vip && vip.LinkCode == "1234567" && vip.Private);
            Check("private server link as the place", (await Destination.Parse("https://www.roblox.com/games/1818/Name?privateServerLinkCode=1234567", "")).LinkCode == "1234567");
            Check("VIP access code", (await Destination.Parse("1818", "VIP:abc-def")).AccessCode == "abc-def");
            Check("share link", (await Destination.Parse("https://www.roblox.com/share?code=new&type=Server", "")) is Destination share && share.Place == 1818 && share.LinkCode == "LINK77");
            await Refused("an expired share link", "expired", () => Destination.Parse("https://www.roblox.com/share?code=old&type=Server", ""));
            await Refused("nonsense as a place", "Enter a Place ID", () => Destination.Parse("hello", ""));
            await Refused("nonsense as a job", "not a Job ID", () => Destination.Parse("1818", "hello"));

            Set("General", "IsTeleport", "true");
            Check("teleport", new Destination { Place = 5 }.Url("9").EndsWith("&isTeleport=true"));
            Set("General", "IsTeleport", "false");

            string link = Launcher.Link("TICKET", new Destination { Place = 5 }.Url("9"), "9");
            Check("the launch link", link.StartsWith("roblox-player:1+launchmode:play+gameinfo:TICKET+launchtime:") && link.Contains("+placelauncherurl:https%3A%2F%2Fassetgame.roblox.com%2Fgame%2FPlaceLauncher.ashx%3Frequest%3DRequestGame%26browserTrackerId%3D9%26placeId%3D5") && link.EndsWith("+browsertrackerid:9+robloxLocale:en_us+gameLocale:en_us+channel:+LaunchExp:InApp"), link);
            Check("finds the tracker again", Players.TrackerOf($"\"C:\\x.exe\" {link}") == "9" && Players.TrackerOf("--app -t x -b 175 --launchtime=1") == "175");
        }

        public static async Task Launching()
        {
            var accounts = await Fresh("One", "Two", "Three");
            var target = new Destination { Place = 1818 };
            Roblox.People[1].Cookie = Roblox.NewCookie(); // Two is signed out

            var result = Of(await Launcher.LaunchAll(accounts, _ => target));
            Check("starts the good ones", (int)result["started"] == 2 && Started.Count == 2 && Started[0].Contains("TICKET100"), result);
            Check("names the one that failed", (string)result["failed"][0]["user"] == "Two" && ((string)result["failed"][0]["problem"]).Contains("signed out") && Accounts.Find("101").Session == Session.Expired);

            await Until(() => Players.All().Count == 2 && Players.All().All(player => player.Window != IntPtr.Zero));
            var players = Players.All();
            Launcher.Watch(players);
            Check("ties windows to accounts", players.Count == 2 && players.All(player => player.Account != null) && Launcher.Running(Accounts.Find("100")) && !Launcher.Running(Accounts.Find("101")));
            Check("shows them as running", (string)Of(Accounts.View(Accounts.Find("100")))["state"] == "running");

            Check("minimizes", players.All(Players.Minimize) && await Until(() => players.All(player => !Players.Minimize(player))));
            Players.Show(players[0]);

            int before = players.First(player => player.Tracker == Accounts.Find("100").BrowserTrackerID).Id;
            await Launcher.Launch(Accounts.Find("100"), target);
            await Until(() => Players.Of(Accounts.Find("100")).Count == 1);
            Check("starting again closes the last window", Players.Of(Accounts.Find("100")).All(player => player.Id != before) && Players.All().Count == 2, Players.All().Count);

            await Task.WhenAll(Players.All().Select(Players.Close));
            Check("closes", Players.All().Count == 0);
            Launcher.Watch(Players.All());
            Check("no longer running", !Launcher.Running(Accounts.Find("100")));

            // Private server
            Started.Clear();
            Answers.Enqueue("yes");
            await Launcher.Launch(Accounts.Find("100"), await Destination.Parse("https://www.roblox.com/games/1818/x?privateServerLinkCode=LINK77", ""));
            string url = Uri.UnescapeDataString(Started[0]);
            Check("private server with its access code", url.Contains("RequestPrivateGame") && url.Contains("accessCode=aaaaaaaa-1111-2222-3333-bbbbbbbbbbbb&linkCode=LINK77"), url);
            Check("offers to change the privacy setting", Questions.Any(question => question.Contains("privacy settings of One")) && Roblox.People[0].Privacy == "All");

            // Following
            Roblox.Add(500, "Friend").Presence = 1;
            await Fresh2();
            Answers.Enqueue("no");
            bool cancelled = false;
            try { await Launcher.FollowUser("Friend"); } catch (OperationCanceledException) { cancelled = true; }
            Check("asks before following someone who is not in a game", cancelled);
            Roblox.People.Last().Presence = 2;
            Roblox.People.Last().Place = 1818;
            Check("follows a user", (await Launcher.FollowUser("friend")).Url("9").Contains("RequestFollowUser&browserTrackerId=9&userId=500"));
            await Refused("an unknown user", "No user is called", () => Launcher.FollowUser("nobody"));

            // Old way of joining
            Started.Clear();
            Set("General", "UseOldJoin", "true");
            await Launcher.Launch(Accounts.Find("100"), target);
            Set("General", "UseOldJoin", "false");
            Check("old join starts the program itself", Started[0].Contains("version-test") && Started[0].Contains("RobloxPlayerBeta.exe --app -t TICKET100 -j \"https://assetgame"), Started[0]);

            // Stopping
            Set("General", "AccountJoinDelay", "20");
            Started.Clear();
            await Accounts.Add(Roblox.People[1].Cookie);
            var run = Launcher.LaunchAll(Accounts.All, _ => target);
            await Until(() => Started.Count == 1);
            await Task.Delay(200);
            Check("shows who is waiting", Accounts.All.Count(account => account.Launching == "waiting") == 2);
            Launcher.Cancel();
            Check("stops a running batch", (bool)Of(await run)["stopped"] && Started.Count == 1 && Accounts.All.All(account => account.Launching == null));

            // Next one as soon as the window is there
            Set("General", "AsyncJoin", "true");
            var watch = Stopwatch.StartNew();
            await Launcher.LaunchAll(Accounts.All, _ => target);
            Check("does not wait longer than needed", watch.Elapsed.TotalSeconds < 15 && Players.All().Count == 3, $"{watch.Elapsed.TotalSeconds} s, {Players.All().Count} windows");
            Set("General", "AsyncJoin", "false");

            // Frame rate
            Set("General", "UnlockFPS", "true");
            Set("General", "MaxFPSValue", "165");
            string file = Path.Combine(Paths.RobloxData, "Versions", "version-test", "ClientSettings", "ClientAppSettings.json");
            Directory.CreateDirectory(Path.GetDirectoryName(file));
            File.WriteAllText(file, "{\"Other\":\"kept\"}");
            ClientSettings.Apply();
            var written = JObject.Parse(File.ReadAllText(file));
            Check("writes the frame rate and keeps the rest", (int)written["DFIntTaskSchedulerTargetFps"] == 165 && (string)written["Other"] == "kept");
            Set("General", "UnlockFPS", "false");

            Set("General", "ShuffleJobId", "true");
            Set("General", "ShuffleChoosesLowestServer", "true");
            Started.Clear();
            await Launcher.Launch(Accounts.Find("100"), target);
            Check("shuffle picks a server", Uri.UnescapeDataString(Started[0]).Contains($"gameId={FakeRoblox.Server(0)}"), Started[0]);
            Set("General", "ShuffleJobId", "false");

            Task Fresh2() { lock (Questions) Questions.Clear(); lock (Answers) Answers.Clear(); return Task.CompletedTask; }
        }

        public static async Task Saved()
        {
            await Fresh("One", "Two");
            foreach (var favorite in Of(Places.View())["favorites"]) Places.RemoveFavorite((string)favorite["id"]);

            const string access = "aaaaaaaa-1111-2222-3333-bbbbbbbbbbbb";
            string Link(string code, long place = 1818) => $"https://www.roblox.com/games/{place}/x?privateServerLinkCode={code}";
            string Share(string code) => $"https://www.roblox.com/share?code={code}&type=Server";
            JToken Entry(string name) => Of(Places.View())["favorites"].FirstOrDefault(entry => (string)entry["name"] == name);
            string State(string name) => (string)Entry(name)?["state"];
            Task<bool> Done() => Until(() => PrivateServers.Checking.IsEmpty);

            var first = await Places.AddFavorite(1818, Link("GOOD"), "Raid night");
            await Until(() => State("Raid night") != null);
            Check("a saved server has its own name and game", (string)Entry("Raid night")["game"] == "Thing 1818", Entry("Raid night"));
            Check("a working link is active", State("Raid night") == "active", Entry("Raid night"));
            Check("without a name it is called like the game", (await Places.AddFavorite(1818, Link("GOOD2"), " ")).name == "Thing 1818 (VIP)");

            await Refused("the same link is not saved twice", "Raid night", () => Places.AddFavorite(1818, "https://roblox.com/games/1818/Other-Name?privateServerLinkCode=good", "Again"));
            Check("the same game with another link is fine", (await Places.AddFavorite(1818, Link("OFF1"), "Trading")).twin == null);
            var shared = await Destination.Parse("", Share("new"));
            await Places.AddFavorite(shared.Place, Share("new"), "Shared", shared.LinkCode);
            await Refused("a share link and its own link are the same server", "Shared", () => Places.AddFavorite(1818, Link("LINK77"), "Again"));
            await Places.AddFavorite(1818, "VIP:" + access, "From the list");
            await Places.AddFavorite(1818, "VIP:cccccccc-1111-2222-3333-bbbbbbbbbbbb", "Gone from the list");
            await Done();
            await Until(() => State("Gone from the list") != null);

            Check("a link that was turned off is inactive", State("Trading") == "inactive", Entry("Trading"));
            Check("a share link is active", State("Shared") == "active", Entry("Shared"));
            Check("a listed server is active", State("From the list") == "active", Entry("From the list"));
            Check("one that left the list is inactive", State("Gone from the list") == "inactive", Entry("Gone from the list"));

            await Refused("an inactive share link can't be used", "inactive", () => Destination.Parse("", Share("ended")));
            await Refused("nor an invalid one", "invalid", () => Destination.Parse("", Share("wrong")));
            var universe = await Destination.Parse("", Share("universe"));
            Check("a share link that only tells the universe", universe.Place == 1820 && universe.LinkCode == "LINK20", universe.Place);

            // A list from the old manager can hold anything.
            File.WriteAllText(Path.Combine(Paths.Data, "FavoriteGames.json"), JsonConvert.SerializeObject(new object[]
            {
                new { Name = "Good", Details = new { placeId = 1818, name = "Game" }, PrivateServer = Link("GOOD") }, new { Name = "Good again", Details = new { placeId = 1818, name = "Game" }, PrivateServer = Link("GOOD") + "&x=1" },
                new { Name = "Ended", Details = new { placeId = 1818, name = "Game" }, PrivateServer = Share("ended") }, new { Name = "Wrong", Details = new { placeId = 1818, name = "Game" }, PrivateServer = Share("wrong") },
                new { Name = "Empty", Details = new { placeId = 1818, name = "Game" }, PrivateServer = Share("old") }, new { Name = "No game", Details = new { placeId = 404, name = "Game" }, PrivateServer = Link("GOOD9", 404) },
                new { Name = "Nonsense", Details = new { placeId = 1818, name = "Game" }, PrivateServer = "hello" }, new { Name = "Same as ended", Details = new { placeId = 1818, name = "Game" }, PrivateServer = Link("OFF2") }
            }));
            Places.Load();
            Check("doubles in an old list are marked", (string)Entry("Good again")["twin"] == "Good" && Entry("Good")["twin"].Type == JTokenType.Null, Entry("Good again"));

            Roblox.Offline = true;
            var result = Of(await PrivateServers.Check(null, false));
            Roblox.Offline = false;
            Check("offline says nothing about a server", (int)result["failed"] == 7 && (string)result["problem"] != null && State("Good") == null && State("Nonsense") == "invalid", result);

            lock (Events) Events.Clear();
            result = Of(await PrivateServers.Check(null, false));
            Check("states of an old list", State("Good") == "active" && State("Ended") == "inactive" && State("Wrong") == "invalid" && State("Empty") == "invalid" && State("No game") == "invalid", Of(Places.View())["favorites"]);
            Check("the window sees what is being checked", Events.ToList().Any(push => push.Name == "places" && Of(push.Data)["checking"].Any()));
            Check("doubles behind a share link are found by the check", (string)Entry("Same as ended")["twin"] == "Ended", Entry("Same as ended"));

            Check("nothing is asked again right away", (int)Of(await PrivateServers.Check(null, false))["looked"] == 0);
            Check("unless wanted", (int)Of(await PrivateServers.Check(null, true))["looked"] == 8);

            Places.Load();
            Check("states survive a restart", State("Ended") == "inactive" && (long)Entry("Ended")["looked"] > 0);
            Places.RemoveFavorite((string)Entry("Good")["id"]);
            Check("no double once the other is removed", Entry("Good again")["twin"].Type == JTokenType.Null);

            Accounts.Remove(Accounts.All.Select(account => account.Id));
            await Until(() => Accounts.Count == 0);
            result = Of(await PrivateServers.Check(null, true));
            Check("without an account it says so", (int)result["failed"] == 6 && ((string)result["problem"]).Contains("signed in"), result);
        }

        public static async Task GamesAndServers()
        {
            await Fresh("One");
            foreach (var favorite in Of(Places.View())["favorites"]) Places.RemoveFavorite((string)favorite["id"]);

            var place = await Places.Get(1818);
            Check("game details", place.name == "Thing 1818" && place.universeId == 2818);
            Check("an unknown game", await Places.Get(404) == null);

            for (int i = 1; i <= 10; i++) await Places.Remember(2000 + i);
            await Places.Remember(2005);
            var recent = Of(Places.View())["recent"];
            Check("keeps the last 8 games, newest first", recent.Count() == 8 && (long)recent[0]["placeId"] == 2005 && (long)recent[1]["placeId"] == 2010, recent);
            Check("finds a recent game by name", (await Destination.Parse("thing 2005", "")).Place == 2005);
            Places.Forget(2005);
            Check("forgets one", Of(Places.View())["recent"].Count() == 7);

            var added = await Places.AddFavorite(1818, null);
            await Places.AddFavorite(1818, "https://www.roblox.com/games/1818/x?privateServerLinkCode=1");
            await Refused("no double favorites", "already", () => Places.AddFavorite(1818, null));
            Places.RenameFavorite(added.id, "Renamed");
            Places.Load();
            Check("favorites survive a restart", Of(Places.View())["favorites"].Select(entry => (string)entry["name"]).SequenceEqual(new[] { "Renamed", "Thing 1818 (VIP)" }), Of(Places.View())["favorites"]);
            Places.RemoveFavorite(added.id);

            var found = Of(await Places.Search("found", null));
            Check("search", (string)found["games"][0]["name"] == "Found" && (int)found["games"][0]["likes"] == 90 && (string)found["next"] == "next", found);
            Check("places of a universe", (await Places.InUniverse(5)).Count == 2);

            lock (Events) Events.Clear();
            Roblox.LimitNext = 0;
            var list = Of(await Servers.List(1818, Accounts.All[0]));
            Check("lists private and public servers", (int)list["count"] == 61 && !(bool)list["stopped"], list);
            var first = Of(Events.First(entry => entry.Name == "servers").Data)["add"][0];
            Check("a private server can be joined", (string)first["type"] == "Private" && (string)first["job"] == "VIP:aaaaaaaa-1111-2222-3333-bbbbbbbbbbbb", first);

            Set("General", "ServerRegionFormat", "<city>, <countryCode> <address>");
            await Servers.Regions(new[] { FakeRoblox.Server(1), FakeRoblox.Server(3) }, 0);
            var updates = Events.Where(entry => entry.Name == "servers").Select(entry => Of(entry.Data)["update"]).Where(update => update != null).SelectMany(update => update).ToList();
            Check("region of a server", (string)updates.Last(server => (string)server["id"] == FakeRoblox.Server(1))["region"] == "Frankfurt, DE 127.0.0.1", updates.Last(server => (string)server["id"] == FakeRoblox.Server(1)));
            Check("a full server says so", (string)updates.Last(server => (string)server["id"] == FakeRoblox.Server(3))["region"] == "Server full");

            Roblox.Add(300, "Wanted");
            Check("finds a player", (await Servers.FindPlayer(1818, "wanted"))?.id == FakeRoblox.Server(33));

            Roblox.LimitNext = 1;
            var slow = Servers.List(1818, null);
            await Task.Delay(500);
            Servers.Cancel();
            Check("can be stopped while waiting", (bool)Of(await slow)["stopped"]);
            Roblox.LimitNext = 0;
        }

        public static async Task Storage()
        {
            await Fresh("One");
            GameStore.Load();
            string photo = GameStore.AddPhoto(Convert.FromBase64String("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="));
            await Refused("refuses other files as pictures", "PNG, JPG", async () => { await Task.Yield(); GameStore.AddPhoto(new byte[] { 77, 90, 0, 0, 0 }); });

            GameStore.Set("100", new List<StoredGame> { new StoredGame { id = "g", name = "Game", slots = new List<StoredSlot> { new StoredSlot { id = "s", name = "Slot 1", note = "Requiem", photos = new List<string> { photo, "..\\AccountData.json", "missing.png" } } } } });
            GameStore.Finish();
            GameStore.Load();
            var slot = Of(GameStore.View())["100"][0]["slots"][0];
            Check("keeps slots and only real pictures", (string)slot["note"] == "Requiem" && slot["photos"].Count() == 1, slot);
            await Refused("needs a name", "Enter a game name", async () => { await Task.Yield(); GameStore.Set("100", new List<StoredGame> { new StoredGame { id = "g", name = " " } }); });
            GameStore.Set("100", new List<StoredGame>());
        }

        public static async Task People()
        {
            var accounts = await Fresh("One", "Two");
            var one = accounts[0];
            var me = Roblox.People[0];

            Check("robux", await one.Robux() == 100);
            Check("details", (await one.Details()).Contains("Robux: 100"));

            me.Pin = "1234";
            await Refused("a PIN stops changes", "Unlock the PIN", () => one.SetPrivacy("whoCanJoinMeInExperiences", "All"));
            await Refused("a wrong PIN", "Incorrect PIN", () => one.UnlockPin("0000"));
            await one.UnlockPin("1234");
            await one.SetPrivacy("whoCanJoinMeInExperiences", "All");
            var (value, options) = await one.GetPrivacy("whoCanJoinMeInExperiences");
            Check("changes who can follow", value == "All" && options.Length == 4, value);

            await Refused("a wrong password", "Incorrect password", () => one.ChangePassword("nope", "Next1234"));
            await one.ChangePassword("Password1", "Next1234");
            Check("changes the password and keeps the login", me.Password == "Next1234" && one.Password == "Next1234" && one.SecurityToken == me.Cookie);
            await one.ChangeEmail("Next1234", "a@example.com");
            await one.SetDisplayName(" New name ");
            Check("changes the display name", me.Display == "New name");
            await one.SignOutOthers();
            Check("signs out others and keeps the login", one.SecurityToken == me.Cookie && await one.CheckSession() == Session.Good);

            await one.AddFriend("Two");
            await Refused("explains a refused friend request", "can't add yourself", () => one.AddFriend("One"));
            Check("blocks", await one.ToggleBlock("Two") && me.Blocked.Contains(101));
            Check("unblocks", !await one.ToggleBlock("Two") && me.Blocked.Count == 0);
            me.Blocked.UnionWith(new long[] { 5, 6, 7 });
            Check("unblocks everyone", await one.UnblockAll() == 3 && me.Blocked.Count == 0);

            Check("quick login code", (await one.EnterCode("ABC123")).Device == "Pretend PC");
            await Refused("a wrong code", "not valid", () => one.EnterCode("XXXXXX"));
            await one.ConfirmCode("ABC123");

            string outfit = await Avatars.Outfit("11");
            var missing = await Avatars.Wear(one, outfit);
            Check("wears an outfit and lists what is missing", missing.Count == 1 && (string)Of(missing[0])["id"] == "901" && (long)Of(missing[0])["price"] == 25, JsonConvert.SerializeObject(missing));
            Check("all outfits", ((IEnumerable<object>)await Avatars.Outfits("Two")).Count() == 3);
            await Refused("text that is no avatar", "not avatar JSON", () => Avatars.Wear(one, "hello"));

            Answers.Enqueue("no");
            Check("buys nothing without a yes", !await Avatars.Buy(one, "901") && Roblox.Purchased == null && me.Robux == 100);
            Answers.Enqueue("yes");
            Check("buys after a yes", await Avatars.Buy(one, "901") && Roblox.Purchased == "902" && me.Robux == 75);

            Roblox.People[1].Presence = 2;
            Roblox.People[1].Place = 1818;
            Roblox.People[1].Job = FakeRoblox.Server(1);
            await Presence.Update(accounts);
            Check("presence", accounts[1].Presence.Type == PresenceType.InGame && accounts[1].Presence.Joinable && accounts[0].Presence.Type == PresenceType.Offline);
        }

        private static string WriteLog(Player player, params string[] lines)
        {
            string file = Path.Combine(Paths.RobloxData, "logs", $"0.700.0.7000001_{player.Started.ToUniversalTime().AddSeconds(1):yyyyMMdd'T'HHmmss}Z_Player_{player.Id:X5}_last.log");
            using var writer = new StreamWriter(new FileStream(file, FileMode.Append, FileAccess.Write, FileShare.ReadWrite));
            foreach (string line in lines) writer.WriteLine($"2026-12-28T00:00:00.000Z,1.0,1234,6 {line}");
            return file;
        }

        /// <summary>Runs the watcher the way the app does until something happened.</summary>
        private static async Task<bool> Watching(Func<bool> done, double seconds = 8)
        {
            for (var until = DateTime.Now.AddSeconds(seconds); DateTime.Now < until; await Task.Delay(60))
            {
                Watcher.Tick(Players.All());
                if (done()) return true;
            }

            return done();
        }

        public static async Task Watching()
        {
            var accounts = await Fresh("One", "Two");
            var target = new Destination { Place = 1818 };
            string job = FakeRoblox.Server(9);

            Set("Watcher", "Enabled", "true");
            Set("Watcher", "ScanInterval", "1");
            Set("Watcher", "ReadInterval", "50");
            Set("Watcher", "ExitOnBeta", "true");
            Set("Watcher", "IgnoreExistingProcesses", "false");
            Watcher.Tick(Players.All());

            foreach (var account in accounts) { await Launcher.Launch(account, target); await Task.Delay(1500); }
            await Until(() => Players.All().Count == 2 && Players.All().All(player => player.Window != IntPtr.Zero));

            Player One() => Players.Of(accounts[0]).FirstOrDefault();
            Player Two() => Players.Of(accounts[1]).FirstOrDefault();

            string[] joined = { $"[FLog::Output] ! Joining game '{job}' place 1818 at 10.0.0.1", "[FLog::UGCGameController] UGCGameController, initialized DataModel(00AA)", "[FLog::Network] userid:{0}," };
            string log = WriteLog(One(), joined.Select(line => line.Replace("{0}", accounts[0].Id)).ToArray());
            WriteLog(Two(), joined.Select(line => line.Replace("{0}", accounts[1].Id)).ToArray());

            Check("finds the log of a window", Watcher.LogOf(One()) == log, Watcher.LogOf(One()));
            var inside = AccountControl.FromLogs(new[] { accounts[0].UserID });
            Check("reads the server from the log", inside[accounts[0].UserID].Job == job && inside[accounts[0].UserID].Place == 1818);

            // The window in front is never closed, so the desktop has to be in front of both.
            await Watching(() => false, 3);
            Check("leaves playing windows alone", Players.All().Count == 2);

            WriteLog(One(), "[FLog::SingleSurfaceApp] returnToLuaApp: ... App has been initialized, returning from game.");
            await Watching(() => false, 1.5);
            Check("a teleport is not a return to the menu", One() != null);

            var closing = One();
            WriteLog(closing, "[FLog::UGCGameController] UGCGameController::leave (blocking:1) dataModel(00AA)", "[FLog::SingleSurfaceApp] returnToLuaApp: ... App has been initialized, returning from game.");
            Check("closes a window that is back in the menu", await Watching(() => One() == null) && Two() != null);

            Set("Watcher", "ExitIfNoConnection", "true");
            Set("Watcher", "NoConnectionTimeout", "1");
            WriteLog(Two(), "[FLog::Network] Sending disconnect with reason: 277");
            Check("closes a disconnected window", await Watching(() => Two() == null));
            Set("Watcher", "ExitIfNoConnection", "false");
            Set("Watcher", "Enabled", "false");
            Watcher.Tick(Players.All());
        }

        [DllImport("kernel32.dll")] private static extern bool CloseHandle(IntPtr handle);

        /// <summary>Whether another program could take the lock that Multi Roblox needs.</summary>
        private static bool LockIsFree()
        {
            bool free = false;
            var other = new Thread(() =>
            {
                using var mutex = new Mutex(false, MultiRoblox.Lock);
                try { free = mutex.WaitOne(0); } catch (AbandonedMutexException) { free = true; }
                if (free) mutex.ReleaseMutex();
            });
            other.Start();
            other.Join();
            return free;
        }

        public static async Task SeveralWindows()
        {
            var accounts = await Fresh("One", "Two");
            bool Toast(string text) { lock (Events) return Events.Any(entry => entry.Name == "toast" && JsonConvert.SerializeObject(entry.Data).Contains(text)); }
            bool Quiet(Process process) { process.Refresh(); return !process.HasExited; }

            Players.LeftAfter = 2;
            Set("General", "CloseTrayRoblox", "true");
            Set("General", "EnableMultiRbx", "true");

            // Roblox was faster: it starts with Windows and sits in the tray.
            var tray = StartOther(Runner.Player, "--launch-to-tray", true);
            await Until(() => !LockIsFree());
            Check("the tray blocks it at first", !MultiRoblox.Update());
            Check("the one in the tray does not count as playing", Players.All().Count == 0 && Players.Every().Count == 1);
            Check("closes the one in the tray and takes the lock", await Until(() => MultiRoblox.Active) && !Quiet(tray) && !LockIsFree());

            // Another tool closes the lock of this app.
            var mine = (Mutex)typeof(MultiRoblox).GetField("Mine", BindingFlags.NonPublic | BindingFlags.Static).GetValue(null);
            CloseHandle(mine.SafeWaitHandle.DangerousGetHandle());
            Check("a lost lock", LockIsFree());
            Check("is taken again by itself", await Until(() => !LockIsFree(), 4) && MultiRoblox.Active);
            MultiRoblox.Stop();

            // Left alone when the setting is off.
            Set("General", "CloseTrayRoblox", "false");
            tray = StartOther(Runner.Player, "--launch-to-tray", true);
            await Until(() => !LockIsFree());
            MultiRoblox.Update();
            await Task.Delay(3500);
            Check("leaves the tray alone when that is off", !MultiRoblox.Active && MultiRoblox.Blocker == "roblox" && Quiet(tray));
            Set("General", "CloseTrayRoblox", "true");
            Check("closes it once that is on", await Until(() => MultiRoblox.Active) && !Quiet(tray));
            MultiRoblox.Stop();

            // A game was open first. That is never closed without asking.
            var game = StartOther(Runner.Player, "\"roblox-player:1\" --hidden", true);
            await Until(() => Players.Every().Any(player => player.Window != IntPtr.Zero));
            Check("a game that is open blocks it", !MultiRoblox.Update() && MultiRoblox.Blocker == "roblox");
            lock (Events) Events.Clear();
            await Launcher.Launch(accounts[0], new Destination { Place = 1818 });
            Check("says so when an account starts", Toast("turns on when Roblox is closed"));
            await Task.Delay(3000);
            Check("the game stays open", Quiet(game) && !MultiRoblox.Active);
            lock (Answers) { Answers.Clear(); Answers.Enqueue("no"); }
            await Engine.CheckMulti(true);
            Check("asks before it closes a game", Quiet(game) && Questions.Last().Contains("Close it now"), Questions.LastOrDefault());
            game.Kill();
            Check("turns on by itself once the game is closed", await Until(() => MultiRoblox.Active, 5) && Toast("Multi Roblox is on"));
            MultiRoblox.Stop();
            await Players.CloseAll();

            game = StartOther(Runner.Player, "\"roblox-player:1\" --hidden", true);
            await Until(() => Players.Every().Any(player => player.Window != IntPtr.Zero));
            lock (Answers) Answers.Enqueue("yes");
            await Engine.CheckMulti(true);
            Check("closes it on a yes and takes over", !Quiet(game) && MultiRoblox.Active);
            MultiRoblox.Stop();

            // The original manager has the lock.
            var manager = StartOther(MultiRoblox.OldManager, "--launch-to-tray", true);
            await Until(() => !LockIsFree());
            Check("works while the old manager is open", MultiRoblox.Update() && !MultiRoblox.Active && MultiRoblox.Blocker == "manager");
            manager.Kill();
            Check("takes over when that is closed", await Until(() => MultiRoblox.Active, 5));

            // Everything that can stay behind.
            await Launcher.Launch(accounts[0], new Destination { Place = 1818 });
            await Until(() => Players.Of(accounts[0]).Any(player => player.Window != IntPtr.Zero));
            Environment.SetEnvironmentVariable("PRETEND_LEAVE", "1500");
            await Launcher.Launch(accounts[1], new Destination { Place = 1818 });
            Environment.SetEnvironmentVariable("PRETEND_LEAVE", null);
            await Until(() => Players.Of(accounts[1]).Any(player => player.Window != IntPtr.Zero));
            var left = Players.Of(accounts[1]).Single();
            Check("closes one that stayed behind after its window closed", await Until(() => { MultiRoblox.CloseTray(); return left.Gone; }), left.Id);
            Check("but not one that plays", Players.Of(accounts[0]).Count == 1);

            Set("General", "CloseTrayRoblox", "false");
            Environment.SetEnvironmentVariable("PRETEND_LEAVE", "1500");
            await Launcher.Launch(accounts[1], new Destination { Place = 1818 });
            Environment.SetEnvironmentVariable("PRETEND_LEAVE", null);
            await Until(() => Players.Of(accounts[1]).Any(player => player.Window != IntPtr.Zero));
            await Until(() => Players.Of(accounts[1]).All(player => player.Window == IntPtr.Zero));
            left = Players.Of(accounts[1]).Single();
            await Players.Close(left);
            Check("Close ends one without a window", left.Gone && Players.Of(accounts[1]).Count == 0);

            // Closing while the rest of the app keeps looking at the same windows.
            await Players.CloseAll();
            using (var stop = new CancellationTokenSource())
            {
                var looking = Enumerable.Range(0, 3).Select(_ => Task.Run(() => { while (!stop.IsCancellationRequested) foreach (var player in Players.Every()) { var window = player.Window; bool idle = player.Idle; } })).ToList();
                lock (Events) Events.Clear();
                string problem = null;

                for (int round = 0; round < 6 && problem == null; round++)
                    try
                    {
                        await Launcher.Launch(accounts[0], new Destination { Place = 1818 });
                        await Until(() => Players.Of(accounts[0]).Any(player => player.Window != IntPtr.Zero));
                        if (round % 2 == 1) await Task.WhenAll(Players.Of(accounts[0]).Select(Players.Close));
                    }
                    catch (Exception error) { problem = error.ToString(); }

                stop.Cancel();
                try { await Task.WhenAll(looking); } catch (Exception error) { problem = error.ToString(); }
                Check("closing and starting again never trips over the watcher", problem == null, problem);
            }

            await Players.CloseAll();
            await Launcher.Launch(accounts[0], new Destination { Place = 1818 });
            await Until(() => Players.Of(accounts[0]).Any(player => player.Window != IntPtr.Zero));

            tray = StartOther(Runner.Player, "--launch-to-tray", false);
            var helper = StartOther(Players.HelperName, "--launch-to-tray", false);
            string elsewhere = Path.Combine(Folder, "studio");
            Directory.CreateDirectory(elsewhere);
            File.Copy(Path.Combine(Folder, Players.HelperName + ".exe"), Path.Combine(elsewhere, Players.HelperName + ".exe"), true);
            var studio = Process.Start(new ProcessStartInfo(Path.Combine(elsewhere, Players.HelperName + ".exe"), "--launch-to-tray") { UseShellExecute = false });
            await Until(() => Players.Every().Count == 2);
            await Task.Delay(500);
            var closed = Of(await Players.CloseAll());
            Check("Close all ends windows, the tray and helpers", (int)closed["windows"] == 1 && (int)closed["left"] == 2 && (int)closed["still"] == 0 && !Quiet(tray) && !Quiet(helper), closed);
            Check("but nothing of Studio", Quiet(studio));
            studio.Kill();
            Check("nothing left to close", (int)Of(await Players.CloseAll())["left"] == 0);

            // Defaults
            MultiRoblox.Stop();
            File.WriteAllText(Paths.Settings, "[General]\r\nEnableMultiRbx=false\r\nMaxRecentGames=5\r\n");
            Settings.Load();
            Check("on by default, also with the settings of the old manager", MultiRoblox.Wanted && Settings.Get("General", "MaxRecentGames") == "5");
            Set("General", "EnableMultiRbx", "false");
            Settings.Load();
            Check("stays off once turned off here", !MultiRoblox.Wanted);
            Players.LeftAfter = 10;
        }

        public static async Task OneCopy()
        {
            await Fresh("One");
            var only = typeof(Program).GetMethod("Only", BindingFlags.NonPublic | BindingFlags.Static);
            using var closing = new ManualResetEvent(false);
            using var ready = new ManualResetEvent(false);
            bool first = false;

            var one = new Thread(() => { using var mutex = (Mutex)only.Invoke(null, null); first = mutex != null; ready.Set(); closing.WaitOne(); mutex?.ReleaseMutex(); });
            one.Start();
            ready.WaitOne();

            bool Second() { bool opened = false; var two = new Thread(() => { using var mutex = (Mutex)only.Invoke(null, null); opened = mutex != null; if (opened) mutex.ReleaseMutex(); }); two.Start(); two.Join(); return opened; }

            Check("the first copy opens", first);
            Check("a second one does not", !Second());
            _ = Task.Delay(1000).ContinueWith(_ => closing.Set());
            Check("one started while the first is closing does", Second());
            one.Join();

            // A file that can't be opened right now must never be replaced by an empty list.
            await Accounts.Add(Roblox.Add(5, "Kept").Cookie);
            Accounts.SaveNow();
            byte[] saved = File.ReadAllBytes(Paths.Accounts);

            using (new FileStream(Paths.Accounts, FileMode.Open, FileAccess.Read, FileShare.None))
            {
                Accounts.Load();
                Check("a file in use counts as unreadable", Accounts.Status == Accounts.State.Broken && Accounts.LoadProblem != null, Accounts.Status);
                await Refused("starting over waits for it", "in use", () => { Accounts.StartOver(); return Task.CompletedTask; });
                await Refused("no password over it", "Open the accounts", () => { Accounts.Protect("1234", null); return Task.CompletedTask; });
            }

            Accounts.SaveNow();
            Check("the file stays as it was", File.ReadAllBytes(Paths.Accounts).SequenceEqual(saved));
            Accounts.Load();
            Check("and opens later", Accounts.Status == Accounts.State.Ready && Accounts.Find("5") != null);
        }

        public static async Task Control()
        {
            var accounts = await Fresh("Source", "Two", "Three");
            Set("AccountControl", "SyncSource", "100");
            Set("AccountControl", "SyncTargets", "100,101,102");

            await Refused("needs Multi Roblox", "Multi Roblox", () => AccountControl.JoinSource());
            Set("General", "EnableMultiRbx", "true");
            bool free = MultiRoblox.Update();
            Check("takes the lock", free && MultiRoblox.Active);

            {
                await Refused("the source has to play", "not in a server", () => AccountControl.JoinSource());
                var source = Roblox.People[0];
                source.Presence = 2; source.Place = 1818; source.Job = FakeRoblox.Server(1);

                Check("lists who plays", ((IEnumerable<object>)await AccountControl.Sources()).Count() == 1);
                var result = Of(await AccountControl.JoinSource());
                Check("sends the others", (int)result["started"] == 2 && Started.Count == 2 && Started.All(link => Uri.UnescapeDataString(link).Contains($"gameId={FakeRoblox.Server(1)}")), result);

                Set("AccountControl", "PersistenceFollow", "true");
                AccountControl.Tick(new List<Player>());
                await Until(() => Events.Any(entry => entry.Name == "control" && (string)Of(entry.Data)["status"] == "Following Source"));
                source.Job = FakeRoblox.Server(2);
                Started.Clear();
                await Task.Delay(5200);
                AccountControl.Tick(new List<Player>());
                Check("follows to the next server", await Until(() => Started.Count == 2 && Started.All(link => Uri.UnescapeDataString(link).Contains($"gameId={FakeRoblox.Server(2)}"))), string.Join("\n", Started));
                Set("AccountControl", "PersistenceFollow", "false");
            }

            MultiRoblox.Stop();
            using (new Mutex(true, MultiRoblox.Lock, out bool mine)) Check("lets go of the lock", mine);
            bool held = false;
            using (var ready = new ManualResetEvent(false)) using (var done = new ManualResetEvent(false))
            {
                var other = new Thread(() => { using var mutex = new Mutex(true, MultiRoblox.Lock); ready.Set(); done.WaitOne(); mutex.ReleaseMutex(); });
                other.Start();
                ready.WaitOne();
                held = MultiRoblox.Update();
                done.Set();
                other.Join();
            }
            Check("notices when Roblox holds the lock", !held);

            await Until(() => Players.All().All(player => player.Window != IntPtr.Zero));
            for (int i = Players.All().Count; i < 3; i++) { await Launcher.Launch(accounts[i], new Destination { Place = 1818 }, false); await Task.Delay(300); }
            int open = Players.All().Count;
            var newest = Players.All().Last().Id;
            Set("AccountControl", "AutoCloseExcess", "true");
            Set("AccountControl", "MaximumInstances", (open - 1).ToString());
            await Task.Delay(2100);
            AccountControl.Tick(Players.All());
            await Task.Delay(500);
            Check("closes the newest window over the limit", Players.All().Count == open - 1 && Players.All().All(player => player.Id != newest), Players.All().Count);
            Set("AccountControl", "AutoCloseExcess", "false");
            await Task.WhenAll(Players.All().Select(Players.Close));

        }

        public static async Task Relaunching()
        {
            await Fresh("One", "Two", "Three");
            foreach (var person in Roblox.People) person.Presence = 1;
            Roblox.People[1].Presence = 2; Roblox.People[1].Place = 1818; Roblox.People[1].Job = FakeRoblox.Server(1);
            foreach (string log in Directory.GetFiles(Path.Combine(Paths.RobloxData, "logs"))) File.Delete(log);
            Set("AccountControl", "SyncTargets", "101,102");
            Set("AccountControl", "RelaunchPlaceId", "1818");
            Set("AccountControl", "AutoRelaunch", "true");
            Started.Clear();
            await Task.Delay(10100);
            AccountControl.Tick(new List<Player>());
            Check("relaunches only who is not in a game", await Until(() => Started.Count > 0) && await Until(() => Started.Count > 1, 1) == false && Started[0].Contains("TICKET102"), string.Join("\n", Started));
            await Task.Delay(10100);
            AccountControl.Tick(new List<Player>());
            await Task.Delay(700);
            Check("waits before trying again", Started.Count == 1);
            Set("AccountControl", "AutoRelaunch", "false");
        }

        public static async Task Updates()
        {
            Check("nothing released yet is fine", await Updater.Check() == null);

            // The new version copies itself over the old one and keeps the saved data.
            string target = Path.Combine(Folder, "installed");
            Directory.CreateDirectory(target);
            File.WriteAllText(Path.Combine(target, "Caliburn Account Manager.exe"), "old");
            File.WriteAllText(Path.Combine(target, "AccountData.json"), "mine");
            await Refused("does not touch other folders", "not found", async () => { await Task.Yield(); Updater.Replace(Path.Combine(Folder, "other"), int.MaxValue, Folder); });
            Check("saved data is not part of the app", !Directory.GetFiles(Paths.App, "AccountData.json", SearchOption.AllDirectories).Any());
        }
    }
}
