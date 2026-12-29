using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;
using Newtonsoft.Json;
using Newtonsoft.Json.Linq;
using System;
using System.Drawing;
using System.Linq;
using System.Threading.Tasks;

namespace Caliburn.Browsers
{
    /// <summary>The browser engine that comes with Windows. Every window gets a private profile that is gone when it closes.</summary>
    internal sealed class WebViewSession : BrowserSession
    {
        private static Task<CoreWebView2Environment> Shared;

        public static Task<CoreWebView2Environment> Environment()
        {
            if (Shared == null || Shared.IsFaulted)
                Shared = CoreWebView2Environment.CreateAsync(null, Paths.WebView, new CoreWebView2EnvironmentOptions { AdditionalBrowserArguments = "--autoplay-policy=no-user-gesture-required --disable-features=msSmartScreenProtection" });

            return Shared;
        }

        private BrowserWindow Window;
        private WebView2 View;

        public override bool Closed => Window == null || Window.IsDisposed;

        public override Task Open(Rectangle area) => OnUi.Run(async () =>
        {
            View = new WebView2 { DefaultBackgroundColor = Color.FromArgb(24, 16, 25) };
            Window = new BrowserWindow(area, View);
            Window.FormClosed += (_, __) => { View.Dispose(); Window.Dispose(); };
            Window.Show();

            var environment = await Environment();
            var options = environment.CreateCoreWebView2ControllerOptions();
            options.ProfileName = $"b{Guid.NewGuid():N}".Substring(0, 20);
            options.IsInPrivateModeEnabled = true;

            await View.EnsureCoreWebView2Async(environment, options);

            var core = View.CoreWebView2;
            core.Settings.IsPasswordAutosaveEnabled = false;
            core.Settings.IsGeneralAutofillEnabled = false;
            core.SourceChanged += (_, __) => Window.ShowAddress(core.Source, core.DocumentTitle);
            core.DocumentTitleChanged += (_, __) => Window.ShowAddress(core.Source, core.DocumentTitle);

            Window.Backward += () => { if (core.CanGoBack) core.GoBack(); };
            Window.Reload += core.Reload;
            Window.Go += url => { if (Uri.TryCreate(url, UriKind.Absolute, out var address) && address.Scheme.StartsWith("http")) core.Navigate(url); };
        });

        public override Task Go(string url) => OnUi.Run(async () =>
        {
            var loaded = new TaskCompletionSource<bool>();
            void Done(object sender, CoreWebView2NavigationCompletedEventArgs e) => loaded.TrySetResult(true);
            void Gone(object sender, EventArgs e) => loaded.TrySetResult(false);

            View.CoreWebView2.NavigationCompleted += Done;
            Window.Disposed += Gone;
            View.CoreWebView2.Navigate(url);

            await Task.WhenAny(loaded.Task, Task.Delay(60000));

            if (!Closed) View.CoreWebView2.NavigationCompleted -= Done;
        });

        public override Task<string> Run(string script) => OnUi.Run(async () =>
        {
            string answer = await View.CoreWebView2.CallDevToolsProtocolMethodAsync("Runtime.evaluate", JsonConvert.SerializeObject(new { expression = script, awaitPromise = true, returnByValue = true, userGesture = true }));
            var value = JObject.Parse(answer)["result"]?["value"];
            return value == null ? string.Empty : value.Type == JTokenType.String ? (string)value : value.ToString(Formatting.None);
        });

        public override Task SetCookie(string value) => OnUi.Run(() =>
        {
            var manager = View.CoreWebView2.CookieManager;
            var cookie = manager.CreateCookie(Http.CookieName, value, ".roblox.com", "/");
            cookie.IsHttpOnly = true;
            cookie.IsSecure = true;
            cookie.Expires = DateTime.Now.AddYears(1);
            manager.AddOrUpdateCookie(cookie);
        });

        public override Task<string> GetCookie() => OnUi.Run(async () =>
            (await View.CoreWebView2.CookieManager.GetCookiesAsync("https://www.roblox.com")).FirstOrDefault(cookie => cookie.Name == Http.CookieName)?.Value);

        public override Task Close() => OnUi.Run(() => { if (!Closed) Window.Close(); });
    }
}
