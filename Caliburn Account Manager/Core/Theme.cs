using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;

namespace Caliburn
{
    /// <summary>RAMTheme.ini: own colours per part of the window. Themes made for the original manager still load.</summary>
    public static class Theme
    {
        private const string Section = "Roblox Account Manager";

        private static readonly Dictionary<string, string> Defaults = new Dictionary<string, string>
        {
            ["AccountsBG"] = "#1E141F",
            ["AccountsFG"] = "#FFF8FB",
            ["ButtonsBG"] = "#2B202C",
            ["ButtonsFG"] = "#FFF8FB",
            ["ButtonsBC"] = "#FF95B9",
            ["ButtonStyle"] = "Flat",
            ["FormsBG"] = "#120C14",
            ["FormsFG"] = "#FFF8FB",
            ["DarkTopBar"] = "False",
            ["ShowHeaders"] = "True",
            ["TextBoxesBG"] = "#110C15",
            ["TextBoxesFG"] = "#FFFFFF",
            ["TextBoxesBC"] = "#4A3341",
            ["LabelsBC"] = "#211721",
            ["LabelsFC"] = "#CEBECD",
            ["LabelsTransparent"] = "True",
            ["LightImages"] = "True"
        };

        private static IniSection Find(IniFile file) => file.Sections.FirstOrDefault(section => section.Exists("AccountsBG") || section.Exists("FormsBG")) ?? file.Section(Section);

        public static Dictionary<string, string> Load(string from = null)
        {
            string path = from ?? Paths.Theme;
            var values = new Dictionary<string, string>(Defaults);
            if (!File.Exists(path)) return values;

            var saved = Find(new IniFile(path));
            foreach (string name in Defaults.Keys)
                if (saved.Get(name) is string value && Valid(name, value)) values[name] = value;

            return values;
        }

        private static bool Valid(string name, string value)
        {
            if (Defaults[name].StartsWith("#")) return Regex.IsMatch(value, "^#[0-9A-Fa-f]{6}$");
            if (name == "ButtonStyle") return new[] { "Flat", "Popup", "Standard", "System" }.Contains(value);
            return bool.TryParse(value, out _);
        }

        public static void Save(IDictionary<string, string> values)
        {
            var file = File.Exists(Paths.Theme) ? new IniFile(Paths.Theme) : new IniFile();
            var section = Find(file);

            foreach (var entry in values)
                if (Defaults.ContainsKey(entry.Key) && Valid(entry.Key, entry.Value)) section.Set(entry.Key, entry.Value);

            file.Save(Paths.Theme);
        }

        public static Dictionary<string, string> Reset()
        {
            File.Delete(Paths.Theme);
            return Load();
        }
    }
}
