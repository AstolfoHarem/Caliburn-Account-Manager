using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;

namespace Caliburn
{
    /// <summary>RAMSettings.ini, with the same names the original account manager used.</summary>
    public static class Settings
    {
        private static readonly object Gate = new object();
        private const string Empty = "\"\""; // the file drops empty values, which would bring the default back
        private static IniFile Ini;

        public static event Action<string, string> Changed;

        private static readonly Dictionary<string, Dictionary<string, string>> Defaults = new Dictionary<string, Dictionary<string, string>>
        {
            ["General"] = new Dictionary<string, string>
            {
                ["CheckForUpdates"] = "true",
                ["AccountJoinDelay"] = "8",
                ["AsyncJoin"] = "false",
                ["EnableMultiRbx"] = "true",
                ["HideRbxAlert"] = "false",
                ["CloseTrayRoblox"] = "true",
                ["DisableAgingAlert"] = "false",
                ["DisableImages"] = "false",
                ["HideUsernames"] = "false",
                ["SavePasswords"] = "true",
                ["ServerRegionFormat"] = "<city>, <countryCode>",
                ["MaxRecentGames"] = "8",
                ["ShuffleJobId"] = "false",
                ["ShuffleChoosesLowestServer"] = "false",
                ["ShufflePageCount"] = "5",
                ["IPApiLink"] = "http://ip-api.com/json/<ip>",
                ["WindowScale"] = "1.0",
                ["ScaleFonts"] = "true",
                ["AutoCookieRefresh"] = "true",
                ["AutoCloseLastProcess"] = "true",
                ["ShowPresence"] = "true",
                ["PresenceUpdateRate"] = "5",
                ["CheckSessions"] = "true",
                ["ConfirmBatch"] = "true",
                ["UnlockFPS"] = "false",
                ["MaxFPSValue"] = "120",
                ["CustomClientSettings"] = "",
                ["SavedPlaceId"] = "5315046213",
                ["SavedJobId"] = "",
                ["SavedFollowUser"] = "",
                ["IsTeleport"] = "false",
                ["UseOldJoin"] = "false",
                ["Browser"] = "",
                ["Stealth"] = "true",
                ["UseProxies"] = "false",
                ["ProxyTimeout"] = "3000",
                ["ProxyTestLimit"] = "10",
                ["NopechaKey"] = "",
                ["NopechaAutoSolve"] = "false",
                ["ShowGroups"] = "true",
                ["Sort"] = "manual"
            },
            ["Interface"] = new Dictionary<string, string>
            {
                ["Theme"] = "sakura",
                ["Sounds"] = "50",
                ["Animations"] = "true",
                ["LoadingScreen"] = "true",
                ["AlwaysOnTop"] = "false",
                ["Bounds"] = "",
                ["PillPosition"] = "",
                ["MinimizeAfterLaunch"] = "false",
                ["ServerView"] = "list"
            },
            ["Developer"] = new Dictionary<string, string>
            {
                ["DevMode"] = "false"
            },
            ["AccountControl"] = new Dictionary<string, string>
            {
                ["StartOnLaunch"] = "false",
                ["AutoMinimize"] = "false",
                ["AutoCloseExcess"] = "false",
                ["MaximumInstances"] = "0",
                ["AutoRelaunch"] = "false",
                ["RelaunchDelay"] = "60",
                ["RelaunchPlaceId"] = "",
                ["RelaunchJobId"] = "",
                ["SyncSource"] = "",
                ["SyncTargets"] = "",
                ["PersistenceFollow"] = "false"
            },
            ["Watcher"] = new Dictionary<string, string>
            {
                ["Enabled"] = "false",
                ["ScanInterval"] = "6",
                ["ReadInterval"] = "250",
                ["ExitOnBeta"] = "false",
                ["ExitIfNoConnection"] = "false",
                ["NoConnectionTimeout"] = "60",
                ["VerifyDataModel"] = "true",
                ["IgnoreExistingProcesses"] = "true",
                ["CloseRbxMemory"] = "false",
                ["MemoryLowValue"] = "200",
                ["CloseRbxWindowTitle"] = "false",
                ["ExpectedWindowTitle"] = "Roblox",
                ["SaveWindowPositions"] = "false"
            },
            ["Prompts"] = new Dictionary<string, string>()
        };

        public static void Load()
        {
            lock (Gate)
            {
                Ini = File.Exists(Paths.Settings) ? new IniFile(Paths.Settings) : new IniFile();

                // Old switch for the browser choice.
                var general = Ini.Section("General");
                if (!general.Exists("Browser") && general.Get("UseCefSharpBrowser") == "true")
                    general.Set("Browser", "cefsharp");

                // The original wrote "false" on its first start, whether anyone chose that or not.
                if (!general.Exists("SettingsFrom"))
                {
                    general.Set("SettingsFrom", "4");
                    general.Set("EnableMultiRbx", "true");
                }
            }
        }

        public static string Get(string section, string name)
        {
            lock (Gate)
            {
                string value = Ini?.Section(section).Get(name);
                if (value != null) return value == Empty ? string.Empty : value;
            }

            return Defaults.TryGetValue(section, out var names) && names.TryGetValue(name, out string fallback) ? fallback : string.Empty;
        }

        public static bool On(string section, string name) => string.Equals(Get(section, name), "true", StringComparison.OrdinalIgnoreCase);

        public static double Number(string section, string name, double minimum, double maximum)
        {
            if (!double.TryParse(Get(section, name), NumberStyles.Float, CultureInfo.InvariantCulture, out double value))
                double.TryParse(Defaults[section][name], NumberStyles.Float, CultureInfo.InvariantCulture, out value);

            return Math.Min(Math.Max(value, minimum), maximum);
        }

        public static void Set(string section, string name, string value)
        {
            value = (value ?? string.Empty).Replace("\r", " ").Replace("\n", " ");

            lock (Gate)
            {
                if (Ini == null || Get(section, name) == value) return;

                Ini.Section(section).Set(name, value.Trim().Length == 0 ? Empty : value);
                Ini.Save(Paths.Settings);
            }

            Changed?.Invoke(section, name);
        }

        /// <summary>Only names listed above can be changed from the window.</summary>
        public static bool Known(string section, string name) => section != "Prompts" && Defaults.TryGetValue(section, out var names) && names.ContainsKey(name);

        public static bool Has(string section, string name)
        {
            lock (Gate) return Ini.Section(section).Exists(name);
        }

        public static void Clear(string section)
        {
            lock (Gate)
            {
                foreach (string name in Ini.Section(section).Properties.Select(property => property.Name).ToArray())
                    Ini.Section(section).RemoveProperty(name);

                Ini.Save(Paths.Settings);
            }
        }

        public static Dictionary<string, Dictionary<string, string>> All() =>
            Defaults.Where(section => section.Key != "Prompts").ToDictionary(section => section.Key, section => section.Value.Keys.ToDictionary(name => name, name => Get(section.Key, name)));
    }
}
