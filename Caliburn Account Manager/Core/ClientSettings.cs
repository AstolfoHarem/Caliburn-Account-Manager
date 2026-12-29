using Microsoft.Win32;
using Newtonsoft.Json;
using Newtonsoft.Json.Linq;
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;

namespace Caliburn
{
    /// <summary>Finds the installed Roblox and writes its ClientAppSettings.json (frame rate, or a file the user picked).</summary>
    public static class ClientSettings
    {
        private const string Fps = "DFIntTaskSchedulerTargetFps";
        private static readonly object Gate = new object();

        /// <summary>The folder of the installed player, or null.</summary>
        public static string RobloxFolder(string version = null)
        {
            string local = Path.Combine(Paths.RobloxData, "Versions"), programs = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86), "Roblox", "Versions");

            if (!string.IsNullOrEmpty(version))
                return new[] { local, programs }.Select(folder => Path.Combine(folder, version)).FirstOrDefault(IsPlayer);

            if (Registered().FirstOrDefault(IsPlayer) is string registered) return registered;

            return new[] { local, programs }.Where(Directory.Exists).SelectMany(Directory.GetDirectories).Where(IsPlayer).OrderByDescending(Directory.GetLastWriteTimeUtc).FirstOrDefault();
        }

        /// <summary>The folders Windows opens Roblox links with. Tests replace this.</summary>
        public static Func<IEnumerable<string>> Registered = () =>
            new[] { @"roblox-player\shell\open\command", @"roblox\DefaultIcon" }.Select(name =>
            {
                using var key = Registry.ClassesRoot.OpenSubKey(name);
                var match = Regex.Match(key?.GetValue(string.Empty) as string ?? string.Empty, "\"?([^\"]+?\\.exe)", RegexOptions.IgnoreCase);
                return match.Success ? Path.GetDirectoryName(match.Groups[1].Value) : null;
            }).ToList();

        private static bool IsPlayer(string folder) => !string.IsNullOrEmpty(folder) && Path.GetFileName(folder).StartsWith("version-") && File.Exists(Path.Combine(folder, "RobloxPlayerBeta.exe"));

        public static void Apply()
        {
            bool custom = File.Exists(Settings.Get("General", "CustomClientSettings")), unlock = Settings.On("General", "UnlockFPS");
            if (!custom && !unlock) return;

            string player = RobloxFolder();
            if (player == null) { Log.Warn("Client settings skipped, Roblox was not found"); return; }

            lock (Gate)
            {
                string folder = Path.Combine(player, "ClientSettings"), file = Path.Combine(folder, "ClientAppSettings.json");
                Directory.CreateDirectory(folder);

                if (custom) { File.Copy(Settings.Get("General", "CustomClientSettings"), file, true); return; }

                JObject values = null;
                try { if (File.Exists(file)) values = JObject.Parse(File.ReadAllText(file)); }
                catch (JsonException) { }

                values ??= new JObject();
                values[Fps] = (int)Settings.Number("General", "MaxFPSValue", 1, 9999);
                File.WriteAllText(file, values.ToString(Formatting.None));
            }
        }

        /// <summary>Keeps a copy of the picked file, so moving the original changes nothing.</summary>
        public static void Use(string file)
        {
            if (string.IsNullOrEmpty(file)) { Settings.Set("General", "CustomClientSettings", string.Empty); return; }

            try { JObject.Parse(File.ReadAllText(file)); }
            catch (JsonException) { throw new Problem("This file is not valid JSON"); }

            if (!string.Equals(file, Paths.ClientSettings, StringComparison.OrdinalIgnoreCase)) File.Copy(file, Paths.ClientSettings, true);
            Settings.Set("General", "CustomClientSettings", Paths.ClientSettings);
        }
    }
}
