using Microsoft.Win32;
using Newtonsoft.Json;
using Newtonsoft.Json.Linq;
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

namespace Caliburn.Browsers
{
    /// <summary>A browser the user can pick.</summary>
    public sealed class BrowserChoice
    {
        public string id, name, note;
        /// <summary>False when it has to be downloaded first.</summary>
        public bool ready = true;
        /// <summary>Whether stealth, extensions, proxies and NopeCHA work in it.</summary>
        public bool extras;

        internal string Path;
    }

    /// <summary>What a window should do once it is open.</summary>
    public sealed class BrowserJob
    {
        public Account Account;
        public string Url = "https://www.roblox.com/home";
        public string Script;
        public bool JoinGroup;

        /// <summary>Waits for a login and adds the account.</summary>
        public bool Login;
        public string User, Password;

        public Rectangle Area = Rectangle.Empty;
    }

    /// <summary>One open browser window with its own temporary profile.</summary>
    internal abstract class BrowserSession
    {
        public bool UsesProxy { get; protected set; }

        public abstract bool Closed { get; }
        public abstract Task Open(Rectangle area);
        public abstract Task Go(string url);
        /// <summary>Runs JavaScript in the page and returns its result as text.</summary>
        public abstract Task<string> Run(string script);
        public abstract Task SetCookie(string value);
        public abstract Task<string> GetCookie();
        public abstract Task Close();
    }

    internal sealed class BrowserConfig
    {
        public Dictionary<string, string> PreNavigateActions { get; set; }
        public List<string> PreNavigateScripts { get; set; }
        public List<string> PostNavigateScripts { get; set; }
        public List<string> CustomArguments { get; set; }

        public static BrowserConfig Load()
        {
            if (!File.Exists(Paths.BrowserConfig)) return new BrowserConfig();

            try { return JsonConvert.DeserializeObject<BrowserConfig>(File.ReadAllText(Paths.BrowserConfig)) ?? new BrowserConfig(); }
            catch (JsonException error)
            {
                Log.Warn($"BrowserConfig.json could not be read: {error.Message}");
                return new BrowserConfig();
            }
        }
    }

    public static class Browsers
    {
        public const string BuiltIn = "builtin", Chromium = "chromium", Cef = "cefsharp";

        private static List<BrowserChoice> Found;
        private static readonly SemaphoreSlim Preparing = new SemaphoreSlim(1);
        private static CancellationTokenSource Download;

        /// <summary>Built-in, installed and downloadable browsers.</summary>
        public static List<BrowserChoice> List(bool refresh = false)
        {
            if (Found == null || refresh) Found = Installed();

            var list = new List<BrowserChoice> { new BrowserChoice { id = BuiltIn, name = "Built-in", note = "Nothing to download" } };
            list.AddRange(Found);
            list.Add(new BrowserChoice { id = Chromium, name = "Chromium", note = ChromiumSession.IsDownloaded ? "Downloaded" : "Downloads about 150 MB", ready = ChromiumSession.IsDownloaded, extras = true });
            list.Add(new BrowserChoice { id = Cef, name = "CefSharp", note = CefFiles.Ready ? "Downloaded" : "Downloads about 170 MB", ready = CefFiles.Ready });
            return list;
        }

        public static BrowserChoice Current
        {
            get
            {
                var list = List();
                string wanted = Settings.Get("General", "Browser");
                return list.FirstOrDefault(browser => browser.id == wanted) ?? list[0];
            }
        }

        private static List<BrowserChoice> Installed()
        {
            var found = new Dictionary<string, BrowserChoice>(StringComparer.OrdinalIgnoreCase);

            foreach (var hive in new[] { RegistryHive.CurrentUser, RegistryHive.LocalMachine })
                foreach (var view in new[] { RegistryView.Registry64, RegistryView.Registry32 })
                    try
                    {
                        using var root = RegistryKey.OpenBaseKey(hive, view);
                        using var clients = root.OpenSubKey(@"SOFTWARE\Clients\StartMenuInternet");

                        foreach (string client in clients?.GetSubKeyNames() ?? new string[0])
                        {
                            using var key = clients.OpenSubKey(client);
                            using var command = key?.OpenSubKey(@"shell\open\command");
                            string file = Regex.Match(command?.GetValue(string.Empty) as string ?? string.Empty, "^\"?([^\"]+?\\.exe)", RegexOptions.IgnoreCase).Groups[1].Value;

                            if (file.Length == 0 || !File.Exists(file) || found.ContainsKey(file)) continue;

                            string program = System.IO.Path.GetFileNameWithoutExtension(file).ToLowerInvariant();
                            if (program == "iexplore") continue;

                            bool firefox = File.Exists(System.IO.Path.Combine(System.IO.Path.GetDirectoryName(file), "xul.dll"));
                            string name = (key.GetValue(string.Empty) as string) is string shown && shown.Length > 0 ? shown : FileVersionInfo.GetVersionInfo(file).ProductName ?? client;

                            found[file] = new BrowserChoice
                            {
                                id = $"{(firefox ? "firefox" : "installed")}:{program}",
                                name = name.Replace(" Stable", string.Empty).Replace(" Internet Browser", string.Empty),
                                note = "Installed",
                                extras = !firefox,
                                Path = file
                            };
                        }
                    }
                    catch (Exception error) when (error is System.Security.SecurityException || error is UnauthorizedAccessException || error is IOException) { }

            var list = found.Values.OrderBy(browser => browser.name).ToList();

            // Two versions of one browser, for example Firefox and Firefox Nightly.
            foreach (var group in list.GroupBy(browser => browser.id).Where(group => group.Count() > 1).ToList())
                foreach (var browser in group.Skip(1))
                    browser.id += $"@{System.IO.Path.GetDirectoryName(browser.Path)}";

            return list;
        }

        // Downloads

        /// <summary>Gets a browser ready, downloading it when needed. The window shows the progress.</summary>
        public static async Task Prepare(string id)
        {
            var browser = List().FirstOrDefault(entry => entry.id == id) ?? throw new Problem("This browser is no longer installed");
            if (browser.ready) return;

            await Preparing.WaitAsync();

            try
            {
                if (List().First(entry => entry.id == id).ready) return;

                Download = new CancellationTokenSource();
                double last = -1;

                var progress = new Progress<double>(share =>
                {
                    if (share - last < 0.005 && share < 1) return;
                    last = share;
                    Ui.Push("browser", new { id, browser.name, share });
                });

                Ui.Push("browser", new { id, browser.name, share = 0.0 });

                if (id == Chromium) await ChromiumSession.Download(progress, Download.Token);
                else await CefFiles.Download(progress, Download.Token);

                Ui.Push("browser", new { id, browser.name, share = 1.0, done = true });
            }
            catch (Exception error)
            {
                bool stopped = error is OperationCanceledException;
                Ui.Push("browser", new { id, browser.name, failed = true, stopped });
                if (stopped) throw;

                Log.Error($"{browser.name} could not be downloaded", error);
                throw error as Problem ?? new Problem($"{browser.name} could not be downloaded. Check your connection or pick another browser");
            }
            finally
            {
                Download = null;
                Preparing.Release();
            }
        }

        public static bool Downloading => Download != null;
        public static void StopDownload() => Download?.Cancel();

        /// <summary>Deletes a downloaded browser and gets it again, for when it is broken.</summary>
        public static async Task Reinstall(string id)
        {
            if (id == Chromium) ChromiumSession.Delete();
            else if (id == Cef) CefFiles.Delete();
            else throw new Problem("Only downloaded browsers can be installed again");

            await Prepare(id);
        }

        /// <summary>Where to get a browser by hand, and the folder it belongs in.</summary>
        public static object Manual(string id) => id == Cef ? CefFiles.Manual() : ChromiumSession.Manual();

        // Windows

        private static BrowserSession Create(BrowserChoice browser)
        {
            if (browser.id == BuiltIn) return new WebViewSession();
            if (browser.id == Cef) return CefFiles.CreateSession();
            if (browser.id.StartsWith("firefox:")) return new FirefoxSession(browser.Path);
            return new ChromiumSession(browser.Path);
        }

        /// <summary>Places windows next to each other, across all screens.</summary>
        public static List<Rectangle> Grid(int width, int height)
        {
            var screen = SystemInformation.VirtualScreen;
            var areas = new List<Rectangle>();

            for (int x = 0; x + width / 2 < screen.Width; x += width)
                for (int y = 0; y + height / 2 < screen.Height; y += height)
                    areas.Add(new Rectangle(screen.Left + x, screen.Top + y, width, height));

            return areas.Count > 0 ? areas : new List<Rectangle> { new Rectangle(screen.Location, new Size(width, height)) };
        }

        private static Rectangle Middle()
        {
            var area = Screen.FromPoint(Cursor.Position).WorkingArea;
            var size = new Size(Math.Min(880, area.Width), Math.Min(740, area.Height));
            return new Rectangle(area.Left + (area.Width - size.Width) / 2, area.Top + (area.Height - size.Height) / 2, size.Width, size.Height);
        }

        /// <summary>
        /// Opens a window and does its job. Returns when the job is done, for a login when an account was added or the window was closed.
        /// </summary>
        public static async Task<Account> Open(BrowserJob job)
        {
            var browser = Current;
            await Prepare(browser.id);

            var session = Create(browser);
            var config = BrowserConfig.Load();

            try
            {
                await session.Open(job.Area.IsEmpty ? Middle() : job.Area);

                foreach (var action in config.PreNavigateActions ?? new Dictionary<string, string>())
                    if (Uri.IsWellFormedUriString(action.Key, UriKind.Absolute))
                    {
                        await session.Go(action.Key);
                        await session.Run(action.Value);
                    }

                foreach (string script in config.PreNavigateScripts ?? new List<string>()) await session.Run(script);

                if (job.Account != null) await session.SetCookie(job.Account.SecurityToken);

                await session.Go(job.Url);
                if (!string.IsNullOrWhiteSpace(job.Script)) await session.Run(job.Script);
                if (job.JoinGroup) await Click(session, "#group-join-button", 12);

                foreach (string script in config.PostNavigateScripts ?? new List<string>()) await session.Run(script);

                return job.Login ? await WaitForLogin(session, job) : null;
            }
            catch (Exception error) when (!(error is Problem) && !(error is OperationCanceledException))
            {
                if (session.Closed) return null; // the user closed it while it was loading

                Log.Error($"{browser.name} failed", error);
                await CloseQuietly(session);
                Ui.Push("browser", new { browser.id, browser.name, broken = true });
                throw new Problem($"{browser.name} could not be opened");
            }
        }

        private static async Task CloseQuietly(BrowserSession session)
        {
            try { await session.Close(); }
            catch (Exception error) { Log.Warn($"A browser could not be closed: {error.Message}"); }
        }

        private static async Task<bool> Click(BrowserSession session, string selector, int seconds)
        {
            for (int i = 0; i < seconds * 4 && !session.Closed; i++)
            {
                if (await session.Run($"(()=>{{const e=document.querySelector({JsonConvert.ToString(selector)});if(!e||e.disabled)return'';e.click();return'1'}})()") == "1") return true;
                await Task.Delay(250);
            }

            return false;
        }

        /// <summary>Types the way a page with React expects it.</summary>
        private static async Task<bool> Fill(BrowserSession session, string selector, string value)
        {
            string script = $"(()=>{{const e=document.querySelector({JsonConvert.ToString(selector)});if(!e)return'';e.focus();Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(e,{JsonConvert.ToString(value)});e.dispatchEvent(new Event('input',{{bubbles:true}}));e.dispatchEvent(new Event('change',{{bubbles:true}}));return'1'}})()";

            for (int i = 0; i < 40 && !session.Closed; i++)
            {
                if (await session.Run(script) == "1") return true;
                await Task.Delay(250);
            }

            return false;
        }

        private static async Task<Account> WaitForLogin(BrowserSession session, BrowserJob job)
        {
            if (!string.IsNullOrEmpty(job.User) && await Fill(session, "#login-username", job.User) && !string.IsNullOrEmpty(job.Password) && await Fill(session, "#login-password", job.Password))
                await Click(session, "#login-button", 5);

            string password = job.Password, refused = null;

            while (!session.Closed)
            {
                await Task.Delay(500);

                try
                {
                    if (Settings.On("General", "SavePasswords"))
                    {
                        string typed = await session.Run("(document.querySelector('#login-password')||document.querySelector('#signup-password')||{}).value||''");
                        if (!string.IsNullOrEmpty(typed)) password = typed;
                    }

                    string cookie = await session.GetCookie();
                    if (string.IsNullOrEmpty(cookie) || !cookie.StartsWith("_|WARNING") || cookie == refused) continue;

                    // With a proxy the page itself says who this is, so the login is only ever used from one address.
                    string json = session.UsesProxy ? await session.Run("fetch('https://users.roblox.com/v1/users/authenticated',{credentials:'include'}).then(r=>r.text())") : null;
                    var account = await Accounts.Add(cookie, password, json);

                    if (account == null) { refused = cookie; continue; }

                    await CloseQuietly(session);
                    return account;
                }
                catch (Problem problem) { Ui.Bad(problem.Message); await Task.Delay(3000); }
                catch (Exception error) when (!session.Closed) { Log.Warn($"Waiting for a login: {error.Message}"); } // the page was changing
                catch { return null; }
            }

            return null;
        }
    }
}
