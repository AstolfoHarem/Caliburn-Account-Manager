using Caliburn.Browsers;
using Newtonsoft.Json;
using Newtonsoft.Json.Linq;
using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

namespace Caliburn
{
    /// <summary>Answers what the page asks for. Cookies and passwords are used here but never sent to the page.</summary>
    public sealed class Bridge
    {
        private readonly MainForm Form;
        private readonly Dictionary<string, Func<JObject, Task<object>>> Calls = new Dictionary<string, Func<JObject, Task<object>>>();
        private readonly ConcurrentDictionary<string, TaskCompletionSource<string>> Questions = new ConcurrentDictionary<string, TaskCompletionSource<string>>();

        public Bridge(MainForm form)
        {
            Form = form;

            Ui.Push = (name, data) => Form.Post(JsonConvert.SerializeObject(new { @event = name, data }));
            Ui.Prompt = async (name, data) =>
            {
                string key = Guid.NewGuid().ToString("N");
                var question = Questions[key] = new TaskCompletionSource<string>(TaskCreationOptions.RunContinuationsAsynchronously);
                Ui.Push("prompt", new { key, name, data });
                return await question.Task;
            };

            AddWindow();
            AddAccounts();
            AddLogins();
            AddLaunching();
            AddGames();
            AddPeople();
            AddTools();
        }

        public void Receive(string json)
        {
            var message = JObject.Parse(json);
            var id = message["id"];
            string name = (string)message["op"];
            var arguments = message["args"] as JObject ?? new JObject();

            Task.Run(async () =>
            {
                object result = null;
                string error = null;

                try
                {
                    if (!Calls.TryGetValue(name ?? string.Empty, out var call)) throw new Problem($"Unknown request: {name}");
                    result = await call(arguments);
                }
                catch (Problem problem) { error = problem.Message; }
                catch (OperationCanceledException) { error = string.Empty; }
                catch (Exception problem)
                {
                    Log.Error(name, problem);
                    error = "Something went wrong. Details are in log.txt";
                }

                Form.Post(JsonConvert.SerializeObject(new { id, ok = error == null, result, error }));
            });
        }

        // Short ways to add a request

        private void On(string name, Func<JObject, Task<object>> work) => Calls.Add(name, work);
        private void On(string name, Func<JObject, object> work) => Calls.Add(name, arguments => Task.FromResult(work(arguments)));
        private void Do(string name, Action<JObject> work) => Calls.Add(name, arguments => { work(arguments); return Task.FromResult<object>(null); });
        private void Do(string name, Func<JObject, Task> work) => Calls.Add(name, async arguments => { await work(arguments); return null; });

        private static string Text(JObject arguments, string name) => ((string)arguments[name] ?? string.Empty).Trim();
        private static bool Flag(JObject arguments, string name) => (bool?)arguments[name] == true;
        private static string[] Ids(JObject arguments) => (arguments["ids"] as JArray)?.Select(id => (string)id).ToArray() ?? new string[0];
        private static Account One(JObject arguments) => Accounts.Need((string)arguments["id"]);
        private static List<Account> Many(JObject arguments) => Accounts.Need(Ids(arguments));

        private static void Open(string target) => Process.Start(new ProcessStartInfo(target) { UseShellExecute = true })?.Dispose();

        private static Task Copy(string text) => OnUi.Run(() =>
        {
            if (string.IsNullOrEmpty(text)) throw new Problem("There is nothing to copy");
            Clipboard.SetDataObject(text, true, 10, 50);
        });

        private Task<string> PickFile(string title, string filter) => OnUi.Run(() =>
        {
            using var dialog = new OpenFileDialog { Title = title, Filter = filter, CheckFileExists = true };
            return dialog.ShowDialog(Form) == DialogResult.OK ? dialog.FileName : throw new OperationCanceledException();
        });

        // Window and settings

        private void AddWindow()
        {
            Do("window.mode", a => OnUi.Run(() => Form.SetMode(Text(a, "mode"))));
            Do("window.grab", a => OnUi.Run(() => Form.Grab(Text(a, "edge"))));
            Do("window.maximize", a => OnUi.Run(Form.ToggleMaximized));
            Do("window.minimize", a => OnUi.Run(() => Form.WindowState = FormWindowState.Minimized));
            Do("window.exit", a => OnUi.Run(Form.Exit));
            Do("answer", a => { if (Questions.TryRemove(Text(a, "key"), out var question)) question.TrySetResult((string)a["value"]); });

            On("start.settings", a =>
            {
                Places.Load();
                GameStore.Load();
                try { Engine.RepairStartup(); } catch (Exception error) { Log.Warn($"Startup entry: {error.Message}"); }

                return new
                {
                    version = Updater.CurrentText,
                    updated = Program.Updated,
                    data = Paths.Data,
                    settings = Settings.All(),
                    theme = Theme.Load(),
                    places = Places.View(),
                    games = GameStore.View(),
                    gamesBroken = GameStore.WasUnreadable,
                    startup = Engine.RunsAtStartup,
                    multi = MultiRoblox.View()
                };
            });

            On("start.accounts", a =>
            {
                Accounts.Load();
                return Door();
            });

            Do("start.ready", a => { if (Accounts.Status == Accounts.State.Ready || Accounts.Status == Accounts.State.New) Engine.Start(); });

            Do("settings.set", a =>
            {
                string section = Text(a, "section"), name = Text(a, "name");
                if (!Settings.Known(section, name)) throw new Problem("Unknown setting");

                Settings.Set(section, name, (string)a["value"]);
                if (section == "General" && name == "WindowScale" || section == "Interface" && name == "AlwaysOnTop" || section == "Developer") OnUi.Run(Form.ApplySettings);
            });

            Do("settings.prompts", a => Settings.Clear("Prompts"));
            Do("settings.startup", a => { Engine.RunsAtStartup = Flag(a, "on"); });
            Do("settings.folder", a => Open(Paths.Data));
            Do("settings.log", a => { if (!File.Exists(Paths.Log)) throw new Problem("The log is empty"); Open(Paths.Log); });

            On("settings.clientFile", async a =>
            {
                if (Flag(a, "clear")) { ClientSettings.Use(null); return string.Empty; }
                ClientSettings.Use(await PickFile("Pick a ClientAppSettings.json", "JSON (*.json)|*.json|All files|*.*"));
                return Settings.Get("General", "CustomClientSettings");
            });

            Do("theme.save", a => Theme.Save(a.ToObject<Dictionary<string, string>>()));
            On("theme.reset", a => Theme.Reset());
            On("theme.import", async a =>
            {
                var values = Theme.Load(await PickFile("Pick a RAMTheme.ini", "Themes (*.ini)|*.ini|All files|*.*"));
                Theme.Save(values);
                return values;
            });

            On("update.check", async a => await Updater.Check());
            Do("update.install", a => Updater.Install());

            Do("link", a =>
            {
                var links = new Dictionary<string, string>
                {
                    ["license"] = "https://github.com/AstolfoHarem/Caliburn-Account-Manager/blob/main/LICENSE",
                    ["project"] = Updater.Project,
                    ["nopecha"] = "https://nopecha.com/",
                    ["roblox"] = "https://www.roblox.com/download"
                };

                Open(links.TryGetValue(Text(a, "name"), out string url) ? url : throw new Problem("Unknown link"));
            });

            // Page of a game, user or item, opened in the normal browser without any login.
            Do("link.roblox", a =>
            {
                if (!long.TryParse(Text(a, "id"), out long id)) throw new Problem("This page does not exist");
                string kind = Text(a, "kind");
                Open(kind == "user" ? $"https://www.roblox.com/users/{id}/profile" : kind == "item" ? $"https://www.roblox.com/catalog/{id}" : $"https://www.roblox.com/games/{id}");
            });
        }

        /// <summary>Whether the accounts are open, locked or could not be read.</summary>
        private static object Door() => new
        {
            state = Accounts.Status.ToString().ToLowerInvariant(),
            problem = Accounts.LoadProblem,
            backup = Accounts.HasBackup,
            password = Accounts.HasPassword,
            accounts = Accounts.Status == Accounts.State.Ready ? Accounts.All.Select(Accounts.View) : null
        };

        // Accounts

        private void AddAccounts()
        {
            On("accounts.unlock", a => { Accounts.Unlock((string)a["password"]); Engine.Start(); return Door(); });
            On("accounts.startOver", a => { Accounts.StartOver(); Engine.Start(); return Door(); });
            On("accounts.useBackup", a => { Accounts.UseBackup(); if (Accounts.Status == Accounts.State.Ready) Engine.Start(); return Door(); });

            Do("accounts.protect", a => Accounts.Protect((string)a["password"], (string)a["current"]));

            On("accounts.import", async a =>
            {
                string folder = Text(a, "folder");

                if (folder.Length == 0)
                    folder = await OnUi.Run(() =>
                    {
                        using var dialog = new OpenFileDialog { Title = "Pick AccountData.json of the other account manager", Filter = "AccountData.json|AccountData.json*|All files|*.*", CheckFileExists = true };
                        return dialog.ShowDialog(Form) == DialogResult.OK ? dialog.FileName : throw new OperationCanceledException();
                    });

                var result = Accounts.Import(folder, (string)a["password"]);
                Engine.Start();
                Faces();
                return new { folder, result };
            });

            On("accounts.addCookies", async a =>
            {
                var result = await Accounts.AddCookies((string)a["text"]);
                Engine.Start();
                Faces();
                return result;
            });

            Do("accounts.edit", a => Accounts.Edit(Ids(a), a["values"] as JObject ?? new JObject()));
            Do("accounts.remove", a => Accounts.Remove(Ids(a)));
            Do("accounts.move", a => Accounts.Move(Ids(a), (string)a["target"], Flag(a, "after"), (string)a["group"]));
            Do("accounts.renameGroup", a => Accounts.RenameGroup(Text(a, "from"), Text(a, "to")));
            Do("accounts.sort", a => Accounts.SortByName());
            On("accounts.clearSaved", a => Accounts.ClearSavedGames());
            Do("accounts.check", a => Accounts.CheckSessions(Many(a)));
            Do("accounts.presence", a => Presence.Update(Accounts.All));

            On("accounts.fields", a => One(a).Fields.OrderBy(field => field.Key).Select(field => new { name = field.Key, value = field.Value }));
            Do("accounts.setField", a =>
            {
                string name = Text(a, "name");
                if (name.Length == 0) throw new Problem("Enter a name");
                One(a).SetField(name, (string)a["value"]);
                Accounts.Save();
            });

            Do("accounts.dump", async a =>
            {
                Directory.CreateDirectory(Paths.Dumps);

                foreach (var account in Many(a))
                {
                    string file = Path.Combine(Paths.Dumps, string.Join("_", account.Username.Split(Path.GetInvalidFileNameChars())) + ".txt");
                    File.WriteAllText(file, await account.Details());
                    Open(file);
                }
            });

            On("accounts.copy", async a =>
            {
                var accounts = Many(a);
                string what = Text(a, "what");

                if (new[] { "token", "ticket", "playerLink", "appLink" }.Contains(what) && !Settings.On("Developer", "DevMode")) throw new Problem("Turn on developer mode first");
                if ((what == "password" || what == "combo") && accounts.All(account => string.IsNullOrEmpty(account.Password))) throw new Problem("No password is saved for this account");

                var lines = new List<string>();

                foreach (var account in accounts)
                    lines.Add(what switch
                    {
                        "username" => account.Username,
                        "password" => account.Password,
                        "combo" => $"{account.Username}:{account.Password}",
                        "userId" => account.UserID.ToString(),
                        "profile" => $"https://www.roblox.com/users/{account.UserID}/profile",
                        "group" => account.Group,
                        "token" => account.SecurityToken,
                        "ticket" => await account.GetTicket(),
                        "appLink" => Launcher.Link(await account.GetTicket(), null, account.Tracker),
                        "playerLink" => Launcher.Link(await account.GetTicket(), (await Destination.Parse(Text(a, "place"), Text(a, "job"), account)).Url(account.Tracker), account.Tracker),
                        _ => throw new Problem("Nothing to copy")
                    });

                await Copy(string.Join(Environment.NewLine, lines));
                return lines.Count;
            });

            Do("copy", a => Copy((string)a["text"]));
            On("faces", async a => await Avatars.Headshots(Accounts.All.Select(account => account.UserID)));
        }

        private static void Faces() => Ui.Background("Pictures", async () => Ui.Push("faces", await Avatars.Headshots(Accounts.All.Select(account => account.UserID))));

        // Browsers and logging in

        private static CancellationTokenSource LoginQueue;

        private void AddLogins()
        {
            On("browsers", a => new { list = Browsers.Browsers.List(Flag(a, "refresh")), current = Browsers.Browsers.Current.id });
            Do("browsers.pick", async a =>
            {
                string id = Text(a, "id");
                if (Browsers.Browsers.List().All(browser => browser.id != id)) throw new Problem("This browser is no longer installed");
                Settings.Set("General", "Browser", id);
                await Browsers.Browsers.Prepare(id);
            });
            Do("browsers.stop", a => Browsers.Browsers.StopDownload());
            Do("browsers.reinstall", a => Browsers.Browsers.Reinstall(Text(a, "id")));
            On("browsers.manual", a => Browsers.Browsers.Manual(Text(a, "id")));
            Do("browsers.manualLink", a =>
            {
                var links = JObject.FromObject(Browsers.Browsers.Manual(Text(a, "id")));
                foreach (string link in new[] { (string)links["link"] }.Concat(links["more"]?.Select(more => (string)more) ?? new string[0])) Open(link);
            });

            On("login", async a =>
            {
                var account = await Browsers.Browsers.Open(new BrowserJob { Login = true, Url = "https://www.roblox.com/login" });
                if (account != null) { Engine.Start(); Faces(); }
                return account?.Username;
            });

            On("login.again", async a =>
            {
                var old = One(a);
                var account = await Browsers.Browsers.Open(new BrowserJob { Login = true, Url = "https://www.roblox.com/login", User = old.Username, Password = old.Password });
                return account?.Username;
            });

            On("login.bulk", async a =>
            {
                var logins = ((string)a["text"] ?? string.Empty).Split('\n').Select(line => line.Trim()).Where(line => line.Contains(":"))
                    .Select(line => new { user = line.Substring(0, line.IndexOf(':')).Trim(), password = line.Substring(line.IndexOf(':') + 1) })
                    .Where(login => login.user.Length > 0 && login.password.Length > 0).ToList();

                if (logins.Count == 0) throw new Problem("Enter one login per line, as User:Password");

                LoginQueue?.Cancel();
                var stop = LoginQueue = new CancellationTokenSource();
                await Browsers.Browsers.Prepare(Browsers.Browsers.Current.id);

                // Two windows at a time, each in its own place on the screen.
                var areas = Browsers.Browsers.Grid(455, 485);
                var open = new List<Task>();
                int done = 0, added = 0;

                for (int i = 0; i < logins.Count && !stop.IsCancellationRequested; i++)
                {
                    var login = logins[i];
                    var area = areas[i % areas.Count];

                    open.Add(Task.Run(async () =>
                    {
                        try { if (await Browsers.Browsers.Open(new BrowserJob { Login = true, Url = "https://www.roblox.com/login", User = login.user, Password = login.password, Area = area }) != null) Interlocked.Increment(ref added); }
                        catch (Problem problem) { Ui.Bad($"{login.user}: {problem.Message}"); }
                        finally { Ui.Push("progress", new { name = "logins", done = Interlocked.Increment(ref done), total = logins.Count }); }
                    }));

                    if (open.Count == 2 || i == logins.Count - 1) { await Task.WhenAll(open); open.Clear(); }
                }

                if (added > 0) { Engine.Start(); Faces(); }
                return new { added, total = logins.Count, stopped = stop.IsCancellationRequested };
            });

            Do("login.stop", a => LoginQueue?.Cancel());

            On("login.custom", async a =>
            {
                string url = Text(a, "url"), script = (string)a["script"];
                if (!Uri.TryCreate(url, UriKind.Absolute, out var address) || !address.Scheme.StartsWith("http")) throw new Problem("Enter a full link, starting with https://");

                int count = Math.Min(Math.Max((int?)a["count"] ?? 1, 1), 15);
                await Browsers.Browsers.Prepare(Browsers.Browsers.Current.id);

                var areas = Browsers.Browsers.Grid(550, 440);
                var added = await Task.WhenAll(Enumerable.Range(0, count).Select(i => Task.Run(() => Browsers.Browsers.Open(new BrowserJob { Login = true, Url = url, Script = script, Area = areas[i % areas.Count] }))));

                if (added.Any(account => account != null)) { Engine.Start(); Faces(); }
                return added.Count(account => account != null);
            });

            // Opens a page while signed in. The answer comes once the page is there, not when it closes.
            Do("browse", async a =>
            {
                string url = Text(a, "url"), group = Text(a, "group"), script = (string)a["script"];

                if (group.Length > 0)
                {
                    var match = System.Text.RegularExpressions.Regex.Match(group, @"(?:groups|communities)/(\d+)|^(\d+)$");
                    if (!match.Success) throw new Problem("Enter a group link or its ID");
                    url = $"https://www.roblox.com/groups/{(match.Groups[1].Success ? match.Groups[1].Value : match.Groups[2].Value)}";
                }
                else if (url.Length == 0) url = "https://www.roblox.com/home";
                else if (!Uri.TryCreate(url, UriKind.Absolute, out var address) || !address.Scheme.StartsWith("http")) throw new Problem("Enter a full link, starting with https://");

                foreach (var account in Many(a))
                    await Browsers.Browsers.Open(new BrowserJob { Account = account, Url = url, Script = script, JoinGroup = group.Length > 0 });
            });
        }

        // Starting Roblox

        private void AddLaunching()
        {
            On("launch", async a =>
            {
                var accounts = Many(a);
                string place = Text(a, "place"), job = Text(a, "job"), follow = Text(a, "follow");

                var target = follow.Length > 0 ? await Launcher.FollowUser(follow) : place.Length == 0 && job.Length == 0 ? null : await Destination.Parse(place, job, accounts[0]);

                // Without a place, every account goes to the game saved for it.
                var each = new Dictionary<string, Destination>();
                foreach (var account in accounts)
                    each[account.Id] = target ?? (account.Field(Account.SavedPlace).Length > 0 ? await Destination.Parse(account.Field(Account.SavedPlace), account.Field(Account.SavedJob), account) : throw new Problem("Enter a Place ID"));

                if (target?.Place > 0 && target.Follow == 0) Ui.Background("Recent game", () => Places.Remember(target.Place));
                return await Launcher.LaunchAll(accounts, account => each[account.Id]);
            });

            Do("launch.cancel", a => Launcher.Cancel());

            Do("launch.app", async a =>
            {
                foreach (var account in Many(a)) Launcher.Start(new ProcessStartInfo(Launcher.Link(await account.GetTicket(), null, account.Tracker)) { UseShellExecute = true });
            });

            On("players", async a =>
            {
                var ids = Ids(a);
                var trackers = new HashSet<string>(Accounts.All.Where(account => ids.Contains(account.Id)).Select(account => account.BrowserTrackerID).Where(tracker => !string.IsNullOrEmpty(tracker)));
                var players = (Text(a, "do") == "close" ? Players.Every() : Players.All()).Where(player => ids.Length == 0 || trackers.Contains(player.Tracker)).ToList();
                if (players.Count == 0) throw new Problem("Roblox is not running");

                switch (Text(a, "do"))
                {
                    case "close": await Task.WhenAll(players.Select(Players.Close)); break;
                    case "minimize": players.ForEach(player => Players.Minimize(player)); break;
                    case "show": players.ForEach(player => Players.Show(player)); break;
                    case "count": break;
                    default: throw new Problem("Unknown request");
                }

                return players.Count;
            });

            On("players.windows", a => Players.Every().Count(player => player.Window != IntPtr.Zero));
            On("players.closeAll", async a => await Players.CloseAll());
            Do("multi.fix", async a => await Engine.CheckMulti(true));

            On("version", a => Launcher.Version);
            Do("version.set", async a => { Launcher.Version = Text(a, "version"); if (Launcher.Version.Length == 0) await Launcher.LoadVersion(); });

            On("control.sources", async a => await AccountControl.Sources());
            On("control.join", async a => await AccountControl.JoinSource());

            On("watcher.logs", a => Watcher.OpenLogs());
            On("watcher.handle", a => { if (Flag(a, "open")) Watcher.ShowHandleTerms(); return Watcher.HandleAccepted; });
        }

        // Games and servers

        private void AddGames()
        {
            On("places.search", async a => await Places.Search((string)a["term"], (string)a["page"]));
            On("places.get", async a => await Places.Get(Destination.PlaceIn(Text(a, "place")) ?? Places.RecentByName(Text(a, "place")) ?? throw new Problem("Enter a Place ID or a game link")));
            On("places.universe", async a =>
            {
                long place = Destination.PlaceIn(Text(a, "place")) ?? throw new Problem("Enter a Place ID or a game link");
                long universe = await Places.Universe(place);
                return universe > 0 ? universe.ToString() : throw new Problem("Roblox does not know this game");
            });
            On("places.inside", async a => await Places.InUniverse(long.TryParse(Text(a, "universe"), out long universe) ? universe : throw new Problem("Enter a Universe ID")));
            Do("places.forget", a => Places.Forget((long)a["place"]));

            On("favorites.add", async a =>
            {
                string job = Text(a, "job");
                var target = await Destination.Parse(Text(a, "place"), job);
                return await Places.AddFavorite(target.Place, target.Private || job.StartsWith("VIP:") ? job : null, Text(a, "name"), target.LinkCode);
            });
            Do("favorites.rename", a => Places.RenameFavorite(Text(a, "id"), Text(a, "name")));
            On("favorites.check", async a => await PrivateServers.Check(a["ids"]?.ToObject<string[]>(), Flag(a, "again")));
            Do("favorites.remove", a => Places.RemoveFavorite(Text(a, "id")));

            On("servers.list", async a => await Servers.List(await PlaceOf(a), Accounts.Find((string)a["id"]) ?? Accounts.AnyLogin()));
            On("servers.find", async a => await Servers.FindPlayer(await PlaceOf(a), Text(a, "user")));
            Do("servers.stop", a => Servers.Cancel());
            Do("servers.regions", a => Servers.Regions(Ids(a), Destination.PlaceIn(Text(a, "main")) ?? 0));

            Do("store.set", a => GameStore.Set(Text(a, "account"), (a["games"] as JArray)?.ToObject<List<StoredGame>>() ?? new List<StoredGame>()));
            On("store.photo", a =>
            {
                try { return GameStore.AddPhoto(Convert.FromBase64String((string)a["data"])); }
                catch (FormatException) { throw new Problem("This picture could not be read"); }
            });
        }

        private static async Task<long> PlaceOf(JObject arguments) => (await Destination.Parse(Text(arguments, "place"), null)).Place;

        // Friends, avatar and account settings

        private void AddPeople()
        {
            On("me.info", async a =>
            {
                var account = One(a);
                var robux = account.Robux();
                var pin = account.PinLocked();
                await Task.WhenAll(robux, pin);
                return new { robux = robux.Result, pin = pin.Result };
            });

            On("me.privacy", async a =>
            {
                var (value, options) = await One(a).GetPrivacy("whoCanJoinMeInExperiences");
                return new { value, options };
            });
            Do("me.setPrivacy", a => One(a).SetPrivacy("whoCanJoinMeInExperiences", Text(a, "value")));

            Do("me.pin", a => One(a).UnlockPin(Text(a, "pin")));
            Do("me.password", a => One(a).ChangePassword((string)a["current"], (string)a["next"]));
            Do("me.email", a => One(a).ChangeEmail((string)a["password"], Text(a, "email")));
            Do("me.displayName", a => One(a).SetDisplayName(Text(a, "name")));
            Do("me.signOutOthers", a => One(a).SignOutOthers());

            On("me.friend", async a =>
            {
                int sent = 0;
                string problem = null;

                foreach (var account in Many(a))
                    try { await account.AddFriend(Text(a, "user")); sent++; }
                    catch (Problem error) { problem = $"{account.Username}: {error.Message}"; }

                return sent > 0 ? new { sent, problem } : throw new Problem(problem);
            });

            On("me.block", async a => await One(a).ToggleBlock(Text(a, "user")));
            On("me.unblockAll", async a => await One(a).UnblockAll());

            On("me.enterCode", async a =>
            {
                string code = Text(a, "code").ToUpperInvariant();
                if (code.Length != 6) throw new Problem("The code has 6 letters or digits");
                var (device, location) = await One(a).EnterCode(code);
                return new { device, location };
            });
            Do("me.confirmCode", a => One(a).ConfirmCode(Text(a, "code").ToUpperInvariant()));

            On("clipboard.code", async a => await OnUi.Run(() =>
            {
                string text = Clipboard.ContainsText() ? Clipboard.GetText().Trim() : string.Empty;
                return text.Length == 6 && text.All(char.IsLetterOrDigit) ? text.ToUpperInvariant() : string.Empty;
            }));

            On("outfits", async a => await Avatars.Outfits(Text(a, "user")));
            On("outfits.get", async a => await Avatars.Outfit(Text(a, "id")));
            On("avatar.get", async a => await Avatars.Wearing(One(a)));
            On("avatar.wear", async a =>
            {
                string json = (string)a["json"] ?? await Avatars.Outfit(Text(a, "outfit"));
                var missing = new List<object>();
                foreach (var account in Many(a)) missing.AddRange((await Avatars.Wear(account, json)).Select(item => new { id = account.Id, item }));
                return missing;
            });
            On("avatar.buy", async a => await Avatars.Buy(One(a), Text(a, "item")));
        }

        private void AddTools()
        {
            Do("log", a => Log.Warn($"Page: {Text(a, "text")}"));
        }
    }
}
