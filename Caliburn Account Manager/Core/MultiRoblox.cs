using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;

namespace Caliburn
{
    /// <summary>
    /// Lets several Roblox windows run at once by holding the lock Roblox uses to stop that.
    /// One thread keeps the lock for as long as the app runs. When something else has it, the thread tries again every second.
    /// </summary>
    public static class MultiRoblox
    {
        /// <summary>The name Roblox uses. Tests use another one.</summary>
        public static string Lock = "ROBLOX_singletonMutex";

        /// <summary>The original account manager holds the same lock.</summary>
        public static string OldManager = "Roblox Account Manager";

        private static readonly object Gate = new object();
        private static Thread Keeper;
        private static Mutex Mine; // only touched by the keeper
        private static int Asked, Answered;
        private static bool Ended;
        private static FileStream Cookies;
        private static DateTime NextCookies, NextWarning;

        public static bool Wanted => Settings.On("General", "EnableMultiRbx");
        public static bool Active { get; private set; }

        /// <summary>What has the lock instead: roblox, manager, other, or nothing.</summary>
        public static string Blocker { get; private set; } = string.Empty;

        /// <summary>The old manager keeps it on for everyone while it is open.</summary>
        public static bool Works => Active || Blocker == "manager";

        public static object View() => new { active = Active, blocker = Blocker };

        /// <summary>Follows the setting right away. Returns false when several windows can't be used.</summary>
        public static bool Update()
        {
            lock (Gate)
            {
                // A lock belongs to the thread that took it, so it can't be taken from here.
                if (Keeper == null)
                {
                    Ended = false;
                    Keeper = new Thread(Keep) { IsBackground = true, Name = "Multi Roblox" };
                    Keeper.Start();
                }

                int mine = ++Asked;
                Monitor.PulseAll(Gate);
                while (Answered < mine) Monitor.Wait(Gate);
            }

            return Works || !Wanted;
        }

        public static void Stop()
        {
            Thread keeper;
            lock (Gate) { keeper = Keeper; Ended = true; Monitor.PulseAll(Gate); }
            keeper?.Join(3000);
            lock (Gate) Keeper = null;
        }

        private static void Keep()
        {
            while (true)
            {
                int asked;
                bool ended;
                lock (Gate) { asked = Asked; ended = Ended; }

                bool wanted = !ended && Wanted;
                string blocker = string.Empty;

                try
                {
                    if (Mine != null && (!wanted || !Held(Mine)))
                    {
                        if (wanted) Log.Warn("Multi Roblox lost its lock, taking it again");
                        LetGo();
                    }

                    if (wanted && Mine == null)
                    {
                        Mine = Take();
                        if (Mine == null && CloseTray()) Mine = Take();
                        if (Mine == null) blocker = FindBlocker();
                    }

                    if (!ended) HoldCookies();
                }
                catch (Exception error) { Log.Error("Multi Roblox", error); if (wanted && Mine == null) blocker = "other"; }

                bool changed = Active != (Mine != null) || Blocker != blocker, waited = Blocker.Length > 0;

                lock (Gate)
                {
                    Active = Mine != null;
                    Blocker = blocker;
                    Answered = asked;
                    Monitor.PulseAll(Gate);
                }

                if (changed && !ended)
                {
                    Log.Info(Active ? "Multi Roblox is on" : blocker.Length > 0 ? $"Multi Roblox is waiting: {blocker}" : "Multi Roblox is off");
                    Ui.Push("multi", View());
                    if (Active && waited) Ui.Good("Multi Roblox is on");
                }

                if (ended) return;
                lock (Gate) if (Asked == asked && !Ended) Monitor.Wait(Gate, 1000);
            }
        }

        private static Mutex Take()
        {
            Mutex mutex = null;

            try
            {
                mutex = new Mutex(true, Lock, out bool mine);

                // It can exist without belonging to anyone, or belong to a program that crashed.
                if (!mine)
                    try { mine = mutex.WaitOne(0); }
                    catch (AbandonedMutexException) { mine = true; }

                if (mine) return mutex;
            }
            catch (Exception error) when (error is UnauthorizedAccessException || error is WaitHandleCannotBeOpenedException || error is IOException) { }

            mutex?.Dispose();
            return null;
        }

        /// <summary>False when another tool closed the lock behind our back.</summary>
        private static bool Held(Mutex mutex)
        {
            try
            {
                if (!mutex.WaitOne(0)) return false;
                mutex.ReleaseMutex();
                return true;
            }
            catch (Exception) { return false; }
        }

        private static void LetGo()
        {
            try { Mine.ReleaseMutex(); } catch (Exception) { }
            try { Mine.Dispose(); } catch (Exception) { }
            Mine = null;
        }

        private static string FindBlocker()
        {
            var managers = Process.GetProcessesByName(OldManager);
            foreach (var manager in managers) manager.Dispose();
            return managers.Length > 0 ? "manager" : Players.Every().Count > 0 ? "roblox" : "other";
        }

        /// <summary>
        /// Roblox starts with Windows and stays in the tray after its window is closed. There it has the lock without playing anything.
        /// Returns true when something was closed.
        /// </summary>
        public static bool CloseTray()
        {
            if (!Settings.On("General", "CloseTrayRoblox")) return false;

            var idle = Players.Every().Where(player => player.Idle).ToList();

            foreach (var player in idle)
            {
                Players.Kill(player, "it was only in the tray");
                try { player.Process.WaitForExit(2000); } catch (Exception) { }
            }

            return idle.Count > 0;
        }

        /// <summary>Before an account starts: nothing in the tray that could catch the start, and the lock in place.</summary>
        public static async Task Prepare()
        {
            if (!Wanted) return;
            if (await Task.Run(() => { CloseTray(); return Update(); })) return;

            if (Players.All().Count == 0 && Blocker == "roblox" || DateTime.Now < NextWarning) return;
            NextWarning = DateTime.Now.AddMinutes(1);
            Ui.Warn(Reason, "Multi Roblox is not on");
        }

        public static string Reason => Blocker == "roblox" ? "It turns on when Roblox is closed" : "Another program is blocking it";

        /// <summary>Roblox error 773 comes from several windows sharing one cookie file. Holding it open keeps them from doing so.</summary>
        private static void HoldCookies()
        {
            if (Cookies != null || DateTime.Now < NextCookies) return;
            bool first = NextCookies == default;
            NextCookies = DateTime.Now.AddSeconds(5);

            string file = Path.Combine(Paths.RobloxData, "LocalStorage", "RobloxCookies.dat");
            if (!File.Exists(file) || File.Exists(Paths.No773Fix)) { if (first) Log.Info("The 773 fix is off"); return; }

            try { Cookies = new FileStream(file, FileMode.Open, FileAccess.ReadWrite, FileShare.None); Log.Info("The 773 fix is on"); }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException) { if (first) Log.Info("The 773 fix waits, the file is in use"); }
        }

        public static void ReleaseCookies() { Cookies?.Dispose(); Cookies = null; NextCookies = default; }
    }
}
