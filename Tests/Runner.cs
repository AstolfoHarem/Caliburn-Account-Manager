using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows.Forms;

namespace Caliburn.Tests
{
    /// <summary>
    /// Tests.exe                       runs every check
    /// Tests.exe name                  runs the checks with that name
    /// Tests.exe --app folder [--real] opens the real window with made-up accounts; --real loads public game data from Roblox
    /// </summary>
    public static class Runner
    {
        /// <summary>Every run has its own name for the pretend Roblox, so several can run at once.</summary>
        private const string Pretend = "PretendRoblox";
        public static readonly string Player = $"{Pretend}{Process.GetCurrentProcess().Id}";

        private static int Good, Bad;

        public static readonly FakeRoblox Roblox = new FakeRoblox();
        public static readonly List<(string Name, object Data)> Events = new List<(string, object)>();

        /// <summary>Answers for the next questions the app asks.</summary>
        public static readonly Queue<string> Answers = new Queue<string>();
        public static readonly List<string> Questions = new List<string>();

        public static string Folder;
        private static bool Checking;

        [STAThread]
        public static int Main(string[] arguments)
        {
            if (Path.GetFileNameWithoutExtension(Application.ExecutablePath).StartsWith(Pretend)) return PretendRoblox(arguments);

            Http.Handler = Roblox;
            // Nothing here may ever reach the real Roblox or the real account manager.
            Players.Name = Player;
            Players.HelperName = Player + "Helper";
            MultiRoblox.Lock = $"{Player}_singletonMutex";
            MultiRoblox.OldManager = Player + "Manager";
            Program.Lock = Player + "_app";
            Launcher.Start = StartPretendRoblox;
            ClientSettings.Registered = () => new string[0];

            if (arguments.FirstOrDefault() == "--app") return App(arguments);
            if (arguments.FirstOrDefault() == "--browser") return BrowserCheck.Run(arguments);

            Checking = true;
            Folder = Path.Combine(Path.GetTempPath(), $"caliburn-tests-{Guid.NewGuid():N}");

            try
            {
                Paths.Choose(Path.Combine(Folder, "data"));
                UseFolder();
                Settings.Load();
                Accounts.Load();

                Ui.Push = (name, data) => { lock (Events) Events.Add((name, data)); };
                Ui.Prompt = (name, data) =>
                {
                    lock (Questions) Questions.Add((string)Newtonsoft.Json.Linq.JObject.FromObject(data)["text"]);
                    lock (Answers) return Task.FromResult(Answers.Count > 0 ? Answers.Dequeue() : "no");
                };

                foreach (var check in typeof(Checks).GetMethods().Where(method => method.DeclaringType == typeof(Checks) && method.IsStatic && method.ReturnType == typeof(Task)))
                {
                    if (arguments.Length > 0 && !arguments.Contains(check.Name)) continue;

                    Console.WriteLine($"\n{check.Name}");
                    var watch = Stopwatch.StartNew();

                    try { ((Task)check.Invoke(null, null)).GetAwaiter().GetResult(); }
                    catch (Exception error) { Check("ran to the end", false, error.ToString()); }

                    if (watch.ElapsedMilliseconds > 3000) Console.WriteLine($"  took {watch.Elapsed.TotalSeconds:0.0} s");
                }
            }
            finally
            {
                foreach (var process in Process.GetProcessesByName(Player)) try { process.Kill(); } catch { }
                MultiRoblox.Stop();
                System.Threading.Thread.Sleep(300);
                try { Directory.Delete(Folder, true); } catch (IOException error) { Console.WriteLine(error.Message); }
            }

            Console.WriteLine($"\n{Good} passed, {Bad} failed");
            return Bad;
        }

        /// <summary>Roblox logs and versions come from the test folder, never from the real Roblox.</summary>
        private static void UseFolder()
        {
            Paths.RobloxData = Path.Combine(Folder, "Roblox");
            Directory.CreateDirectory(Path.Combine(Paths.RobloxData, "logs"));
            Directory.CreateDirectory(Path.Combine(Paths.RobloxData, "Versions", "version-test"));
            File.WriteAllText(Path.Combine(Paths.RobloxData, "Versions", "version-test", "RobloxPlayerBeta.exe"), string.Empty);
        }

        public static void Check(string what, bool good, object detail = null)
        {
            if (good) Good++; else Bad++;
            Console.WriteLine($"  {(good ? "ok  " : "FAIL")} {what}{(good || detail == null ? string.Empty : $"\n       {detail}")}");
        }

        /// <summary>Expects a message for the user.</summary>
        public static async Task Refused(string what, string message, Func<Task> work)
        {
            try { await work(); Check(what, false, "nothing was refused"); }
            catch (Problem problem) { Check(what, problem.Message.IndexOf(message, StringComparison.OrdinalIgnoreCase) >= 0, problem.Message); }
        }

        public static async Task<bool> Until(Func<bool> done, double seconds = 8)
        {
            for (var until = DateTime.Now.AddSeconds(seconds); DateTime.Now < until; await Task.Delay(50))
                if (done()) return true;
            return done();
        }

        // Pretend Roblox

        public static readonly List<string> Started = new List<string>();

        private static void StartPretendRoblox(ProcessStartInfo info)
        {
            lock (Started) Started.Add($"{info.FileName} {info.Arguments}".Trim());

            string program = Path.Combine(Folder, $"{Player}.exe");
            if (!File.Exists(program)) File.Copy(Application.ExecutablePath, program);

            string argument = info.FileName.StartsWith("roblox-player:") ? info.FileName : info.Arguments.Replace("\"", string.Empty);
            Process.Start(new ProcessStartInfo(program, $"\"{argument}\"{(Checking ? " --hidden" : string.Empty)}") { UseShellExecute = false })?.Dispose();
        }

        /// <summary>Starts a stand-in under another name or in the tray.</summary>
        public static Process StartOther(string name, string arguments, bool holdsLock)
        {
            string program = Path.Combine(Folder, $"{name}.exe");
            if (!File.Exists(program)) File.Copy(Application.ExecutablePath, program);

            var info = new ProcessStartInfo(program, arguments) { UseShellExecute = false };
            if (holdsLock) info.EnvironmentVariables["PRETEND_LOCK"] = MultiRoblox.Lock;
            return Process.Start(info);
        }

        /// <summary>A small window that stands in for a game.</summary>
        private static int PretendRoblox(string[] arguments)
        {
            // Takes the lock like the real one, when a check asks for it.
            string name = Environment.GetEnvironmentVariable("PRETEND_LOCK");
            using var mutex = string.IsNullOrEmpty(name) ? null : new System.Threading.Mutex(true, name);

            var end = new Timer { Interval = 100 * 1000 };
            end.Tick += (_, __) => Application.Exit();

            if (arguments.Contains("--launch-to-tray"))
            {
                end.Start();
                Application.Run();
                return 0;
            }

            Application.EnableVisualStyles();
            var form = new QuietForm { Text = "Roblox", ClientSize = new Size(300, 160), StartPosition = FormStartPosition.WindowsDefaultLocation, BackColor = Color.FromArgb(40, 60, 90) };
            if (arguments.Contains("--hidden")) { form.StartPosition = FormStartPosition.Manual; form.Location = new Point(-3000, -3000); }
            form.Controls.Add(new Label { Dock = DockStyle.Fill, ForeColor = Color.White, TextAlign = ContentAlignment.MiddleCenter, Text = $"Pretend Roblox\n{Players.TrackerOf(string.Join(" ", arguments))}" });
            // Sometimes Roblox stays behind after its window is closed.
            if (int.TryParse(Environment.GetEnvironmentVariable("PRETEND_LEAVE"), out int leave))
            {
                end.Start();
                var hide = new Timer { Interval = leave };
                hide.Tick += (_, __) => form.Hide();
                hide.Start();
            }

            var timer = new Timer { Interval = 10 * 60 * 1000 };
            timer.Tick += (_, __) => form.Close();
            timer.Start();
            Application.Run(form);
            return 0;
        }

        /// <summary>Opens without taking the keyboard away from what is being used.</summary>
        private sealed class QuietForm : Form { protected override bool ShowWithoutActivation => true; }

        // The window

        /// <summary>Notes in hang.txt when the window stops answering.</summary>
        private static void WatchForHangs(string file) => new System.Threading.Thread(() =>
        {
            for (; ; System.Threading.Thread.Sleep(1000))
            {
                if (OnUi.Context == null) continue;
                using var answered = new System.Threading.ManualResetEventSlim();
                OnUi.Context.Post(_ => { try { answered.Set(); } catch (ObjectDisposedException) { } }, null);
                if (!answered.Wait(2500)) File.AppendAllText(file, $"{DateTime.Now:T} no answer\r\n");
            }
        }) { IsBackground = true }.Start();

        private static int App(string[] arguments)
        {
            Folder = arguments[1];
            string data = Path.Combine(Folder, "data");
            bool first = !File.Exists(Path.Combine(data, "RAMSettings.ini"));

            Directory.CreateDirectory(data);
            UseFolder();
            Roblox.Real = arguments.Contains("--real");
            MadeUp.People(Roblox);

            // Never holds the cookie file of the real Roblox.
            File.WriteAllText(Path.Combine(data, "no773fix.txt"), string.Empty);

            if (first && !arguments.Contains("--empty"))
            {
                File.WriteAllBytes(Path.Combine(data, "AccountData.json"), Cryptography.Protect(MadeUp.Accounts(Roblox)));
                File.WriteAllText(Path.Combine(data, "RAMSettings.ini"), "[General]\r\nAccountJoinDelay=2\r\nEnableMultiRbx=true\r\nCheckForUpdates=false\r\n");
            }

            File.WriteAllText(Path.Combine(Folder, "cookie.txt"), Roblox.Add(9000000050, "PretendNew").Cookie);
            WatchForHangs(Path.Combine(Folder, "hang.txt"));

            Environment.SetEnvironmentVariable("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", "--remote-debugging-port=" + (arguments.FirstOrDefault(argument => argument.StartsWith("--port="))?.Substring(7) ?? "9333"));
            Program.Main(new[] { "--data", data }.Concat(arguments.Where(argument => argument == "--updated")).ToArray());
            return 0;
        }
    }
}
