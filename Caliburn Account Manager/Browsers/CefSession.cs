using CefSharp;
using CefSharp.DevTools;
using CefSharp.WinForms;
using Newtonsoft.Json;
using Newtonsoft.Json.Linq;
using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Threading.Tasks;

namespace Caliburn.Browsers
{
    /// <summary>CefSharp in its own window. Every window keeps its cookies to itself.</summary>
    internal sealed class CefSession : BrowserSession
    {
        private BrowserWindow Window;
        private ChromiumWebBrowser View;
        private RequestContext Context;
        private DevToolsClient Tools;

        private static void Start()
        {
            if (Cef.IsInitialized == true) return;

            var settings = new CefSettings
            {
                RootCachePath = Path.Combine(Paths.Browsers, "CefSharpCache"),
                BrowserSubprocessPath = Path.Combine(CefFiles.Folder, "CefSharp.BrowserSubprocess.exe"),
                ResourcesDirPath = CefFiles.Folder,
                LocalesDirPath = Path.Combine(CefFiles.Folder, "locales"),
                LogSeverity = LogSeverity.Disable,
                PersistSessionCookies = false
            };

            if (!Cef.Initialize(settings, performDependencyCheck: false, browserProcessHandler: null)) throw new InvalidOperationException("CefSharp could not start");
        }

        public static void Shutdown()
        {
            if (Cef.IsInitialized == true) Cef.Shutdown();
        }

        public override bool Closed => Window == null || Window.IsDisposed;

        public override Task Open(Rectangle area) => OnUi.Run(async () =>
        {
            Start();

            Context = new RequestContext(new RequestContextSettings()); // without a path everything stays in memory
            View = new ChromiumWebBrowser("about:blank", Context);
            Window = new BrowserWindow(area, View);
            Window.FormClosed += (_, __) => { Tools?.Dispose(); View.Dispose(); Context.Dispose(); Window.Dispose(); };

            Window.Backward += () => { if (View.CanGoBack) View.Back(); };
            Window.Reload += () => View.Reload();
            Window.Go += url => { if (url.StartsWith("http")) View.Load(url); };

            string title = null;
            View.TitleChanged += (_, e) => { title = e.Title; OnUi.Run(() => { if (!Closed) Window.ShowAddress(View.Address, title); }); };
            View.AddressChanged += (_, e) => OnUi.Run(() => { if (!Closed) Window.ShowAddress(e.Address, title); });

            Window.Show();

            var first = await View.WaitForInitialLoadAsync();
            // A blank page has no status, so it never counts as a success.
            if (first.ErrorCode != CefErrorCode.None) throw new InvalidOperationException($"CefSharp: {first.ErrorCode}");
        });

        public override async Task Go(string url)
        {
            var answer = await OnUi.Run(() => View.LoadUrlAsync(url));
            if (answer.ErrorCode != CefErrorCode.None) Log.Warn($"The page did not finish loading: {answer.ErrorCode}");

            // Scripts can run a moment after the page is there. Until then they would still go to the page before it.
            for (int i = 0; i < 50 && !Closed; i++)
            {
                try { if (await Evaluate("location.href", 1) != "about:blank") return; }
                catch (Exception) { } // no page to ask yet

                await Task.Delay(100);
            }
        }

        public override async Task<string> Run(string script)
        {
            try { return await Evaluate(script, 30); }
            catch (Exception error) when (!Closed && (error is DevToolsClientException || error is OperationCanceledException || error is TimeoutException))
            {
                Log.Warn($"Script: {error.Message}"); // for example because the page changed while it ran
                return string.Empty;
            }
        }

        /// <summary>The way the other browsers do it. EvaluateScriptAsync never answers when a script returns something like a web response.</summary>
        private async Task<string> Evaluate(string script, int seconds)
        {
            var work = OnUi.Run(() => (Tools ??= View.GetDevToolsClient()).ExecuteDevToolsMethodAsync("Runtime.evaluate", new Dictionary<string, object> { ["expression"] = script, ["awaitPromise"] = true, ["returnByValue"] = true }));
            if (await Task.WhenAny(work, Task.Delay(seconds * 1000)) != work) throw new TimeoutException("no answer");

            var answer = JObject.Parse((await work).ResponseAsJsonString);
            if (answer["exceptionDetails"] is JObject problem) Log.Warn($"Script: {problem["exception"]?["description"] ?? problem["text"]}");

            var value = answer["result"]?["value"];
            return value == null || value.Type == JTokenType.Null ? string.Empty : value.Type == JTokenType.String ? (string)value : value.ToString(Formatting.None);
        }

        private Task<ICookieManager> Cookies => OnUi.Run(() => Context.GetCookieManager(null));

        public override async Task SetCookie(string value) => await (await Cookies).SetCookieAsync("https://www.roblox.com", new Cookie
        {
            Name = Http.CookieName,
            Value = value,
            Domain = ".roblox.com",
            Path = "/",
            HttpOnly = true,
            Secure = true,
            Expires = DateTime.Now.AddYears(1)
        });

        public override async Task<string> GetCookie() => (await (await Cookies).VisitUrlCookiesAsync("https://www.roblox.com", true))?.FirstOrDefault(cookie => cookie.Name == Http.CookieName)?.Value;

        public override Task Close() => OnUi.Run(() => { if (!Closed) Window.Close(); });
    }
}
