using System.Text.RegularExpressions;

namespace Caliburn
{
    public static class Secrets
    {
        private const string Warning = @"_\|WARNING:-DO-NOT-SHARE-THIS\.--Sharing-this-will-allow-someone-to-log-in-as-you-and-to-steal-your-ROBUX-and-items\.\|";

        private static readonly Regex Cookies = new Regex(Warning + @"[\w\-\.]+", RegexOptions.Compiled);
        private static readonly Regex Hidden = new Regex($@"({Warning})?[\w\-\.]*[A-F0-9]{{200,}}[\w\-\.]*|(?<=gameinfo:)[^\s+]+|(?<=accessCode(=|%3D|%3d))[\w\-]+", RegexOptions.Compiled);

        /// <summary>Every Roblox cookie inside a text.</summary>
        public static MatchCollection Find(string text) => Cookies.Matches(text ?? string.Empty);

        /// <summary>The same text without cookies, tickets and access codes.</summary>
        public static string Hide(string text) => string.IsNullOrEmpty(text) ? text : Hidden.Replace(Cookies.Replace(text, "[hidden]"), "[hidden]");
    }
}
