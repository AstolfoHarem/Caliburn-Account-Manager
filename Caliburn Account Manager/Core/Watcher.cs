using Microsoft.Win32;
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace Caliburn
{
    /// <summary>
    /// Watches running Roblox windows and closes the ones that got stuck: back in the home menu, disconnected,
    /// using too little memory or showing the wrong title. Also remembers window positions.
    /// </summary>
    public static class Watcher
    {
        private static readonly Dictionary<int, LogReader> Readers = new Dictionary<int, LogReader>();
        private static readonly object Gate = new object();
        private static HashSet<int> Existing;
        private static DateTime NextScan, NextRead;

        public static bool On(string name) => Settings.On("Watcher", name);
        public static bool Running => On("Enabled");

        /// <summary>Called several times a second; does its work at the intervals from the settings.</summary>
        public static void Tick(List<Player> players)
        {
            if (!Running) { Reset(); return; }

            var now = DateTime.Now;
            Existing ??= new HashSet<int>(players.Select(player => player.Id));

            if (now >= NextScan)
            {
                NextScan = now.AddSeconds(Settings.Number("Watcher", "ScanInterval", 1, 3600));
                Scan(players);
            }

            if (now >= NextRead)
            {
                NextRead = now.AddMilliseconds(Settings.Number("Watcher", "ReadInterval", 50, 60000));
                lock (Gate) foreach (var reader in Readers.Values.ToList()) reader.Read();
            }
        }

        private static void Reset()
        {
            if (Existing == null) return;
            Existing = null;

            lock (Gate)
            {
                foreach (var reader in Readers.Values) reader.Dispose();
                Readers.Clear();
            }
        }

        private static void Scan(List<Player> players)
        {
            var focused = Players.GetForegroundWindow();

            lock (Gate)
                foreach (int id in Readers.Keys.Where(id => players.All(player => player.Id != id)).ToList()) { Readers[id].Dispose(); Readers.Remove(id); }

            foreach (var player in players)
            {
                bool settled = (DateTime.Now - player.Started).TotalSeconds > 30;
                if (settled && On("SaveWindowPositions")) Players.RememberPosition(player);

                if (On("IgnoreExistingProcesses") && Existing.Contains(player.Id)) continue;

                var window = player.Window;
                if (window != IntPtr.Zero && window == focused) continue; // never touch the window in use

                if (settled)
                {
                    long memory = player.Memory, least = (long)Settings.Number("Watcher", "MemoryLowValue", 1, 100000);
                    string title = player.Title, expected = Settings.Get("Watcher", "ExpectedWindowTitle");

                    if (On("CloseRbxMemory") && memory < least) { Players.Kill(player, $"uses {memory} MB, less than {least}"); continue; }
                    if (On("CloseRbxWindowTitle") && title != expected) { Players.Kill(player, $"title is \"{title}\", not \"{expected}\""); continue; }
                }

                lock (Gate)
                    if (!Readers.ContainsKey(player.Id)) Readers[player.Id] = new LogReader(player);
            }
        }

        // Handle.exe, the way the original found logs. Only used when the log can't be found by its time.

        public static string HandleTool => Path.Combine(Paths.App, "Tools", "handle.exe");

        public static bool HandleAccepted
        {
            get
            {
                using var key = Registry.CurrentUser.OpenSubKey(@"SOFTWARE\Sysinternals\Handle");
                return key?.GetValue("EulaAccepted")?.ToString() == "1";
            }
        }

        /// <summary>Opens Handle once so the user can read and accept its terms.</summary>
        public static void ShowHandleTerms()
        {
            if (!HandleAccepted && File.Exists(HandleTool)) Process.Start(new ProcessStartInfo(HandleTool) { UseShellExecute = false })?.Dispose();
        }

        // Logs

        /// <summary>
        /// The log of a window. Its name carries the time it was made, which is a few seconds after the window started.
        /// </summary>
        public static string LogOf(Player player)
        {
            string folder = Path.Combine(Paths.RobloxData, "logs");
            if (!Directory.Exists(folder)) return null;

            var started = player.Started.ToUniversalTime();

            var match = new DirectoryInfo(folder).GetFiles("*_Player_*_last.log")
                .Where(file => !file.Name.Contains("CrashHandler"))
                .Select(file => (file, made: MadeAt(file)))
                .Select(entry => (entry.file, after: (entry.made - started).TotalSeconds))
                .Where(entry => entry.after >= -2 && entry.after < 40)
                .OrderBy(entry => entry.after).ToList();

            // Two windows opened at the same moment: read who joined instead of guessing.
            if (match.Count > 1 && player.Account is Account account)
                foreach (var entry in match)
                    if (UserIn(entry.file.FullName) == account.UserID) return entry.file.FullName;

            return match.Count > 0 ? match[0].file.FullName : HandleAccepted ? AskHandle(player) : null;
        }

        private static DateTime MadeAt(FileInfo file)
        {
            var match = Regex.Match(file.Name, @"_(\d{8}T\d{6})Z_");
            return match.Success && DateTime.TryParseExact(match.Groups[1].Value, "yyyyMMdd'T'HHmmss", CultureInfo.InvariantCulture, DateTimeStyles.AssumeUniversal | DateTimeStyles.AdjustToUniversal, out var made) ? made : file.CreationTimeUtc;
        }

        private static long UserIn(string file)
        {
            try
            {
                using var reader = new StreamReader(new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete));
                for (string line; (line = reader.ReadLine()) != null;)
                    if (Regex.Match(line, @"userid:(\d+)", RegexOptions.IgnoreCase) is Match match && match.Success) return long.Parse(match.Groups[1].Value);
            }
            catch (IOException) { }

            return 0;
        }

        private static string AskHandle(Player player)
        {
            if (!File.Exists(HandleTool)) return null;

            using var process = Process.Start(new ProcessStartInfo(HandleTool, $"-nobanner -p {player.Id}") { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true });
            var output = process.StandardOutput.ReadToEndAsync();
            if (!process.WaitForExit(6000)) { process.Kill(); return null; }

            var match = Regex.Match(output.Result, @"\\logs\\([\d+.]+_\w+_Player_\w+_last\.log)");
            string file = match.Success ? Path.Combine(Paths.RobloxData, "logs", match.Groups[1].Value) : null;
            return File.Exists(file) ? file : null;
        }

        /// <summary>Opens the logs of the running windows, or the folder when nothing runs.</summary>
        public static int OpenLogs()
        {
            var logs = Players.All().Select(LogOf).Where(file => file != null).Distinct().ToList();

            foreach (string log in logs) Process.Start(new ProcessStartInfo("notepad.exe", $"\"{log}\"") { UseShellExecute = false })?.Dispose();

            string folder = Path.Combine(Paths.RobloxData, "logs");
            if (logs.Count == 0)
            {
                if (!Directory.Exists(folder)) throw new Problem("Roblox has no logs yet");
                Process.Start(new ProcessStartInfo(folder) { UseShellExecute = true })?.Dispose();
            }

            return logs.Count;
        }

        /// <summary>Follows one log and decides when its window should be closed.</summary>
        private sealed class LogReader : IDisposable
        {
            private static readonly Regex
                Joined = new Regex(@"\[FLog::Output\] ! Joining game '[\w\-]{36}' place \d+ at", RegexOptions.Compiled),
                Left = new Regex(@"\[FLog::Network\] Sending disconnect with reason: \d+", RegexOptions.Compiled),
                ModelStart = new Regex(@"\[FLog::UGCGameController\] UGCGameController, initialized DataModel\((\w+)\)|\[FLog::SurfaceController\] SurfaceController\[_:1\]::start dataModel\((\w+)\)", RegexOptions.Compiled),
                ModelStop = new Regex(@"\[FLog::UGCGameController\] UGCGameController::leave \(blocking:\d+\) dataModel\((\w+)\)", RegexOptions.Compiled),
                ModelClosed = new Regex(@"\[FLog::SurfaceController\] SurfaceController\[_:1\]::stop", RegexOptions.Compiled),
                ModelPause = new Regex(@"\[FLog::SurfaceController\] SurfaceController\[_:1\]::pause dataModel\((\w+)\)", RegexOptions.Compiled),
                Home = new Regex(@"\[FLog::SingleSurfaceApp\] returnToLuaApp: \.\.\. App (not yet|has been) initialized, returning from game", RegexOptions.Compiled);

            private readonly Player Player;
            private readonly Decoder Decoder = Encoding.UTF8.GetDecoder();
            private readonly StringBuilder Rest = new StringBuilder();
            private FileStream Stream;
            private DateTime NextTry = DateTime.MinValue, Disconnected = DateTime.Now.AddSeconds(90);
            private int Tries;
            private bool Finding, Connected, Paused, Closing;
            private string Model, Last = string.Empty;

            public LogReader(Player player) => Player = player;

            public void Read()
            {
                if (Closing) return;

                double timeout = Settings.Number("Watcher", "NoConnectionTimeout", 0, 100000), without = (DateTime.Now - Disconnected).TotalSeconds;
                if (On("ExitIfNoConnection") && timeout > 0 && !Connected && without > timeout) { Close($"no connection for {without:0} seconds"); return; }

                if (Stream == null) { Find(); return; }

                try
                {
                    var bytes = new byte[64 * 1024];
                    var chars = new char[64 * 1024];
                    int count;

                    while (!Closing && (count = Stream.Read(bytes, 0, bytes.Length)) > 0)
                    {
                        Rest.Append(chars, 0, Decoder.GetChars(bytes, 0, count, chars, 0));
                        string text = Rest.ToString();
                        int end = text.LastIndexOf('\n');
                        if (end < 0) continue;

                        Rest.Clear().Append(text, end + 1, text.Length - end - 1);
                        foreach (string line in text.Substring(0, end).Split('\n')) { Line(line); if (Closing) return; }
                    }
                }
                catch (Exception error) when (error is IOException || error is ObjectDisposedException) { Log.Warn($"The log of Roblox {Player.Id} could not be read: {error.Message}"); }
            }

            private void Find()
            {
                if (Finding || Tries > 30 || DateTime.Now < NextTry) return;

                Finding = true;
                Tries++;
                NextTry = DateTime.Now.AddSeconds(1.5);

                Task.Run(() =>
                {
                    try
                    {
                        string file = LogOf(Player);
                        if (file == null) return;

                        Stream = new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
                        Log.Info($"Watching Roblox {Player.Id} with {Path.GetFileName(file)}");
                    }
                    catch (Exception error) { Log.Warn($"No log for Roblox {Player.Id}: {error.Message}"); }
                    finally { Finding = false; }
                });
            }

            private void Line(string line)
            {
                if (Joined.IsMatch(line)) Connected = true;
                else if (Left.IsMatch(line)) { Connected = false; Disconnected = DateTime.Now; }
                else if (Model == null && ModelStart.Match(line) is Match start && start.Success)
                {
                    Model = start.Groups[1].Success ? start.Groups[1].Value : start.Groups[2].Value;
                    Paused = false;
                }
                else if (ModelPause.Match(line) is Match pause && pause.Success && pause.Groups[1].Value == Model) Paused = true;
                else if (Home.IsMatch(line))
                {
                    // Teleports pass through here too. Only a game that was really left counts.
                    bool left = !On("VerifyDataModel") || Paused || ModelStop.Match(Last) is Match stop && stop.Success && stop.Groups[1].Value == Model;

                    if (left)
                    {
                        Model = null;
                        if (On("ExitOnBeta")) Close("back in the home menu");
                    }
                }
                else if (Paused && On("VerifyDataModel") && ModelClosed.IsMatch(line)) Model = null;

                Last = line;
            }

            private void Close(string reason)
            {
                Closing = true;
                Dispose();
                Players.Kill(Player, reason);
            }

            public void Dispose()
            {
                Stream?.Dispose();
                Stream = null;
            }
        }
    }
}
