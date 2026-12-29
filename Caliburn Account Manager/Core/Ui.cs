using System;
using System.Collections.Generic;
using System.Security.Cryptography;
using System.Text;
using System.Threading.Tasks;

namespace Caliburn
{
    /// <summary>A problem the user should read. Anything else that is thrown counts as a bug and goes to the log.</summary>
    public sealed class Problem : Exception
    {
        public Problem(string message) : base(message) { }
    }

    /// <summary>How the code below the window talks to it: events, notifications and questions.</summary>
    public static class Ui
    {
        public static Action<string, object> Push = (name, data) => { };
        public static Func<string, object, Task<string>> Prompt = (name, data) => Task.FromResult<string>(null);

        public static void Toast(string kind, string text, string title = null) => Push("toast", new { kind, text, title });
        public static void Good(string text, string title = null) => Toast("ok", text, title);
        public static void Info(string text, string title = null) => Toast("info", text, title);
        public static void Warn(string text, string title = null) => Toast("warn", text, title);
        public static void Bad(string text, string title = null) => Toast("bad", text, title);

        /// <summary>A yes/no question. With <paramref name="remember"/> it offers "Don't show again".</summary>
        public static async Task<bool> Ask(string title, string text, string yes = "Yes", string no = "No", bool remember = true, bool rememberNo = true, bool danger = false, string icon = null)
        {
            string key = Hash($"{title}.{text}");

            if (remember && Settings.Has("Prompts", key))
                return Settings.On("Prompts", key);

            string answer = await Prompt("ask", new { title, text, yes, no, remember, danger, icon });
            bool accepted = answer == "yes" || answer == "yes!";

            if (remember && answer != null && answer.EndsWith("!") && (accepted || rememberNo))
                Settings.Set("Prompts", key, accepted ? "true" : "false");

            return accepted;
        }

        private static string Hash(string text)
        {
            using var md5 = MD5.Create(); // same names the original used for remembered answers
            return BitConverter.ToString(md5.ComputeHash(Encoding.UTF8.GetBytes(text))).Replace("-", string.Empty);
        }

        /// <summary>Runs something in the background and logs it if it fails.</summary>
        public static void Background(string name, Func<Task> work) => Task.Run(async () =>
        {
            try { await work(); }
            catch (Problem problem) { Bad(problem.Message); }
            catch (OperationCanceledException) { }
            catch (Exception error) { Log.Error(name, error); }
        });

        public static string Plural(int count, string word) => $"{count} {word}{(count == 1 ? string.Empty : "s")}";

        public static IEnumerable<List<T>> Chunks<T>(IList<T> items, int size)
        {
            for (int start = 0; start < items.Count; start += size)
            {
                var part = new List<T>();
                for (int i = start; i < Math.Min(start + size, items.Count); i++) part.Add(items[i]);
                yield return part;
            }
        }
    }
}
