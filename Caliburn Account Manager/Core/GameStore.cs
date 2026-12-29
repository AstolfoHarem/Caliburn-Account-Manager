using Newtonsoft.Json;
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading;

namespace Caliburn
{
    public sealed class StoredSlot
    {
        public string id, name, note;
        public List<string> photos = new List<string>();
    }

    public sealed class StoredGame
    {
        public string id, name, place, note, icon;
        public List<StoredSlot> slots = new List<StoredSlot>();
    }

    /// <summary>What each account owns in each game. Kept apart from the logins, so it can be copied or shared safely.</summary>
    public static class GameStore
    {
        public const int PhotosPerSlot = 6;
        public const int PhotoLimit = 5 * 1024 * 1024;

        private static readonly object Gate = new object();
        private static Dictionary<string, List<StoredGame>> Games = new Dictionary<string, List<StoredGame>>();
        private static Timer SaveTimer;
        private static bool Unreadable;

        private static string FileName => Path.Combine(Paths.Games, "games.json");

        public static void Load()
        {
            Directory.CreateDirectory(Paths.Photos);
            if (!File.Exists(FileName)) return;

            try { Games = JsonConvert.DeserializeObject<Dictionary<string, List<StoredGame>>>(File.ReadAllText(FileName)) ?? Games; }
            catch (JsonException error)
            {
                File.Copy(FileName, FileName + ".bak", true);
                Unreadable = true;
                Log.Error("Game storage could not be read", error);
            }
        }

        public static object View()
        {
            lock (Gate) return JsonConvert.DeserializeObject(JsonConvert.SerializeObject(Games));
        }

        public static bool WasUnreadable => Unreadable;

        /// <summary>Replaces the games of one account.</summary>
        public static void Set(string account, List<StoredGame> games)
        {
            Accounts.Need(account);

            foreach (var game in games)
            {
                if (string.IsNullOrWhiteSpace(game.name)) throw new Problem("Enter a game name");
                game.slots ??= new List<StoredSlot>();

                foreach (var slot in game.slots)
                {
                    slot.photos = (slot.photos ?? new List<string>()).Where(IsPhoto).ToList();
                    if (slot.photos.Count > PhotosPerSlot) throw new Problem($"A slot holds up to {PhotosPerSlot} pictures");
                }
            }

            lock (Gate)
            {
                if (games.Count == 0) Games.Remove(account); else Games[account] = games;
                (SaveTimer ??= new Timer(_ => Save())).Change(300, Timeout.Infinite);
            }
        }

        public static void Save()
        {
            try
            {
                lock (Gate)
                {
                    Paths.WriteSafely(FileName, JsonConvert.SerializeObject(Games, Formatting.Indented));
                    RemoveUnused();
                }
            }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException)
            {
                Log.Error("Game storage could not be saved", error);
                Ui.Bad("The game storage could not be saved");
            }
        }

        public static void Finish()
        {
            if (SaveTimer != null) Save();
        }

        // Pictures

        private static bool IsPhoto(string name) => !string.IsNullOrEmpty(name) && Path.GetFileName(name) == name && File.Exists(Path.Combine(Paths.Photos, name));

        /// <summary>Saves a picture and returns its name.</summary>
        public static string AddPhoto(byte[] data)
        {
            if (data.Length > PhotoLimit) throw new Problem("A picture can be up to 5 MB");

            string type = TypeOf(data) ?? throw new Problem("Use a PNG, JPG, WEBP or GIF picture");
            string name = $"{Guid.NewGuid():N}.{type}";
            Paths.WriteSafely(Path.Combine(Paths.Photos, name), data);
            return name;
        }

        private static string TypeOf(byte[] data)
        {
            bool Starts(int at, params byte[] bytes) => data.Length >= at + bytes.Length && !bytes.Where((value, i) => data[at + i] != value).Any();

            if (Starts(0, 0x89, 0x50, 0x4E, 0x47)) return "png";
            if (Starts(0, 0xFF, 0xD8, 0xFF)) return "jpg";
            if (Starts(0, 0x47, 0x49, 0x46, 0x38)) return "gif";
            return Starts(0, 0x52, 0x49, 0x46, 0x46) && Starts(8, 0x57, 0x45, 0x42, 0x50) ? "webp" : null;
        }

        /// <summary>Removes pictures no slot shows any more. New ones get a day, in case a window is still open.</summary>
        private static void RemoveUnused()
        {
            var used = new HashSet<string>(Games.Values.SelectMany(games => games).SelectMany(game => game.slots).SelectMany(slot => slot.photos), StringComparer.OrdinalIgnoreCase);

            foreach (var file in new DirectoryInfo(Paths.Photos).GetFiles())
                if (!used.Contains(file.Name) && (DateTime.UtcNow - file.CreationTimeUtc).TotalDays > 1)
                    file.Delete();
        }
    }
}
