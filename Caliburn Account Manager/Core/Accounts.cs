using Newtonsoft.Json;
using Newtonsoft.Json.Linq;
using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace Caliburn
{
    /// <summary>The saved accounts: loading, saving, adding, sorting and grouping.</summary>
    public static class Accounts
    {
        public enum State { New, Locked, Broken, Ready }

        public static readonly object Gate = new object();
        private static readonly object SaveGate = new object();
        private static readonly ConcurrentDictionary<long, Account> Dirty = new ConcurrentDictionary<long, Account>();

        private static List<Account> List = new List<Account>();
        private static byte[] PasswordHash;
        private static Timer PushTimer, SaveTimer;

        public static State Status { get; private set; } = State.Broken; // until the file was looked at
        public static string LoadProblem { get; private set; }
        public static bool HasPassword => PasswordHash != null;

        /// <summary>The account last used, for lookups that need any login.</summary>
        public static Account LastValid;

        public static List<Account> All { get { lock (Gate) return List.ToList(); } }
        public static int Count { get { lock (Gate) return List.Count; } }

        public static Account Find(string id)
        {
            lock (Gate) return List.FirstOrDefault(account => account.Id == id);
        }

        public static Account Need(string id) => Find(id) ?? throw new Problem("Pick an account first");

        public static List<Account> Need(IEnumerable<string> ids)
        {
            var wanted = new HashSet<string>(ids ?? new string[0]);
            var found = All.Where(account => wanted.Contains(account.Id)).ToList();
            return found.Count > 0 ? found : throw new Problem("Pick an account first");
        }

        public static Account AnyLogin()
        {
            var login = LastValid;
            if (login != null && login.Session != Session.Expired && Find(login.Id) != null) return login;
            return All.Where(account => account.Session != Session.Expired).OrderByDescending(account => account.LastUse).FirstOrDefault();
        }

        // Telling the window

        /// <summary>Marks an account as changed. Changes are sent together a few times a second.</summary>
        public static void Changed(Account account)
        {
            if (account == null) return;
            Dirty[account.UserID] = account;

            lock (Gate)
                (PushTimer ??= new Timer(_ => Flush())).Change(60, Timeout.Infinite);
        }

        private static void Flush()
        {
            var changed = new List<object>();

            foreach (long id in Dirty.Keys.ToArray())
                if (Dirty.TryRemove(id, out var account) && Find(account.Id) != null)
                    changed.Add(View(account));

            if (changed.Count > 0) Ui.Push("accounts", new { changed });
        }

        public static void PushAll() => Ui.Push("accounts", new { all = All.Select(View) });

        /// <summary>What the window gets to see. Cookies and passwords never leave this side.</summary>
        public static object View(Account account)
        {
            double unused = (DateTime.Now - account.LastUse).TotalDays;

            return new
            {
                id = account.Id,
                user = account.Username,
                alias = account.Alias ?? string.Empty,
                desc = account.Description ?? string.Empty,
                group = string.IsNullOrWhiteSpace(account.Group) ? "Default" : account.Group,
                fav = account.Field(Account.FavoriteField) == "true",
                used = account.LastUse.Year < 2000 ? 0 : new DateTimeOffset(account.LastUse).ToUnixTimeMilliseconds(),
                aging = account.LastUse.Year < 2000 || unused <= 20 ? -1 : Math.Min((unused - 20) / 10, 1),
                state = Launcher.Running(account) ? "running" : account.Session == Session.Expired ? "expired" : account.Session == Session.Good ? "idle" : "unknown",
                expired = account.Session == Session.Expired,
                launching = account.Launching,
                presence = account.Presence == null ? null : new { type = (int)account.Presence.Type, text = account.Presence.Text, place = account.Presence.Place?.ToString(), job = account.Presence.Job },
                hasPassword = !string.IsNullOrEmpty(account.Password),
                savedPlace = account.Field(Account.SavedPlace),
                savedJob = account.Field(Account.SavedJob),
                keepCookie = account.Field(Account.NoRefresh) == "true"
            };
        }

        // Loading

        public static void Load()
        {
            LoadProblem = null;

            if (!File.Exists(Paths.Accounts) || new FileInfo(Paths.Accounts).Length == 0)
            {
                Status = File.Exists(Paths.Accounts) ? State.Ready : State.New;
                return;
            }

            // Whatever goes wrong here, the list must not count as open: an empty list would be saved over the file.
            Status = State.Broken;

            try
            {
                byte[] data = ReadFile();
                if (Cryptography.HasPassword(data)) { Status = State.Locked; return; }

                Use(Parse(Cryptography.Read(data)));
                Status = State.Ready;
            }
            catch (Exception error)
            {
                Log.Error("Accounts could not be read", error);
                LoadProblem = "The saved accounts could not be read";
                try { KeepCopy(); LoadProblem += ". A copy was kept as AccountData.json.bak"; }
                catch (Exception copy) { Log.Error("The file could not be copied", copy); }
            }
        }

        /// <summary>A sync program or virus scanner can hold the file for a moment.</summary>
        private static byte[] ReadFile()
        {
            for (int attempt = 0; ; attempt++)
                try { return File.ReadAllBytes(Paths.Accounts); }
                catch (IOException) when (attempt < 10) { Thread.Sleep(200); }
        }

        private static void KeepCopy() => File.Copy(Paths.Accounts, Paths.Accounts + ".bak", true);

        /// <summary>Before a file that could not be read is replaced.</summary>
        private static void KeepUnreadable()
        {
            if (Status != State.Broken || !File.Exists(Paths.Accounts)) return;
            try { KeepCopy(); }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException) { throw new Problem("AccountData.json is in use by another program. Try again in a moment"); }
        }

        public static void Unlock(string password)
        {
            CheckPassword(password);
            byte[] hash = Cryptography.Hash(password);

            Use(Parse(Open(File.ReadAllBytes(Paths.Accounts), hash)));
            PasswordHash = Cryptography.Hide(hash);
            Status = State.Ready;
        }

        /// <summary>Starts with an empty list after a file could not be read. The unreadable file stays as .bak.</summary>
        public static void StartOver()
        {
            if (Status != State.Broken) throw new Problem("The accounts are already open");
            KeepUnreadable();
            Use(new List<Account>());
            Status = State.Ready;
        }

        private static string Open(byte[] data, byte[] hash)
        {
            try { return Cryptography.Unlock(data, hash); }
            catch (CryptographicException) { throw new Problem("Wrong password"); }
        }

        private static List<Account> Parse(string json)
        {
            var accounts = JsonConvert.DeserializeObject<List<Account>>(json) ?? new List<Account>();
            accounts.RemoveAll(account => account == null || account.UserID <= 0 || string.IsNullOrEmpty(account.Username));

            foreach (var account in accounts)
            {
                account.Fields ??= new Dictionary<string, string>();
                if (string.IsNullOrWhiteSpace(account.Group)) account.Group = "Default";
            }

            return accounts;
        }

        private static void Use(List<Account> accounts)
        {
            lock (Gate) List = accounts;
            LastValid = accounts.OrderByDescending(account => account.LastUse).FirstOrDefault();
        }

        // Saving

        /// <summary>Saves a moment later, so a burst of changes is written once.</summary>
        public static void Save()
        {
            lock (Gate)
                (SaveTimer ??= new Timer(_ => SaveNow())).Change(400, Timeout.Infinite);
        }

        public static void SaveNow()
        {
            lock (SaveGate)
            {
                if (Status != State.Ready) return; // never write over a file that has not been opened

                try
                {
                    string json;
                    lock (Gate) json = JsonConvert.SerializeObject(List);

                    byte[] data = HasPassword ? Cryptography.Lock(json, Cryptography.Show(PasswordHash))
                        : File.Exists(Paths.NoEncryption) ? new System.Text.UTF8Encoding(false).GetBytes(json)
                        : Cryptography.Protect(json);

                    var saved = new FileInfo(Paths.Accounts);
                    var backup = new FileInfo(Paths.Accounts + ".backup");

                    if (saved.Exists && saved.Length > 0 && (!backup.Exists || (DateTime.Now - backup.LastWriteTime).TotalHours > 8))
                    {
                        saved.CopyTo(backup.FullName, true);
                        File.SetLastWriteTime(backup.FullName, DateTime.Now);
                    }

                    Paths.WriteSafely(Paths.Accounts, data);
                }
                catch (Exception error)
                {
                    Log.Error("Accounts could not be saved", error);
                    Ui.Bad("The accounts could not be saved. Check that the folder is not read-only");
                }
            }
        }

        /// <summary>Writes a pending save right away, when the app closes.</summary>
        public static void Finish()
        {
            bool pending;
            lock (Gate) pending = SaveTimer != null;
            if (pending) SaveNow();
        }

        // Protection

        private static void CheckPassword(string password)
        {
            if ((password ?? string.Empty).Length < 4) throw new Problem("The password needs 4 or more characters");
        }

        /// <summary>Chooses how the file is protected: an empty password means by Windows.</summary>
        public static void Protect(string password, string current)
        {
            if (Status == State.Locked || Status == State.Broken) throw new Problem("Open the accounts first");

            if (HasPassword && File.Exists(Paths.Accounts))
            {
                CheckPassword(current);
                Open(File.ReadAllBytes(Paths.Accounts), Cryptography.Hash(current));
            }

            if (string.IsNullOrEmpty(password)) PasswordHash = null;
            else
            {
                CheckPassword(password);
                PasswordHash = Cryptography.Hide(Cryptography.Hash(password));
            }

            Status = State.Ready;
            SaveNow();

            // The old backup would still open the old way.
            if (File.Exists(Paths.Accounts + ".backup")) File.Copy(Paths.Accounts, Paths.Accounts + ".backup", true);
        }

        /// <summary>An older copy that can be opened when the saved file is missing, empty or broken.</summary>
        public static bool HasBackup => File.Exists(Paths.Accounts + ".backup") && new FileInfo(Paths.Accounts + ".backup").Length > 0;

        public static void UseBackup()
        {
            if (!HasBackup) throw new Problem("There is no backup");

            if (File.Exists(Paths.Accounts))
            {
                File.Copy(Paths.Accounts, Paths.Accounts + ".old", true);
                File.Delete(Paths.Accounts);
            }

            File.Copy(Paths.Accounts + ".backup", Paths.Accounts);
            PasswordHash = null;
            Load();
            PushAll();
        }

        // Another manager's folder

        /// <summary>Copies accounts, favorites and recent games from the folder of another account manager. That folder is only read.</summary>
        public static object Import(string folder, string password)
        {
            string file = Directory.Exists(folder) ? Path.Combine(folder, "AccountData.json") : folder;
            if (!File.Exists(file)) throw new Problem("There is no AccountData.json in that folder");
            if (string.Equals(Path.GetFullPath(file), Path.GetFullPath(Paths.Accounts), StringComparison.OrdinalIgnoreCase)) throw new Problem("These accounts are already open");

            if (Status == State.Locked) throw new Problem("Unlock the accounts first");

            byte[] data = File.ReadAllBytes(file);
            List<Account> found;

            if (Cryptography.HasPassword(data))
            {
                if (string.IsNullOrEmpty(password)) return new { locked = true };
                CheckPassword(password);
                found = Parse(Open(data, Cryptography.Hash(password)));
            }
            else
                try { found = Parse(Cryptography.Read(data)); }
                catch (Exception error) when (error is CryptographicException || error is JsonException)
                {
                    throw new Problem("These accounts were saved by another Windows user or PC, so they can't be opened here");
                }

            KeepUnreadable();
            int added = 0, updated = 0;

            lock (Gate)
                foreach (var account in found)
                {
                    int index = List.FindIndex(existing => existing.UserID == account.UserID);

                    if (index < 0) { List.Add(account); added++; }
                    else if (account.LastUse > List[index].LastUse)
                    {
                        List[index].SecurityToken = account.SecurityToken;
                        if (!string.IsNullOrEmpty(account.Password)) List[index].Password = account.Password;
                        List[index].LastUse = account.LastUse;
                        List[index].Session = Session.Unknown;
                        updated++;
                    }
                }

            int games = Places.Import(Path.GetDirectoryName(file));

            Status = State.Ready;
            LastValid = All.OrderByDescending(account => account.LastUse).FirstOrDefault();
            SaveNow();
            PushAll();

            return new { added, updated, games };
        }

        // Changing the list

        /// <summary>Adds the owner of a cookie, or refreshes the account when it is already here.</summary>
        public static async Task<Account> Add(string cookie, string password = null, string json = null)
        {
            var account = await Account.FromCookie(cookie, json);
            if (account == null) return null;

            if (!string.IsNullOrEmpty(password) && Settings.On("General", "SavePasswords")) account.Password = password;

            lock (Gate)
            {
                var existing = List.FirstOrDefault(saved => saved.UserID == account.UserID);

                if (existing != null)
                {
                    existing.SecurityToken = account.SecurityToken;
                    existing.CSRFToken = null;
                    existing.Username = account.Username;
                    existing.LastUse = DateTime.Now;
                    existing.Session = Session.Good;
                    if (account.Password.Length > 0) existing.Password = account.Password;
                    account = existing;
                }
                else
                    List.Add(account);
            }

            if (Status == State.New) Status = State.Ready;

            LastValid = account;
            SaveNow();
            PushAll();
            Ui.Push("added", new { id = account.Id, user = account.Username });

            return account;
        }

        /// <summary>Adds every cookie found in a text. One bad cookie does not stop the rest.</summary>
        public static async Task<object> AddCookies(string text)
        {
            var cookies = Secrets.Find(text).Cast<Match>().Select(match => match.Value).Distinct().ToList();

            if (cookies.Count == 0) // allow cookies pasted without the warning in front
                cookies = (text ?? string.Empty).Split('\n').Select(line => line.Trim()).Where(line => line.Length > 100 && !line.Contains(" ")).Distinct().ToList();

            if (cookies.Count == 0) throw new Problem("There is no Roblox cookie in this text");

            var added = new List<string>();
            int failed = 0;
            string problem = null;

            for (int i = 0; i < cookies.Count; i++)
            {
                Ui.Push("progress", new { name = "cookies", done = i, total = cookies.Count });

                try
                {
                    var account = await Add(cookies[i]);
                    if (account != null) added.Add(account.Username); else failed++;
                }
                catch (Problem error) { failed++; problem = error.Message; }
            }

            Ui.Push("progress", new { name = "cookies", done = cookies.Count, total = cookies.Count });
            return new { added, failed, problem };
        }

        public static void Remove(IEnumerable<string> ids)
        {
            var remove = new HashSet<string>(ids);

            lock (Gate) List.RemoveAll(account => remove.Contains(account.Id));
            if (LastValid != null && remove.Contains(LastValid.Id)) LastValid = null;

            Save();
            PushAll();
        }

        public static void Edit(IEnumerable<string> ids, JObject values)
        {
            foreach (var account in Need(ids))
            {
                lock (Gate)
                {
                    if (values["alias"] is JToken alias) account.Alias = Cut(alias, Account.AliasLimit);
                    if (values["desc"] is JToken description) account.Description = Cut(description, Account.DescriptionLimit);
                    if (values["group"] is JToken group) account.Group = GroupName((string)group);
                    if (values["password"] is JToken password) account.Password = Cut(password, 5000);
                }

                if (values["fav"] is JToken favorite) account.SetField(Account.FavoriteField, (bool)favorite ? "true" : null);
                if (values["keepCookie"] is JToken keep) account.SetField(Account.NoRefresh, (bool)keep ? "true" : null);
                if (values["savedPlace"] is JToken place) account.SetField(Account.SavedPlace, ((string)place)?.Trim());
                if (values["savedJob"] is JToken job) account.SetField(Account.SavedJob, ((string)job)?.Trim());

                Changed(account);
            }

            Save();
        }

        private static string Cut(JToken value, int limit)
        {
            string text = (string)value ?? string.Empty;
            return text.Length > limit ? throw new Problem($"This is too long. The limit is {limit} characters") : text;
        }

        private static string GroupName(string name) => string.IsNullOrWhiteSpace(name) ? "Default" : name.Trim();

        /// <summary>Renames a group. With an empty new name its accounts move to Default.</summary>
        public static void RenameGroup(string from, string to)
        {
            lock (Gate)
                foreach (var account in List.Where(account => account.Group == from))
                    account.Group = GroupName(to);

            Save();
            PushAll();
        }

        /// <summary>Moves accounts in front of or behind another one, into its group.</summary>
        public static void Move(IEnumerable<string> ids, string target, bool after, string group)
        {
            var moving = Need(ids);

            lock (Gate)
            {
                var anchor = List.FirstOrDefault(account => account.Id == target);
                if (anchor != null && moving.Contains(anchor)) return;

                List.RemoveAll(moving.Contains);

                int index = anchor == null ? List.Count : List.IndexOf(anchor) + (after ? 1 : 0);
                List.InsertRange(index, moving);

                foreach (var account in moving)
                    account.Group = GroupName(group ?? anchor?.Group ?? account.Group);
            }

            Save();
            PushAll();
        }

        public static void SortByName()
        {
            lock (Gate)
                List = List.OrderByDescending(account => account.Username.All(char.IsDigit)).ThenByDescending(account => account.Username.Any(char.IsLetter)).ThenBy(account => account.Username, StringComparer.OrdinalIgnoreCase).ToList();

            Save();
            PushAll();
        }

        /// <summary>Forgets the saved game of every account. Returns how many had one.</summary>
        public static int ClearSavedGames()
        {
            var saved = All.Where(account => account.Field(Account.SavedPlace).Length > 0 || account.Field(Account.SavedJob).Length > 0).ToList();

            foreach (var account in saved)
            {
                account.SetField(Account.SavedPlace, null);
                account.SetField(Account.SavedJob, null);
                Changed(account);
            }

            Save();
            return saved.Count;
        }

        // Looking after sessions

        /// <summary>Checks which logins still work, one after another so Roblox is not flooded.</summary>
        public static async Task CheckSessions(IList<Account> accounts, CancellationToken stop = default)
        {
            for (int i = 0; i < accounts.Count && !stop.IsCancellationRequested; i++)
            {
                await accounts[i].CheckSession();
                Ui.Push("progress", new { name = "sessions", done = i + 1, total = accounts.Count });
                if (i + 1 < accounts.Count) await Task.Delay(400, stop);
            }
        }

        /// <summary>Renews cookies of accounts that were not used for 20 days, at most once a week each.</summary>
        public static async Task RefreshCookies()
        {
            if (!Settings.On("General", "AutoCookieRefresh")) return;

            foreach (var account in All)
            {
                if (account.Session == Session.Expired || account.Field(Account.NoRefresh) == "true") continue;
                if ((DateTime.Now - account.LastUse).TotalDays <= 20 || (DateTime.Now - account.LastAttemptedRefresh).TotalDays < 7) continue;

                Log.Info($"Renewing the cookie of {account.Username}, last used {account.LastUse}");
                account.LastAttemptedRefresh = DateTime.Now;
                Save();

                try { await account.SignOutOthers(); }
                catch (Problem problem) { Log.Warn(problem.Message); }

                await Task.Delay(5000);
            }
        }
    }
}
