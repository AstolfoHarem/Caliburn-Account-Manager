using ICSharpCode.SharpZipLib.Zip;
using Newtonsoft.Json;
using Newtonsoft.Json.Linq;
using PuppeteerExtraSharp;
using PuppeteerExtraSharp.Plugins.ExtraStealth;
using PuppeteerSharp;
using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using Yove.Proxy;

namespace Caliburn.Browsers
{
    /// <summary>The downloaded Chromium, or an installed browser built on it, in a temporary profile.</summary>
    internal sealed class ChromiumSession : BrowserSession
    {
        private readonly string Program;
        private IBrowser Browser;
        private IPage Page;
        private ProxyClient Proxy;
        private bool Ended;

        public ChromiumSession(string program) => Program = program;

        // Download

        private static string Folder => Path.Combine(Paths.Browsers, "Chromium");

        private static string Downloaded => Directory.Exists(Folder) ? Directory.GetFiles(Folder, "chrome.exe", SearchOption.AllDirectories).FirstOrDefault() : null;

        public static bool IsDownloaded => Downloaded != null;

        public static void Delete() => Paths.DeleteFolder(Folder);

        private const string Snapshots = "https://storage.googleapis.com/chromium-browser-snapshots/Win_x64";

        private static string Link(string revision) => $"{Snapshots}/{revision}/chrome-win.zip";

        public static async Task Download(IProgress<double> progress, CancellationToken stop)
        {
            var latest = await Http.Get($"{Snapshots}/LAST_CHANGE", stop: stop);
            string revision = latest.Ok && latest.Body.Trim().All(char.IsDigit) && latest.Body.Trim().Length > 0 ? latest.Body.Trim() : BrowserFetcher.DefaultChromiumRevision;

            Directory.CreateDirectory(Paths.Browsers);
            string file = Path.Combine(Paths.Browsers, "chromium.zip"), unpacked = Folder + ".new";

            try
            {
                await Http.Download(Link(revision), file, progress, stop);

                Paths.DeleteFolder(unpacked);
                await Task.Run(() => new FastZip().ExtractZip(file, unpacked, null), stop);

                Delete();
                Directory.Move(unpacked, Folder);
            }
            finally
            {
                File.Delete(file);
                Paths.DeleteFolder(unpacked);
            }

            if (!IsDownloaded) throw new FileNotFoundException("chrome.exe is not in the download");
        }

        public static object Manual() => new { name = "Chromium", link = Link(BrowserFetcher.DefaultChromiumRevision), inside = "chrome-win", folder = Folder };

        // Window

        public override bool Closed => Ended || Browser == null || !Browser.IsConnected || Page == null || Page.IsClosed;

        public override async Task Open(Rectangle area)
        {
            var arguments = new List<string> { $"--window-size={area.Width},{area.Height}", $"--window-position={area.X},{area.Y}", "--no-first-run", "--no-default-browser-check" };

            if (Directory.Exists(Paths.Extension)) arguments.AddRange(new[] { $"--disable-extensions-except=\"{Paths.Extension}\"", $"--load-extension=\"{Paths.Extension}\"" });
            if (Nopecha.Key.Length > 0) arguments.Add("--disable-web-security"); // the solver has to read pictures from another site

            arguments.AddRange(BrowserConfig.Load().CustomArguments ?? new List<string>());

            Proxy = await Proxies.Find();
            if (Proxy != null)
            {
                UsesProxy = true;
                arguments.Add($"--proxy-server={Proxy.GetProxy(null).Authority}");
            }

            var options = new LaunchOptions { Headless = Headless, DefaultViewport = null, Args = arguments.ToArray(), ExecutablePath = Program ?? Downloaded };

            Browser = Settings.On("General", "Stealth") ? await new PuppeteerExtra().Use(new StealthPlugin()).LaunchAsync(options) : await Puppeteer.LaunchAsync(options);
            Browser.Disconnected += (_, __) => { Ended = true; Proxy?.Dispose(); };

            Page = (await Browser.PagesAsync()).FirstOrDefault() ?? await Browser.NewPageAsync();
            Page.FrameAttached += (_, e) => Nopecha.Watch(Page, e.Frame);
        }

        /// <summary>Tests open browsers without a window.</summary>
        public static bool Headless { get; set; }

        public override async Task Go(string url)
        {
            try { await Page.GoToAsync(url, new NavigationOptions { Referer = "https://google.com/", Timeout = 120000, WaitUntil = new[] { WaitUntilNavigation.DOMContentLoaded } }); }
            catch (NavigationException error) { Log.Warn($"The page did not finish loading: {error.Message}"); }
        }

        public override async Task<string> Run(string script)
        {
            var value = await Page.EvaluateExpressionAsync<JToken>(script);
            return value == null ? string.Empty : value.Type == JTokenType.String ? (string)value : value.ToString(Formatting.None);
        }

        public override Task SetCookie(string value) => Page.SetCookieAsync(new CookieParam
        {
            Name = Http.CookieName,
            Value = value,
            Domain = ".roblox.com",
            Path = "/",
            HttpOnly = true,
            Secure = true,
            Expires = DateTimeOffset.UtcNow.AddYears(1).ToUnixTimeSeconds()
        });

        public override async Task<string> GetCookie() => (await Page.GetCookiesAsync("https://www.roblox.com/")).FirstOrDefault(cookie => cookie.Name == Http.CookieName)?.Value;

        public override Task Close()
        {
            Ended = true;
            return Browser?.CloseAsync() ?? Task.CompletedTask;
        }
    }
}
