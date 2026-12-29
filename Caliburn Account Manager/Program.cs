using Caliburn.Browsers;
using System;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

namespace Caliburn
{
    public static class Program
    {
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int RegisterWindowMessage(string name);
        [DllImport("user32.dll")] private static extern bool PostMessage(IntPtr window, int message, IntPtr wParam, IntPtr lParam);

        private const string Title = "Caliburn Account Manager";

        /// <summary>Sent by a second copy so the first one shows itself.</summary>
        public static readonly int ShowMessage = RegisterWindowMessage("CaliburnAccountManager.Show");

        /// <summary>Only one copy runs at a time, wherever it was started from. Tests use another name.</summary>
        public static string Lock = "CaliburnAccountManager";

        public static bool Updated { get; private set; }

        [STAThread]
        public static void Main(string[] arguments)
        {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);

            try { Run(arguments); }
            catch (Exception error)
            {
                Log.Error("The app stopped", error);
                MessageBox.Show(error is Problem ? error.Message : $"The app stopped because of an error.\n\n{error.Message}\n\nDetails are in {Paths.Log}", Title, MessageBoxButtons.OK, MessageBoxIcon.Error);
            }
        }

        private static string Value(string[] arguments, string name)
        {
            int index = Array.IndexOf(arguments, name);
            return index >= 0 && index + 1 < arguments.Length ? arguments[index + 1] : null;
        }

        private static void Run(string[] arguments)
        {
            if (arguments.Length == 4 && arguments[0] == "--replace")
            {
                Updater.Replace(arguments[1], int.Parse(arguments[2]), arguments[3]);
                return;
            }

            Updated = arguments.Contains("--updated");

            if (!File.Exists(Path.Combine(Paths.App, "Web", "index.html")) || Paths.App.StartsWith(Path.GetTempPath(), StringComparison.OrdinalIgnoreCase) && Value(arguments, "--data") == null)
            {
                MessageBox.Show("Extract the whole zip into its own folder first, then start the app from there.", Title, MessageBoxButtons.OK, MessageBoxIcon.Information);
                return;
            }

            Paths.Choose(Value(arguments, "--data"));

            using var single = Only();
            if (single == null) return;

            if (!InOwnFolder() && MessageBox.Show("This folder holds other files too. A folder of its own is recommended, because the app saves its files next to it.\n\nUse this folder anyway?", Title, MessageBoxButtons.YesNo, MessageBoxIcon.Question) != DialogResult.Yes) return;

            Log.Info($"{Title} {Updater.CurrentText}");
            Settings.Load();

            AppDomain.CurrentDomain.UnhandledException += (_, e) => Log.Error("Unhandled", e.ExceptionObject as Exception);
            Application.ThreadException += (_, e) => { Log.Error("Window", e.Exception); Ui.Bad("Something went wrong. Details are in log.txt"); };

            // As early as possible: Roblox may be starting with Windows right now.
            MultiRoblox.Update();

            try
            {
                using var form = new MainForm();
                OnUi.Context = new WindowsFormsSynchronizationContext();
                Application.Run(form);
            }
            finally
            {
                Engine.End();
                Accounts.Finish();
                GameStore.Finish();
                MultiRoblox.Stop();
                MultiRoblox.ReleaseCookies();
                CefFiles.Shutdown();
            }
        }

        /// <summary>Returns nothing when the app is already open. That one comes to the front instead.</summary>
        private static Mutex Only()
        {
            Mutex mutex = null;

            try
            {
                mutex = new Mutex(false, Lock);
                if (mutex.WaitOne(0)) return mutex;

                PostMessage((IntPtr)0xFFFF, ShowMessage, IntPtr.Zero, IntPtr.Zero);

                // It may just be closing, for example after an update.
                if (mutex.WaitOne(Updated ? 20000 : 3000)) return mutex;
            }
            catch (AbandonedMutexException) { return mutex; }
            catch (UnauthorizedAccessException) { PostMessage((IntPtr)0xFFFF, ShowMessage, IntPtr.Zero, IntPtr.Zero); } // runs as administrator

            mutex?.Dispose();
            return null;
        }

        /// <summary>True when the folder only holds the app, or was used before.</summary>
        private static bool InOwnFolder()
        {
            if (!string.Equals(Paths.Data.TrimEnd('\\'), Paths.App.TrimEnd('\\'), StringComparison.OrdinalIgnoreCase)) return true;
            if (File.Exists(Paths.Accounts) || File.Exists(Paths.Settings)) return true;

            string[] known = { ".exe", ".dll", ".config", ".pdb", ".xml", ".txt", ".ini", ".json", ".md", "" };
            return Directory.GetFiles(Paths.App).All(file => known.Contains(Path.GetExtension(file).ToLowerInvariant())) && Directory.GetFiles(Paths.App, "*.exe").Length <= 2;
        }
    }
}
