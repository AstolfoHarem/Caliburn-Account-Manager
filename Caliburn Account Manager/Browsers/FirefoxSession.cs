using Newtonsoft.Json;
using Newtonsoft.Json.Linq;
using System;
using System.Collections.Concurrent;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Sockets;
using System.Net.WebSockets;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace Caliburn.Browsers
{
    /// <summary>An installed Firefox, controlled through WebDriver BiDi, in a temporary profile.</summary>
    internal sealed class FirefoxSession : BrowserSession
    {
        private readonly string Program;
        private readonly string Profile = Path.Combine(Path.GetTempPath(), $"caliburn-firefox-{Guid.NewGuid():N}");
        private readonly ConcurrentDictionary<int, TaskCompletionSource<JObject>> Waiting = new ConcurrentDictionary<int, TaskCompletionSource<JObject>>();
        private readonly SemaphoreSlim Sending = new SemaphoreSlim(1);
        private ClientWebSocket Socket;
        private string Tab;
        private int LastId;
        private bool Ended;

        public static bool Headless { get; set; }

        public FirefoxSession(string program) => Program = program;

        public override bool Closed => Ended || Socket == null || Socket.State != WebSocketState.Open;

        public override async Task Open(Rectangle area)
        {
            Directory.CreateDirectory(Profile);
            File.WriteAllText(Path.Combine(Profile, "user.js"), string.Join("\n",
                "user_pref('remote.prefs.recommended', true);",
                "user_pref('browser.shell.checkDefaultBrowser', false);",
                "user_pref('browser.aboutwelcome.enabled', false);",
                "user_pref('datareporting.policy.dataSubmissionEnabled', false);",
                "user_pref('signon.rememberSignons', false);",
                "user_pref('browser.startup.page', 0);").Replace('\'', '"'));

            int port = FreePort();
            var start = new ProcessStartInfo(Program, $"-profile \"{Profile}\" -no-remote -new-instance -remote-debugging-port {port} -width {area.Width} -height {area.Height}{(Headless ? " -headless" : string.Empty)} about:blank") { UseShellExecute = false };
            Process.Start(start)?.Dispose();

            for (var until = DateTime.Now.AddSeconds(45); ;)
            {
                Socket = new ClientWebSocket();
                Socket.Options.KeepAliveInterval = TimeSpan.FromSeconds(20);

                try { await Socket.ConnectAsync(new Uri($"ws://127.0.0.1:{port}/session"), CancellationToken.None); break; }
                catch (WebSocketException) when (DateTime.Now < until) { Socket.Dispose(); await Task.Delay(300); }
            }

            _ = Task.Run(Listen);

            await Send("session.new", new { capabilities = new { } });
            Tab = (string)(await Send("browsingContext.getTree", new { }))["contexts"][0]["context"];
        }

        private static int FreePort()
        {
            var listener = new TcpListener(IPAddress.Loopback, 0);
            listener.Start();
            int port = ((IPEndPoint)listener.LocalEndpoint).Port;
            listener.Stop();
            return port;
        }

        private async Task Listen()
        {
            var buffer = new byte[32 * 1024];
            var message = new MemoryStream();

            try
            {
                while (Socket.State == WebSocketState.Open)
                {
                    var part = await Socket.ReceiveAsync(new ArraySegment<byte>(buffer), CancellationToken.None);
                    if (part.MessageType == WebSocketMessageType.Close) break;

                    message.Write(buffer, 0, part.Count);
                    if (!part.EndOfMessage) continue;

                    var answer = JObject.Parse(Encoding.UTF8.GetString(message.ToArray()));
                    message.SetLength(0);

                    if (answer["id"]?.Type == JTokenType.Integer && Waiting.TryRemove((int)answer["id"], out var waiting)) waiting.TrySetResult(answer);
                }
            }
            catch (WebSocketException) { }
            catch (ObjectDisposedException) { }

            Ended = true;
            foreach (var waiting in Waiting.Values) waiting.TrySetCanceled();
            Socket.Dispose();
            RemoveProfile();
        }

        private void RemoveProfile() => Task.Run(async () =>
        {
            for (int i = 0; i < 20; i++)
            {
                await Task.Delay(1000);
                try { Paths.DeleteFolder(Profile); return; }
                catch (IOException) { }
                catch (UnauthorizedAccessException) { }
            }
        });

        private async Task<JToken> Send(string method, object values)
        {
            int id = Interlocked.Increment(ref LastId);
            var waiting = Waiting[id] = new TaskCompletionSource<JObject>(TaskCreationOptions.RunContinuationsAsynchronously);
            var bytes = Encoding.UTF8.GetBytes(JsonConvert.SerializeObject(new { id, method, @params = values }));

            await Sending.WaitAsync();
            try { await Socket.SendAsync(new ArraySegment<byte>(bytes), WebSocketMessageType.Text, true, CancellationToken.None); }
            finally { Sending.Release(); }

            if (await Task.WhenAny(waiting.Task, Task.Delay(120000)) != waiting.Task) throw new TimeoutException($"Firefox did not answer {method}");

            var answer = await waiting.Task;
            if ((string)answer["type"] == "error") throw new InvalidOperationException($"Firefox: {answer["error"]} {answer["message"]}");
            return answer["result"];
        }

        public override async Task Go(string url)
        {
            try { await Send("browsingContext.navigate", new { context = Tab, url, wait = "interactive" }); }
            catch (InvalidOperationException error) when (!Closed) { Log.Warn(error.Message); }
        }

        public override async Task<string> Run(string script)
        {
            var answer = await Send("script.evaluate", new { expression = script, target = new { context = Tab }, awaitPromise = true, userActivation = true });
            var value = answer["result"]?["value"];
            return value == null ? string.Empty : value.Type == JTokenType.String ? (string)value : value.ToString(Formatting.None);
        }

        public override Task SetCookie(string value) => Send("storage.setCookie", new
        {
            cookie = new { name = Http.CookieName, value = new { type = "string", value }, domain = ".roblox.com", path = "/", httpOnly = true, secure = true, expiry = DateTimeOffset.UtcNow.AddYears(1).ToUnixTimeSeconds() }
        });

        public override async Task<string> GetCookie()
        {
            var cookies = (await Send("storage.getCookies", new { filter = new { name = Http.CookieName } }))["cookies"] as JArray;
            return (string)cookies?.FirstOrDefault(cookie => ((string)cookie["domain"])?.EndsWith("roblox.com") == true)?["value"]?["value"];
        }

        public override async Task Close()
        {
            if (Closed) return;
            Ended = true;
            try { await Send("browser.close", new { }); }
            catch (Exception error) when (error is WebSocketException || error is OperationCanceledException || error is ObjectDisposedException) { }
        }
    }
}
