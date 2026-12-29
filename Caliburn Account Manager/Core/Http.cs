using Newtonsoft.Json;
using Newtonsoft.Json.Linq;
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace Caliburn
{
    public sealed class Reply
    {
        public int Status;
        public string Body = string.Empty;
        public string Problem;
        public Dictionary<string, List<string>> Headers = new Dictionary<string, List<string>>(StringComparer.OrdinalIgnoreCase);

        public bool Ok => Status >= 200 && Status < 300;
        public bool Offline => Status == 0;

        public JToken Json
        {
            get
            {
                try { return string.IsNullOrWhiteSpace(Body) ? null : JToken.Parse(Body); }
                catch (JsonException) { return null; }
            }
        }

        public string Header(string name) => Headers.TryGetValue(name, out var values) ? values.FirstOrDefault() ?? string.Empty : string.Empty;

        public string Cookie(string name)
        {
            if (!Headers.TryGetValue("Set-Cookie", out var cookies)) return string.Empty;

            string found = cookies.LastOrDefault(cookie => cookie.StartsWith(name + "=", StringComparison.OrdinalIgnoreCase));
            return found == null ? string.Empty : found.Substring(name.Length + 1).Split(';')[0];
        }

        /// <summary>A short reason that can be shown to the user.</summary>
        public string Reason
        {
            get
            {
                if (Offline) return Problem ?? "No connection to Roblox";
                if (Status == 429) return "Roblox is limiting requests. Try again in a minute";

                string message = (Json as JObject)?["errors"] is JArray errors && errors.Count > 0 ? (string)(errors[0]["userFacingMessage"] ?? errors[0]["message"]) : null;
                return string.IsNullOrWhiteSpace(message) ? $"Roblox answered {Status}" : $"{message} ({Status})";
            }
        }
    }

    /// <summary>Every request to Roblox goes through here. Cookies are only ever attached to roblox.com addresses.</summary>
    public static class Http
    {
        public const string CookieName = ".ROBLOSECURITY";
        public const string Browser = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

        /// <summary>Tests replace this so no real request is made.</summary>
        public static HttpMessageHandler Handler = new HttpClientHandler
        {
            UseCookies = false,
            AllowAutoRedirect = false,
            AutomaticDecompression = DecompressionMethods.GZip | DecompressionMethods.Deflate
        };

        private static readonly Lazy<HttpClient> Client = new Lazy<HttpClient>(() => new HttpClient(Handler, false) { Timeout = TimeSpan.FromSeconds(30) });

        public static Task<Reply> Get(string url, Account account = null, string referer = null, string agent = null, CancellationToken stop = default) =>
            Send(HttpMethod.Get, url, account, null, null, referer, agent, stop);

        public static Task<Reply> Post(string url, Account account = null, object json = null, IDictionary<string, string> form = null, string referer = null, string agent = null, CancellationToken stop = default) =>
            Send(HttpMethod.Post, url, account, json, form, referer, agent, stop);

        public static async Task<Reply> Send(HttpMethod method, string url, Account account, object json = null, IDictionary<string, string> form = null, string referer = null, string agent = null, CancellationToken stop = default)
        {
            var reply = await Once(method, url, account, json, form, referer, agent, account?.CSRFToken, stop);

            // Roblox answers the first write of a session with the token it wants to see.
            if (method != HttpMethod.Get && reply.Status == 403 && reply.Header("x-csrf-token") is string token && token.Length > 0)
            {
                if (account != null) account.CSRFToken = token;
                reply = await Once(method, url, account, json, form, referer, agent, token, stop);
            }

            return reply;
        }

        public static async Task<Reply> Once(HttpMethod method, string url, Account account, object json, IDictionary<string, string> form, string referer, string agent, string csrf, CancellationToken stop = default)
        {
            var address = new Uri(url);

            using var request = new HttpRequestMessage(method, address);
            request.Headers.TryAddWithoutValidation("User-Agent", agent ?? Browser);
            request.Headers.TryAddWithoutValidation("Accept", "application/json, text/plain, */*");

            if (account != null)
            {
                if (address.Scheme != "https" || !IsRoblox(address.Host)) throw new InvalidOperationException("Cookies are only sent to roblox.com");
                request.Headers.TryAddWithoutValidation("Cookie", $"{CookieName}={account.SecurityToken}");
            }

            if (!string.IsNullOrEmpty(csrf)) request.Headers.TryAddWithoutValidation("X-CSRF-TOKEN", csrf);
            if (referer != null) request.Headers.TryAddWithoutValidation("Referer", referer);

            if (form != null)
                request.Content = new FormUrlEncodedContent(form);
            else if (json != null)
                request.Content = new StringContent(json as string ?? JsonConvert.SerializeObject(json), Encoding.UTF8, "application/json");
            else if (method != HttpMethod.Get)
                request.Content = new StringContent(string.Empty, Encoding.UTF8, "application/json");

            var reply = new Reply();

            try
            {
                using var response = await Client.Value.SendAsync(request, stop).ConfigureAwait(false);

                reply.Status = (int)response.StatusCode;
                reply.Body = await response.Content.ReadAsStringAsync().ConfigureAwait(false);

                foreach (var header in response.Headers.Concat(response.Content.Headers))
                    reply.Headers[header.Key] = header.Value.ToList();

                if (reply.Ok) account?.Renew(reply.Cookie(CookieName));
            }
            catch (TaskCanceledException) when (!stop.IsCancellationRequested) { reply.Problem = "Roblox took too long to answer"; }
            catch (HttpRequestException error)
            {
                reply.Problem = "No connection to Roblox";
                Log.Warn($"{method} {address.Host}{address.AbsolutePath}: {error.InnerException?.Message ?? error.Message}");
            }

            return reply;
        }

        public static bool IsRoblox(string host) => host.Equals("roblox.com", StringComparison.OrdinalIgnoreCase) || host.EndsWith(".roblox.com", StringComparison.OrdinalIgnoreCase);

        /// <summary>Answers downloads in tests.</summary>
        public static HttpMessageHandler Downloads;

        /// <summary>Downloads a file and reports how much of it has arrived, 0 to 1.</summary>
        public static async Task Download(string url, string file, IProgress<double> progress = null, CancellationToken stop = default)
        {
            using var client = Downloads == null ? new HttpClient() : new HttpClient(Downloads, false);
            client.Timeout = Timeout.InfiniteTimeSpan;
            client.DefaultRequestHeaders.TryAddWithoutValidation("User-Agent", "CaliburnAccountManager");

            using var response = await client.GetAsync(url, HttpCompletionOption.ResponseHeadersRead, stop).ConfigureAwait(false);
            response.EnsureSuccessStatusCode();

            long total = response.Content.Headers.ContentLength ?? 0, done = 0;

            using var source = await response.Content.ReadAsStreamAsync().ConfigureAwait(false);
            using var target = new FileStream(file, FileMode.Create, FileAccess.Write, FileShare.None);

            var buffer = new byte[128 * 1024];
            int read;

            while ((read = await source.ReadAsync(buffer, 0, buffer.Length, stop).ConfigureAwait(false)) > 0)
            {
                await target.WriteAsync(buffer, 0, read, stop).ConfigureAwait(false);
                done += read;
                if (total > 0) progress?.Report((double)done / total);
            }

            if (total > 0 && done != total) throw new IOException("The download stopped early");
        }
    }
}
