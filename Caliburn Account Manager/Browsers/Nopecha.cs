using Newtonsoft.Json.Linq;
using PuppeteerSharp;
using System;
using System.Collections.Generic;
using System.Linq;
using System.Net.Http;
using System.Text;
using System.Threading.Tasks;

namespace Caliburn.Browsers
{
    /// <summary>
    /// The NopeCHA helper of the original manager. It does nothing until the user enters their own key, and only marks
    /// the answer unless "solve automatically" is on. The service receives the key and the picture of the task.
    /// </summary>
    internal static class Nopecha
    {
        private const string Service = "https://api.nopecha.com/";
        private static readonly HttpClient Client = new HttpClient();

        public static string Key => Settings.Get("General", "NopechaKey").Trim();

        public static async void Watch(IPage page, IFrame frame)
        {
            if (Key.Length == 0) return;

            try
            {
                for (int i = 0; i < 50 && string.IsNullOrEmpty(frame.Name); i++) await Task.Delay(200);
                if (frame.Name != "CaptchaFrame" && frame.Name != "CaptchaFrame2" && frame.Name != "game-core-frame") return;

                var sent = new Dictionary<string, string>();
                var solved = new HashSet<string>();

                while (!page.IsClosed && !frame.Detached)
                {
                    await Task.Delay(500);
                    try { await Step(frame, sent, solved); }
                    catch (PuppeteerException) { } // the frame was changing
                    catch (HttpRequestException error) { Log.Warn($"NopeCHA: {error.Message}"); await Task.Delay(3000); }
                }
            }
            catch (Exception error) { Log.Warn($"NopeCHA stopped: {error.Message}"); }
        }

        private static async Task<IElementHandle> First(IFrame frame, string selector, string path)
        {
            if (selector != null && await frame.QuerySelectorAsync(selector) is IElementHandle found) return found;
            return path == null ? null : (await frame.XPathAsync(path)).FirstOrDefault();
        }

        private static async Task Step(IFrame frame, Dictionary<string, string> sent, HashSet<string> solved)
        {
            const string root = "//*[@id=\"root\"]/div/div[1]";

            var start = await First(frame, "#home_children_button", $"{root}/button") ?? await First(frame, "#wrong_children_button", null);
            if (start != null) await start.ClickAsync();

            var picture = await First(frame, "#game_challengeItem_image", $"{root}/div/div[3]/div/button[1]");
            var question = await First(frame, null, "//*[@id=\"game_children_text\"]/h2") ?? await First(frame, null, $"{root}/div/div[1]/h2");
            if (picture == null || question == null) return;

            string task = await frame.EvaluateFunctionAsync<string>("e => e.textContent", question);
            string source = await frame.EvaluateFunctionAsync<string>("e => e.src || ''", picture);

            if (string.IsNullOrEmpty(source))
                source = await frame.EvaluateFunctionAsync<string>("e => { const m = (e.style.backgroundImage || '').match(/\"(.+?)\"/); return m ? fetch(m[1]).then(r => r.blob()).then(b => new Promise(done => { const f = new FileReader; f.onload = () => done(f.result); f.readAsDataURL(b) })) : '' }", picture);

            int comma = source?.IndexOf(',') ?? -1;
            if (string.IsNullOrEmpty(task) || comma < 0 || solved.Contains(source)) return;

            if (!sent.TryGetValue(source, out string id))
            {
                var body = new JObject { ["key"] = Key, ["type"] = "funcaptcha", ["task"] = task, ["image_data"] = new JArray(source.Substring(comma + 1)) };
                var reply = JObject.Parse(await (await Client.PostAsync(Service, new StringContent(body.ToString(), Encoding.UTF8, "application/json"))).Content.ReadAsStringAsync());

                if (reply["error"] == null && reply["data"] != null) sent[source] = (string)reply["data"];
                else Log.Warn($"NopeCHA answered: {reply["message"] ?? reply["error"]}");

                await Task.Delay(500);
                return;
            }

            var answer = JObject.Parse(await Client.GetStringAsync($"{Service}?key={Uri.EscapeDataString(Key)}&id={Uri.EscapeDataString(id)}"));
            if (answer["error"] != null || !(answer["data"] is JArray data)) return;

            int index = data.Select(value => (bool)value).ToList().IndexOf(true) + 1;
            var correct = await First(frame, null, $"//*[@id=\"image{index}\"]/a") ?? await First(frame, null, $"{root}/div/div[3]/div/button[{index}]");
            if (correct == null) return;

            await frame.EvaluateFunctionAsync("e => { e.style.backgroundColor = '#00ff00'; e.style.opacity = '.6' }", correct);
            if (Settings.On("General", "NopechaAutoSolve")) await correct.ClickAsync();

            solved.Add(source);
            await Task.Delay(1800);
        }
    }
}
