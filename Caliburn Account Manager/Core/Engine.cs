using Microsoft.Win32;
using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;

namespace Caliburn
{
    /// <summary>Everything that runs by itself while the app is open.</summary>
    public static class Engine
    {
        private const string StartupKey = @"SOFTWARE\Microsoft\Windows\CurrentVersion\Run", StartupName = "Caliburn Account Manager";

        private static readonly CancellationTokenSource Stop = new CancellationTokenSource();
        private static int Started;

        /// <summary>Starts once the accounts are open.</summary>
        public static void Start()
        {
            if (Interlocked.Exchange(ref Started, 1) == 1) return;

            new Thread(Watch) { IsBackground = true, Name = "Watch" }.Start();

            Repeat("Presence", () => TimeSpan.FromMinutes(Settings.Number("General", "PresenceUpdateRate", 1, 9999)), () => Presence.Update(Accounts.All));
            Repeat("Cookies", () => TimeSpan.FromMinutes(5), Accounts.RefreshCookies);

            Ui.Background("Sessions", async () => { if (Settings.On("General", "CheckSessions")) await Accounts.CheckSessions(Accounts.All, Stop.Token); });
            Ui.Background("Version", Launcher.LoadVersion);
            Ui.Background("Pictures", async () => Ui.Push("faces", await Avatars.Headshots(Accounts.All.Select(account => account.UserID))));
            Ui.Background("Update", async () =>
            {
                Updater.Clean();
                if (Settings.On("General", "CheckForUpdates") && await Updater.Check() is object update) Ui.Push("update", update);
            });

            Settings.Changed += (section, name) =>
            {
                if (section == "General" && name == "ShowPresence") Ui.Background("Presence", () => Presence.Update(Accounts.All));
                if (section == "General" && name == "EnableMultiRbx") Ui.Background("Multi Roblox", () => CheckMulti());
            };

            Ui.Background("Multi Roblox", () => CheckMulti());
        }

        /// <summary>Offers to close the Roblox that keeps Multi Roblox from working.</summary>
        public static async Task CheckMulti(bool asked = false)
        {
            // One in the tray is closed without asking, which takes a moment.
            for (var until = DateTime.Now.AddSeconds(4); !MultiRoblox.Update(); await Task.Delay(400))
                if (asked || DateTime.Now > until) break;

            if (MultiRoblox.Update() || !asked && Settings.On("General", "HideRbxAlert")) return;
            if (MultiRoblox.Blocker != "roblox") { Ui.Warn(MultiRoblox.Reason, "Multi Roblox is not on"); return; }

            string answer = await Ui.Prompt("ask", new { title = "Roblox is already open", text = "Multi Roblox turns on when this Roblox is closed. Close it now?", yes = "Close Roblox", no = "Later", remember = !asked, icon = "alert" });
            if (answer != null && answer.EndsWith("!")) Settings.Set("General", "HideRbxAlert", "true");
            if (answer != "yes" && answer != "yes!") return;

            await Players.CloseAll();
            if (!MultiRoblox.Update()) Ui.Bad(MultiRoblox.Reason, "Multi Roblox is not on");
        }

        public static void End() => Stop.Cancel();

        private static void Repeat(string name, Func<TimeSpan> pause, Func<Task> work) => Task.Run(async () =>
        {
            while (!Stop.IsCancellationRequested)
            {
                try { await work(); }
                catch (Problem problem) { Log.Warn($"{name}: {problem.Message}"); }
                catch (Exception error) { Log.Error(name, error); }

                try { await Task.Delay(pause(), Stop.Token); }
                catch (OperationCanceledException) { return; }
            }
        });

        private static void Watch()
        {
            var next = DateTime.MinValue;
            var players = new List<Player>();

            while (!Stop.IsCancellationRequested)
            {
                try
                {
                    if (DateTime.Now >= next)
                    {
                        next = DateTime.Now.AddSeconds(1);
                        players = Players.All();
                        Launcher.Watch(players);
                        MultiRoblox.CloseTray();
                        AccountControl.Tick(players);
                    }

                    Watcher.Tick(players);
                }
                catch (Exception error) { Log.Error("Watching Roblox", error); next = DateTime.Now.AddSeconds(5); }

                Thread.Sleep(Watcher.Running ? (int)Math.Min(Settings.Number("Watcher", "ReadInterval", 50, 1000), 250) : 500);
            }
        }

        // Starting with Windows

        public static bool RunsAtStartup
        {
            get
            {
                using var key = Registry.CurrentUser.OpenSubKey(StartupKey);
                return key?.GetValue(StartupName) != null;
            }
            set
            {
                using var key = Registry.CurrentUser.CreateSubKey(StartupKey);
                if (value) key.SetValue(StartupName, StartupCommand); else key.DeleteValue(StartupName, false);
            }
        }

        private static string StartupCommand => $"\"{System.Windows.Forms.Application.ExecutablePath}\"";

        /// <summary>Fixes the entry after the folder was moved.</summary>
        public static void RepairStartup()
        {
            using var key = Registry.CurrentUser.OpenSubKey(StartupKey, true);
            if (key?.GetValue(StartupName) is string command && command != StartupCommand) key.SetValue(StartupName, StartupCommand);
        }
    }
}
