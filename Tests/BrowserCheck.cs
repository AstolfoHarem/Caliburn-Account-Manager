using Caliburn.Browsers;
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Net.Sockets;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

namespace Caliburn.Tests
{
    /// <summary>
    /// Tests.exe --browser id [folder with the CefSharp packages]: opens one browser with a page on this PC that looks like the login,
    /// and checks that it is filled in, runs scripts, keeps the cookie and hands it over. Never opens roblox.com.
    /// </summary>
    internal static class BrowserCheck
    {
        private const string Page = "<!doctype html><title>Login</title><input id=login-username><input id=login-password type=password><button id=login-button onclick=\"fetch('/login?user='+encodeURIComponent(document.querySelector('#login-username').value)+'&password='+encodeURIComponent(document.querySelector('#login-password').value))\">Log In</button><button id=group-join-button onclick=\"fetch('/group')\">Join</button>";
        private static readonly List<string> Seen = new List<string>();

        public static int Run(string[] arguments)
        {
            string folder = Path.Combine(Path.GetTempPath(), $"caliburn-browser-{Guid.NewGuid():N}");
            int failed = 0;

            Application.EnableVisualStyles();
            Paths.Choose(folder);
            Settings.Load();
            Accounts.Load();
            if (arguments.Length > 2) Http.Downloads = new Packages(arguments[2], Runner.Roblox);
            ChromiumSession.Headless = FirefoxSession.Headless = true;

            using var listener = new HttpListener();
            string address = $"http://localhost:{FreePort()}/";
            listener.Prefixes.Add(address);
            listener.Start();
            _ = Task.Run(() => Serve(listener));

            var context = new ApplicationContext();
            SynchronizationContext.SetSynchronizationContext(OnUi.Context = new WindowsFormsSynchronizationContext());

            OnUi.Context.Post(async _ =>
            {
                try { failed = await Task.Run(() => Check(arguments[1], address)); }
                catch (Exception error) { Console.WriteLine($"FAIL {error}"); failed = 1; }
                finally { context.ExitThread(); }
            }, null);

            Application.Run(context);

            CefFiles.Shutdown();
            if (failed > 0 && File.Exists(Paths.Log)) Console.WriteLine(File.ReadAllText(Paths.Log));
            for (int i = 0; i < 10; i++) try { Paths.DeleteFolder(folder); break; } catch (Exception) { Thread.Sleep(500); }
            return failed;
        }

        private static async Task<int> Check(string id, string address)
        {
            int failed = 0;
            void Say(string what, bool good, object detail = null) { Console.WriteLine($"{(good ? "ok  " : "FAIL")} {id}: {what}{(good ? string.Empty : $" -> {detail}")}"); if (!good) failed++; }
            bool Got(string part) { lock (Seen) return Seen.Any(url => url.Contains(part)); }

            Settings.Set("General", "Browser", id);
            if (Browsers.Browsers.Current.id != id) { Say("is there", false, string.Join(", ", Browsers.Browsers.List().Select(browser => browser.id))); return failed; }

            var watch = Stopwatch.StartNew();
            var person = Runner.Roblox.Add(9000000077, "PretendBrowser");
            var work = Browsers.Browsers.Open(new BrowserJob
            {
                Account = new Account { SecurityToken = person.Cookie, UserID = person.Id, Username = person.Name },
                Url = address,
                Script = "fetch('/script?agent='+encodeURIComponent(navigator.userAgent)+'&driven='+navigator.webdriver)",
                JoinGroup = true, Login = true, User = "PretendBrowser", Password = "Password1",
                Area = new Rectangle(-3000, -3000, 700, 600)
            });

            bool done = await Task.WhenAny(work, Task.Delay(35000)) == work;
            Say("finishes", done, "still busy after 35 s");
            lock (Seen) if (!done) Console.WriteLine("     " + string.Join(" ", Seen));
            if (!done) return failed;

            var account = await work;
            lock (Seen) Console.WriteLine($"     {watch.Elapsed.TotalSeconds:0.0} s, {Uri.UnescapeDataString(Seen.FirstOrDefault(url => url.StartsWith("/script")) ?? "no script")}");
            Say("runs a script", Got("/script?agent=Mozilla"));
            Say("presses Join Group", Got("/group"));
            Say("fills in and sends the login", Got("/login?user=PretendBrowser&password=Password1"), string.Join(" ", Seen));
            Say("hands over the cookie", account?.UserID == person.Id && account.SecurityToken == person.Cookie, account?.Username);
            return failed;
        }

        private static async Task Serve(HttpListener listener)
        {
            while (listener.IsListening)
            {
                HttpListenerContext request;
                try { request = await listener.GetContextAsync(); } catch (Exception) { return; }

                lock (Seen) Seen.Add(request.Request.RawUrl);
                byte[] page = Encoding.UTF8.GetBytes(request.Request.RawUrl == "/" ? Page : string.Empty);
                request.Response.ContentType = "text/html; charset=utf-8";
                request.Response.OutputStream.Write(page, 0, page.Length);
                request.Response.Close();
            }
        }

        private static int FreePort()
        {
            var listener = new TcpListener(IPAddress.Loopback, 0);
            listener.Start();
            int port = ((IPEndPoint)listener.LocalEndpoint).Port;
            listener.Stop();
            return port;
        }

        /// <summary>Answers downloads of the CefSharp packages from a folder.</summary>
        private sealed class Packages : DelegatingHandler
        {
            private readonly string Folder;
            public Packages(string folder, HttpMessageHandler inner) : base(inner) => Folder = folder;

            protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken stop)
            {
                if (request.RequestUri.Host != "api.nuget.org") return base.SendAsync(request, stop);
                string file = Path.Combine(Folder, request.RequestUri.Segments[2].TrimEnd('/') + ".nupkg");
                return Task.FromResult(new HttpResponseMessage(HttpStatusCode.OK) { Content = new StreamContent(File.OpenRead(file)) });
            }
        }
    }
}
