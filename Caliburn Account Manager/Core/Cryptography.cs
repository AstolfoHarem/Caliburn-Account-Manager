using Sodium;
using System;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;

namespace Caliburn
{
    /// <summary>
    /// How AccountData.json is protected: by Windows for this user, or by a password.
    /// Files of other managers can be read too. They are saved in the own format from then on.
    /// </summary>
    internal static class Cryptography
    {
        private static readonly byte[] Header = Encoding.ASCII.GetBytes("Caliburn Account Manager | GiselleGewelle | AstolfoRiderOfBlack.");
        private static readonly byte[] Entropy = Encoding.ASCII.GetBytes("CALIBURN ACCOUNT MANAGER | :) | GISELLE GEWELLE | ASTOLFO RIDER OF BLACK");

        // Other managers. Their header is as long as the own one. Only for reading.
        private static readonly byte[] OtherHeader = Encoding.ASCII.GetBytes("Roblox Account Manager created by ");
        private static readonly byte[] OtherEntropy = Encoding.ASCII.GetBytes("ROBLOX ACCOUNT MANAGER | :) | BROUGHT TO YOU BUY ").Concat(new byte[] { 105, 99, 51, 119, 48, 108, 102 }).ToArray();

        public static bool HasPassword(byte[] data) => data.Length > Header.Length && (Starts(data, Header) || Starts(data, OtherHeader));

        private static bool Starts(byte[] data, byte[] with) => data.Take(with.Length).SequenceEqual(with);

        public static byte[] Hash(string password) => CryptoHash.Hash(password);

        public static byte[] Lock(string text, byte[] hash)
        {
            byte[] salt = PasswordHash.ArgonGenerateSalt(), nonce = SecretBox.GenerateNonce();
            byte[] body = SecretBox.Create(Encoding.UTF8.GetBytes(text), nonce, Key(hash, salt));

            return Header.Concat(salt).Concat(nonce).Concat(body).ToArray();
        }

        public static string Unlock(byte[] data, byte[] hash)
        {
            using var reader = new BinaryReader(new MemoryStream(data));
            reader.ReadBytes(Header.Length);

            byte[] salt = reader.ReadBytes(16), nonce = reader.ReadBytes(24), body = reader.ReadBytes(data.Length);
            return Encoding.UTF8.GetString(SecretBox.Open(body, nonce, Key(hash, salt)));
        }

        private static byte[] Key(byte[] hash, byte[] salt) => PasswordHash.ArgonHashBinary(hash, salt, PasswordHash.StrengthArgon.Moderate, 32);

        public static byte[] Protect(string text) => ProtectedData.Protect(Encoding.UTF8.GetBytes(text), Entropy, DataProtectionScope.CurrentUser);

        /// <summary>Text saved by Windows protection, or a plain file.</summary>
        public static string Read(byte[] data)
        {
            try { return Encoding.UTF8.GetString(ProtectedData.Unprotect(data, Entropy, DataProtectionScope.CurrentUser)); }
            catch (CryptographicException) { }

            try { return Encoding.UTF8.GetString(ProtectedData.Unprotect(data, OtherEntropy, DataProtectionScope.CurrentUser)); }
            catch (CryptographicException)
            {
                string text = Encoding.UTF8.GetString(data).TrimStart('\uFEFF', ' ', '\r', '\n', '\t');
                if (text.StartsWith("[")) return text;
                throw;
            }
        }

        public static byte[] Hide(byte[] secret) => ProtectedData.Protect(secret, null, DataProtectionScope.CurrentUser);
        public static byte[] Show(byte[] secret) => ProtectedData.Unprotect(secret, null, DataProtectionScope.CurrentUser);
    }
}
