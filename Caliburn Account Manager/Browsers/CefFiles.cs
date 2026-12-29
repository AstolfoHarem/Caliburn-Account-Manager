using System;
using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Threading;
using System.Threading.Tasks;

namespace Caliburn.Browsers
{
    /// <summary>
    /// Downloads CefSharp from nuget.org when someone picks it, and loads it from its own folder.
    /// Nothing here may mention a CefSharp type, since the files might not be there.
    /// </summary>
    internal static class CefFiles
    {
        private const string Version = "158.0.70";

        private static readonly (string Name, string Version, string Hash, string[] Folders)[] Packages =
        {
            ("cefsharp.common", Version, "8234f6c4db7aa7f2195afbc5f889d43ab19e227276380b33c66f238d7adf88b3", new[] { "lib/net462/", "CefSharp/x64/" }),
            ("cefsharp.winforms", Version, "310466395767fbeca7b8f7d3b7e51e4bdc2aaae1279244aefaec49be73e40121", new[] { "lib/net462/" }),
            ("chromiumembeddedframework.runtime.win-x64", "158.0.7", "49fa6a4aab2520876c5c6de5b87b5af7f5e1eb0cc43b3cf75210a5491488e212", new[] { "CEF/win-x64/", "runtimes/win-x64/native/" })
        };

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] private static extern bool SetDllDirectory(string folder);

        public static string Folder => Path.Combine(Paths.Browsers, "CefSharp");

        public static bool Ready => File.Exists(Path.Combine(Folder, "libcef.dll")) && File.Exists(Path.Combine(Folder, "CefSharp.Core.Runtime.dll"))
            && FileVersionInfo.GetVersionInfo(Path.Combine(Folder, "CefSharp.Core.Runtime.dll")).FileVersion?.StartsWith(Version) == true;

        private static string Link((string Name, string Version, string Hash, string[] Folders) package) => $"https://api.nuget.org/v3-flatcontainer/{package.Name}/{package.Version}/{package.Name}.{package.Version}.nupkg";

        public static async Task Download(IProgress<double> progress, CancellationToken stop)
        {
            string unpacked = Folder + ".new", file = Path.Combine(Paths.Browsers, "cefsharp.zip");
            Directory.CreateDirectory(Paths.Browsers);

            try
            {
                Paths.DeleteFolder(unpacked);

                // The last package is nearly the whole download.
                for (int i = 0; i < Packages.Length; i++)
                {
                    double from = i * 0.02, size = i == Packages.Length - 1 ? 1 - from : 0.02;
                    await Http.Download(Link(Packages[i]), file, new Step(share => progress.Report((from + share * size) * 0.98)), stop);
                    await Task.Run(() => Unpack(file, Packages[i].Hash, Packages[i].Folders, unpacked), stop);
                }

                Delete();
                Directory.Move(unpacked, Folder);
            }
            finally
            {
                File.Delete(file);
                Paths.DeleteFolder(unpacked);
            }

            if (!Ready) throw new FileNotFoundException("The CefSharp files are incomplete");
            await NeedRuntime();
        }

        private sealed class Step : IProgress<double>
        {
            private readonly Action<double> Do;
            public Step(Action<double> action) => Do = action;
            public void Report(double value) => Do(value);
        }

        private static void Unpack(string file, string hash, string[] folders, string target)
        {
            using (var stream = File.OpenRead(file))
            using (var sha = SHA256.Create())
                if (BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", string.Empty).ToLowerInvariant() != hash)
                    throw new InvalidDataException("The download is not the expected file");

            using var zip = ZipFile.OpenRead(file);

            foreach (var entry in zip.Entries)
            {
                string folder = folders.FirstOrDefault(name => entry.FullName.StartsWith(name, StringComparison.OrdinalIgnoreCase));
                if (folder == null || entry.Name.Length == 0 || entry.Name.EndsWith(".pdb") || entry.Name.EndsWith(".xml")) continue;

                string path = Path.GetFullPath(Path.Combine(target, entry.FullName.Substring(folder.Length)));
                if (!path.StartsWith(Path.GetFullPath(target) + Path.DirectorySeparatorChar)) throw new InvalidDataException("The download is not the expected file");

                Directory.CreateDirectory(Path.GetDirectoryName(path));
                entry.ExtractToFile(path, true);
            }
        }

        /// <summary>CefSharp needs the Visual C++ runtime. Most PCs have it; the others are asked before it is installed.</summary>
        private static async Task NeedRuntime()
        {
            string system = Environment.GetFolderPath(Environment.SpecialFolder.System);
            if (new[] { "vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll" }.All(name => File.Exists(Path.Combine(system, name)))) return;

            if (!await Ui.Ask("Visual C++ runtime", "CefSharp needs the Microsoft Visual C++ runtime. Download it from Microsoft and install it?", "Install", "Not now", remember: false, icon: "save")) return;

            string file = Path.Combine(Path.GetTempPath(), "vc_redist.x64.exe");
            await Http.Download("https://aka.ms/vs/17/release/vc_redist.x64.exe", file);

            using var install = Process.Start(new ProcessStartInfo(file, "/install /passive /norestart") { UseShellExecute = true });
            await Task.Run(() => install.WaitForExit());
        }

        public static void Delete()
        {
            try { Paths.DeleteFolder(Folder); }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException) { throw new Problem("CefSharp is in use. Restart the app and try again"); }
        }

        public static object Manual() => new { name = "CefSharp", link = Link(Packages[2]), more = new[] { Link(Packages[0]), Link(Packages[1]) }, inside = "CEF/win-x64", folder = Folder };

        private static bool Loaded;

        public static BrowserSession CreateSession()
        {
            if (!Loaded)
            {
                SetDllDirectory(Folder);
                AppDomain.CurrentDomain.AssemblyResolve += (_, wanted) =>
                {
                    string file = Path.Combine(Folder, new AssemblyName(wanted.Name).Name + ".dll");
                    return Path.GetFileName(file).StartsWith("CefSharp") && File.Exists(file) ? Assembly.LoadFrom(file) : null;
                };
                Loaded = true;
            }

            return New();
        }

        [MethodImpl(MethodImplOptions.NoInlining)] private static BrowserSession New() => new CefSession();

        public static void Shutdown() { if (Loaded) End(); }

        [MethodImpl(MethodImplOptions.NoInlining)] private static void End() => CefSession.Shutdown();
    }
}
