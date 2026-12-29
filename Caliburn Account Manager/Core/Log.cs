using System;
using System.IO;

namespace Caliburn
{
    /// <summary>Small rolling log file. Never pass cookies, tickets or passwords to it.</summary>
    public static class Log
    {
        private const long MaxSize = 2 * 1024 * 1024;
        private static readonly object Gate = new object();

        public static void Info(string text) => Write("INFO", text);
        public static void Warn(string text) => Write("WARN", text);
        public static void Error(string text) => Write("ERROR", text);
        public static void Error(string text, Exception error) => Write("ERROR", $"{text}: {error}");

        private static void Write(string level, string text)
        {
            lock (Gate)
                try
                {
                    var file = new FileInfo(Paths.Log);

                    if (file.Exists && file.Length > MaxSize)
                    {
                        File.Delete(Paths.Log + ".1");
                        File.Move(Paths.Log, Paths.Log + ".1");
                    }

                    File.AppendAllText(Paths.Log, $"{DateTime.Now:yyyy-MM-dd HH:mm:ss.fff} [{level}] {Secrets.Hide(text)}{Environment.NewLine}");
                }
                catch (IOException) { }
                catch (UnauthorizedAccessException) { }
        }
    }
}
