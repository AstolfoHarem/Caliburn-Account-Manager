using Newtonsoft.Json.Linq;
using System;
using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Threading;
using System.Threading.Tasks;

namespace Caliburn
{
    /// <summary>Checks GitHub for a newer release and replaces the app's files with it. Saved data is never part of a release.</summary>
    public static class Updater
    {
        public const string Project = "https://github.com/AstolfoHarem/Caliburn-Account-Manager";
        private const string Latest = "https://api.github.com/repos/AstolfoHarem/Caliburn-Account-Manager/releases/latest";
        private const string Program = "Caliburn Account Manager.exe";

        private static JObject Release;
        private static JToken Package;

        public static Version Current => Assembly.GetExecutingAssembly().GetName().Version;
        public static string CurrentText => Current.ToString(3);

        /// <summary>The newer version, or null when this is the latest one.</summary>
        public static async Task<object> Check()
        {
            var reply = await Http.Get(Latest);
            if (reply.Status == 404) return null; // nothing released yet
            if (!reply.Ok) throw new Problem("GitHub could not be reached");

            Release = reply.Json as JObject;
            Package = (Release?["assets"] as JArray)?.FirstOrDefault(asset => ((string)asset["name"])?.EndsWith(".zip") == true);

            if (Package == null || !Version.TryParse(((string)Release["tag_name"])?.TrimStart('v'), out var version) || version <= new Version(CurrentText)) return null;

            return new { version = version.ToString(), notes = (string)Release["body"], size = (long?)Package["size"] ?? 0 };
        }

        /// <summary>Downloads the release and starts it. The new version then copies itself over this one.</summary>
        public static async Task Install()
        {
            if (Package == null && await Check() == null) throw new Problem("This is already the latest version");

            string link = (string)Package["browser_download_url"];
            if (link?.StartsWith(Project + "/releases/download/", StringComparison.OrdinalIgnoreCase) != true) throw new Problem("The update has an unexpected address");

            Paths.DeleteFolder(Paths.Update);
            Directory.CreateDirectory(Paths.Update);

            string file = Path.Combine(Paths.Update, "update.zip"), unpacked = Path.Combine(Paths.Update, "files");
            await Http.Download(link, file, new Progress<double>(share => Ui.Push("progress", new { name = "update", done = share, total = 1 })));

            // GitHub lists the checksum of every file.
            if ((string)Package["digest"] is string digest && digest.StartsWith("sha256:") && digest.Substring(7) != Hash(file)) throw new Problem("The download is damaged. Try again");

            await Task.Run(() => ZipFile.ExtractToDirectory(file, unpacked)); // refuses paths that lead outside

            string program = Directory.GetFiles(unpacked, Program, SearchOption.AllDirectories).FirstOrDefault() ?? throw new Problem("The update does not contain the app");
            using var process = Process.GetCurrentProcess();

            Process.Start(new ProcessStartInfo(program, $"--replace \"{Paths.App.TrimEnd('\\')}\" {process.Id} \"{Paths.Data.TrimEnd('\\')}\"") { UseShellExecute = true })?.Dispose();
            Ui.Push("exit", null);
        }

        private static string Hash(string file)
        {
            using var stream = File.OpenRead(file);
            using var sha = SHA256.Create();
            return BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", string.Empty).ToLowerInvariant();
        }

        /// <summary>Runs inside the new version: waits for the old one to close, copies the files and starts it from there.</summary>
        public static void Replace(string target, int process, string data)
        {
            try { Process.GetProcessById(process).WaitForExit(20000); }
            catch (ArgumentException) { } // already closed

            if (!File.Exists(Path.Combine(target, Program))) throw new Problem("The folder to update was not found");

            foreach (string from in Directory.GetFiles(Paths.App, "*", SearchOption.AllDirectories))
            {
                string to = Path.Combine(target, from.Substring(Paths.App.Length));
                Directory.CreateDirectory(Path.GetDirectoryName(to));

                for (int attempt = 0; ; attempt++)
                    try { File.Copy(from, to, true); break; }
                    catch (IOException) when (attempt < 20) { Thread.Sleep(300); }
            }

            Process.Start(new ProcessStartInfo(Path.Combine(target, Program), $"--data \"{data}\" --updated") { UseShellExecute = false, WorkingDirectory = target })?.Dispose();
        }

        /// <summary>Removes the downloaded files after an update.</summary>
        public static void Clean()
        {
            try { Paths.DeleteFolder(Paths.Update); }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException) { Log.Warn($"The update folder could not be removed: {error.Message}"); }
        }
    }
}
