using System;
using System.IO;
using System.Linq;
using System.Net.Http;
using System.Threading.Tasks;
using Yove.Proxy;

namespace Caliburn.Browsers
{
    /// <summary>Picks a working line of proxies.txt. Format: [socks5://]address:port[@user:password]</summary>
    internal static class Proxies
    {
        public static async Task<ProxyClient> Find()
        {
            if (!Settings.On("General", "UseProxies") || !File.Exists(Paths.Proxies)) return null;

            var random = new Random();
            var lines = File.ReadAllLines(Paths.Proxies).Select(line => line.Trim()).Where(line => line.Length > 0 && !line.StartsWith("#"))
                .OrderBy(_ => random.Next()).Take((int)Settings.Number("General", "ProxyTestLimit", 1, 1000));

            foreach (string line in lines)
            {
                var proxy = Read(line);
                if (proxy == null) continue;

                try
                {
                    using var handler = new HttpClientHandler { Proxy = proxy };
                    using var client = new HttpClient(handler) { Timeout = TimeSpan.FromMilliseconds(Settings.Number("General", "ProxyTimeout", 100, 120000)) };
                    (await client.GetAsync("https://auth.roblox.com/")).EnsureSuccessStatusCode();
                    return proxy;
                }
                catch (Exception error)
                {
                    Log.Info($"A proxy did not work: {error.GetType().Name}");
                    proxy.Dispose();
                }
            }

            throw new Problem("None of the proxies worked");
        }

        private static ProxyClient Read(string line)
        {
            var type = line.StartsWith("socks5://") ? ProxyType.Socks5 : line.StartsWith("socks4://") ? ProxyType.Socks4 : ProxyType.Http;

            int scheme = line.IndexOf("://"), at = line.IndexOf('@');
            string address = line.Substring(scheme < 0 ? 0 : scheme + 3), user = string.Empty, password = string.Empty;

            if (at >= 0)
            {
                string login = line.Substring(at + 1);
                address = address.Substring(0, address.IndexOf('@'));
                int colon = login.IndexOf(':');
                if (colon >= 0) { user = login.Substring(0, colon); password = login.Substring(colon + 1); }
            }

            return Uri.TryCreate($"http://{address}", UriKind.Absolute, out var url) ? new ProxyClient(url.Host, url.Port, user, password, type) : null;
        }
    }
}
