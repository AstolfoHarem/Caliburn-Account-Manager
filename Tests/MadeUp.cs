using Newtonsoft.Json;
using System;
using System.Collections.Generic;
using System.Linq;

namespace Caliburn.Tests
{
    /// <summary>Accounts for trying out the window. None of them exist.</summary>
    public static class MadeUp
    {
        private static readonly (string Name, string Alias, string Group, string Description, int Days)[] List =
        {
            ("PretendMain", "Main", "1 Mains", "Used for trading", 0),
            ("PretendSecond", "", "1 Mains", "", 1),
            ("PretendFarmA", "Farm A", "2 Farming", "Rolls at night", 0),
            ("PretendFarmB", "Farm B", "2 Farming", "", 2),
            ("PretendFarmC", "Farm C", "2 Farming", "", 5),
            ("PretendStorage", "Storage", "3 Storage", "Extra items", 34),
            ("PretendOld", "", "3 Storage", "", 25),
            ("PretendSignedOut", "", "Default", "Needs a new login", 60)
        };

        public static void People(FakeRoblox roblox)
        {
            for (int i = 0; i < List.Length; i++) roblox.Add(9000000001 + i, List[i].Name);

            roblox.People[0].Presence = 2;
            roblox.People[0].Place = 1818;
            roblox.People[0].Job = FakeRoblox.Server(7);
            roblox.People[1].Presence = 1;
            roblox.People[3].Presence = 3;
        }

        public static string Accounts(FakeRoblox roblox) => JsonConvert.SerializeObject(List.Select((account, i) => new Account
        {
            UserID = roblox.People[i].Id,
            Username = account.Name,
            SecurityToken = account.Name == "PretendSignedOut" ? FakeRoblox.Warning + new string('A', 600) : roblox.People[i].Cookie,
            Alias = account.Alias,
            Group = account.Group,
            Description = account.Description,
            Password = i % 2 == 0 ? "Password1" : string.Empty,
            LastUse = DateTime.Now.AddDays(-account.Days),
            LastAttemptedRefresh = DateTime.Now,
            Fields = new Dictionary<string, string>()
        }));
    }
}
