using System;
using System.IO;

namespace Caliburn
{
    /// <summary>Everything the app saves sits in one folder: next to the exe, or in %LOCALAPPDATA% when that is read-only.</summary>
    public static class Paths
    {
        public static readonly string App = AppDomain.CurrentDomain.BaseDirectory;
        public static string Data { get; private set; } = App;

        public static string Accounts => In("AccountData.json");
        public static string Settings => In("RAMSettings.ini");
        public static string Theme => In("RAMTheme.ini");
        public static string Recent => In("RecentGames.json");
        public static string Favorites => In("FavoriteGames.json");
        public static string BrowserConfig => In("BrowserConfig.json");
        public static string Proxies => In("proxies.txt");
        public static string Extension => In("extension");
        public static string ClientSettings => In("CustomClientAppSettings.json");
        public static string NoEncryption => In("NoEncryption.IUnderstandTheRisks.iautamor");
        public static string No773Fix => In("no773fix.txt");
        public static string Log => In("log.txt");
        public static string Dumps => In("AccountDumps");
        public static string Games => In("GameData");
        public static string Photos => Path.Combine(Games, "Photos");
        public static string Browsers => In("Browsers");
        public static string WebView => In("WebView");
        public static string Update => In("Update");

        /// <summary>Where Roblox keeps its logs and versions. Tests use another folder.</summary>
        public static string RobloxData { get; set; } = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Roblox");

        public static string In(string name) => Path.Combine(Data, name);

        public static void Choose(string folder)
        {
            if (!string.IsNullOrEmpty(folder))
                Data = Path.GetFullPath(folder);
            else if (!CanWrite(App))
                Data = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Caliburn Account Manager");

            Directory.CreateDirectory(Data);
        }

        private static bool CanWrite(string folder)
        {
            string probe = Path.Combine(folder, $".{Guid.NewGuid():N}");

            try
            {
                using (File.Create(probe, 1, FileOptions.DeleteOnClose)) { }
                return true;
            }
            catch { return false; }
        }

        /// <summary>Writes to a temporary file first, so a crash never leaves half a file behind.</summary>
        public static void WriteSafely(string file, byte[] data)
        {
            string temporary = file + ".tmp";

            using (var stream = new FileStream(temporary, FileMode.Create, FileAccess.Write, FileShare.None))
            {
                stream.Write(data, 0, data.Length);
                stream.Flush(true);
            }

            if (File.Exists(file))
                File.Replace(temporary, file, null);
            else
                File.Move(temporary, file);
        }

        public static void WriteSafely(string file, string text) => WriteSafely(file, new System.Text.UTF8Encoding(false).GetBytes(text));

        public static void DeleteFolder(string folder)
        {
            if (!Directory.Exists(folder)) return;

            foreach (string file in Directory.GetFiles(folder, "*", SearchOption.AllDirectories))
                File.SetAttributes(file, FileAttributes.Normal);

            Directory.Delete(folder, true);
        }
    }
}
