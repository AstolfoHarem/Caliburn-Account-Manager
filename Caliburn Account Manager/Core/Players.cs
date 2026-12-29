using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Management;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using System.Threading.Tasks;

namespace Caliburn
{
    /// <summary>A running Roblox window.</summary>
    public sealed class Player
    {
        public Process Process;
        public string Tracker = string.Empty;
        public DateTime Started;

        /// <summary>Started with Windows, only to sit in the tray.</summary>
        public bool Tray;
        /// <summary>Whether it ever had a window, and when it last did.</summary>
        public bool Shown;
        public DateTime LastWindow = DateTime.Now;

        public int Id; // the process does not tell any more once it ended
        public IntPtr Window { get { try { Process.Refresh(); return Process.MainWindowHandle; } catch { return IntPtr.Zero; } } }
        public string Title { get { try { Process.Refresh(); return Process.MainWindowTitle; } catch { return string.Empty; } } }
        public long Memory { get { try { Process.Refresh(); return Process.WorkingSet64 / 1024 / 1024; } catch { return 0; } } }
        public bool Gone { get { try { return Process.HasExited; } catch (InvalidOperationException) { return true; } catch { return false; } } }
        /// <summary>Runs without a window: in the tray, or left behind after the game was closed. One that is still starting does not count.</summary>
        public bool Idle
        {
            get
            {
                if (Window != IntPtr.Zero) return false;
                double quiet = (DateTime.Now - LastWindow).TotalSeconds;
                return Shown ? quiet > Players.LeftAfter : Tray ? quiet > 2 : quiet > Players.LeftAfter && (DateTime.Now - Started).TotalMinutes > 3;
            }
        }

        public Account Account => Tracker.Length == 0 ? null : Accounts.All.FirstOrDefault(account => account.BrowserTrackerID == Tracker);
    }

    /// <summary>Finds and controls Roblox windows.</summary>
    public static class Players
    {
        [StructLayout(LayoutKind.Sequential)] public struct Area { public int Left, Top, Right, Bottom; }

        [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr window, out Area area);
        [DllImport("user32.dll")] private static extern bool MoveWindow(IntPtr window, int x, int y, int width, int height, bool repaint);
        [DllImport("user32.dll")] private static extern bool ShowWindowAsync(IntPtr window, int command);
        [DllImport("user32.dll")] private static extern bool IsIconic(IntPtr window);
        [DllImport("user32.dll")] private static extern bool SetForegroundWindow(IntPtr window);

        /// <summary>The process name. Tests use another program here.</summary>
        public static string Name = "RobloxPlayerBeta";
        /// <summary>Runs next to every Roblox and sometimes stays behind.</summary>
        public static string HelperName = "RobloxCrashHandler";
        /// <summary>Seconds without a window until Roblox counts as left behind.</summary>
        public static double LeftAfter = 10;

        private static readonly Dictionary<int, Player> Known = new Dictionary<int, Player>();
        private static readonly HashSet<int> Helpers = new HashSet<int>();

        /// <summary>Every Roblox that plays or is about to. One that only sits in the tray is left out.</summary>
        public static List<Player> All() => Every().Where(player => !player.Tray || player.Shown).ToList();

        /// <summary>Every Roblox, also the ones without a window.</summary>
        public static List<Player> Every()
        {
            lock (Known)
            {
                var running = Process.GetProcessesByName(Name);
                var ids = new HashSet<int>(running.Select(process => process.Id));

                foreach (int id in Known.Keys.Where(id => !ids.Contains(id) || Known[id].Gone).ToList()) Known.Remove(id); // not disposed, it may be in use while it is being closed
                Helpers.RemoveWhere(id => !ids.Contains(id));

                foreach (var process in running)
                {
                    if (Known.ContainsKey(process.Id) || Helpers.Contains(process.Id)) { process.Dispose(); continue; }

                    // Roblox starts a second, protected process. Touching it would kick the player.
                    string command = CommandLine(process.Id);
                    DateTime started;

                    try { started = process.StartTime; if (process.HasExited) continue; }
                    catch { Helpers.Add(process.Id); continue; }

                    if (string.IsNullOrEmpty(command) || command.StartsWith(@"\??\"))
                    {
                        if ((DateTime.Now - started).TotalSeconds > 5) Helpers.Add(process.Id);
                        continue;
                    }

                    Known[process.Id] = new Player { Id = process.Id, Process = process, Started = started, Tracker = TrackerOf(command), Tray = command.IndexOf("--launch-to-tray", StringComparison.OrdinalIgnoreCase) >= 0 };
                }

                foreach (var player in Known.Values)
                    if (player.Window != IntPtr.Zero) { player.Shown = true; player.LastWindow = DateTime.Now; }

                return Known.Values.OrderBy(player => player.Started).ToList();
            }
        }

        /// <summary>New Roblox versions pass the whole link, old ones used -b.</summary>
        public static string TrackerOf(string command)
        {
            var match = Regex.Match(command ?? string.Empty, @"(?:browsertrackerid:|(?:^|\s)-b\s+)(\d+)", RegexOptions.IgnoreCase);
            return match.Success ? match.Groups[1].Value : string.Empty;
        }

        private static string CommandLine(int id)
        {
            try
            {
                using var search = new ManagementObjectSearcher($"SELECT CommandLine FROM Win32_Process WHERE ProcessId = {id}");
                using var found = search.Get();
                return found.Cast<ManagementBaseObject>().FirstOrDefault()?["CommandLine"]?.ToString();
            }
            catch (ManagementException) { return null; }
        }

        public static List<Player> Of(Account account) => string.IsNullOrEmpty(account.BrowserTrackerID) ? new List<Player>() : Every().Where(player => player.Tracker == account.BrowserTrackerID).ToList();

        public static bool Minimize(Player player) => player.Window != IntPtr.Zero && !IsIconic(player.Window) && ShowWindowAsync(player.Window, 6);

        public static bool Show(Player player)
        {
            var window = player.Window;
            if (window == IntPtr.Zero) return false;

            if (IsIconic(window)) ShowWindowAsync(window, 9);
            return SetForegroundWindow(window);
        }

        /// <summary>Closes the window first, so the game notices the player left, and ends the process if that did not help.</summary>
        public static async Task Close(Player player)
        {
            try
            {
                for (int i = 0; i < 2 && !player.Gone; i++)
                {
                    player.Process.CloseMainWindow();
                    await Task.Delay(250);
                }

                if (!player.Gone) player.Process.Kill();
                await Task.Run(() => player.Process.WaitForExit(3000));
            }
            catch (Exception error) { if (!player.Gone) Log.Warn($"Roblox {player.Id} could not be closed: {error.Message}"); }
        }

        /// <summary>Ends every Roblox process: windows, the tray, and anything left behind. Studio is not touched.</summary>
        public static async Task<object> CloseAll()
        {
            var players = Every();
            int windows = players.Count(player => player.Window != IntPtr.Zero);
            var folders = players.Select(FolderOf).Where(folder => folder != null).ToList();

            await Task.WhenAll(players.Select(Close));

            // The protected second process, and crash handlers that belong to the player.
            int left = players.Count - windows;
            var rest = await Task.Run(() => Process.GetProcessesByName(Name).Concat(Process.GetProcessesByName(HelperName).Where(process => IsPlayers(process, folders))).ToList());

            foreach (var process in rest)
            {
                try { process.Kill(); await Task.Run(() => process.WaitForExit(3000)); left++; }
                catch (Exception error) { Log.Warn($"{process.Id} could not be closed: {error.Message}"); }
                finally { process.Dispose(); }
            }

            int still = Every().Count;
            Log.Info($"Closed every Roblox: {windows} windows, {left} without one{(still > 0 ? $", {still} still running" : string.Empty)}");
            return new { windows, left, still };
        }

        private static string FolderOf(Player player)
        {
            try { return System.IO.Path.GetDirectoryName(player.Process.MainModule.FileName); }
            catch (Exception) { return null; }
        }

        /// <summary>Studio has the same crash handler in its own folder.</summary>
        private static bool IsPlayers(Process process, List<string> folders)
        {
            try
            {
                string folder = System.IO.Path.GetDirectoryName(process.MainModule.FileName);
                return folders.Contains(folder, StringComparer.OrdinalIgnoreCase) || System.IO.File.Exists(System.IO.Path.Combine(folder, Name + ".exe"));
            }
            catch (Exception) { return false; }
        }

        public static void Kill(Player player, string reason)
        {
            Log.Info($"Closing Roblox {player.Id}: {reason}");
            try { player.Process.Kill(); }
            catch (Exception error) { Log.Warn($"Roblox {player.Id} could not be closed: {error.Message}"); }
        }

        // Window positions

        private static readonly string[] PositionFields = { "Window_Position_X", "Window_Position_Y", "Window_Width", "Window_Height" };

        public static void RememberPosition(Player player)
        {
            var account = player.Account;
            var window = player.Window;
            if (account == null || window == IntPtr.Zero || IsIconic(window) || !GetWindowRect(window, out var area)) return;

            var values = new[] { area.Left, area.Top, area.Right - area.Left, area.Bottom - area.Top };
            if (PositionFields.Select(account.Field).SequenceEqual(values.Select(value => value.ToString()))) return;

            for (int i = 0; i < 4; i++) account.SetField(PositionFields[i], values[i].ToString());
            Accounts.Save();
        }

        public static async Task RestorePosition(Account account)
        {
            if (!Settings.On("Watcher", "SaveWindowPositions")) return;

            var values = new int[4];
            for (int i = 0; i < 4; i++)
                if (!int.TryParse(account.Field(PositionFields[i]), out values[i])) return;

            for (var until = DateTime.Now.AddSeconds(45); DateTime.Now < until; await Task.Delay(350))
                if (Of(account).LastOrDefault() is Player player && player.Window != IntPtr.Zero)
                {
                    MoveWindow(player.Window, values[0], values[1], values[2], values[3], true);
                    return;
                }
        }
    }
}
