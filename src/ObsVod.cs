using System;
using System.Diagnostics;
using System.IO;
using System.Text;

namespace VantixDelay
{
    /// <summary>
    /// OBS can send a second sound track that Twitch uses only for the VOD, but hides the option for custom servers
    /// unless its own settings file says otherwise. This turns that one line on, at the user's request.
    /// </summary>
    static class ObsVod
    {
        const string Key = "EnableCustomServerVodTrack";

        /// <summary>OBS 31 and later read user.ini, OBS 30 reads global.ini. Null when OBS has never run here.</summary>
        static string FilePath
        {
            get
            {
                string dir = Rename.Env("OBS");
                if (string.IsNullOrEmpty(dir)) dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "obs-studio");
                foreach (string n in new[] { "user.ini", "global.ini" })
                    if (File.Exists(Path.Combine(dir, n))) return Path.Combine(dir, n);
                return null;
            }
        }

        public static bool Found { get { return FilePath != null; } }

        public static bool Enabled
        {
            get
            {
                try
                {
                    string f = FilePath;
                    return f != null && Edit(File.ReadAllText(f)) == null;
                }
                catch (IOException) { return false; }
                catch (UnauthorizedAccessException) { return false; }
            }
        }

        /// <summary>Throws ArgumentException with a reason when it cannot be done.</summary>
        public static void Enable()
        {
            string f = FilePath;
            if (f == null) throw new ArgumentException("OBS settings were not found. Start OBS once first.");
            byte[] raw = File.ReadAllBytes(f);
            bool bom = raw.Length > 2 && raw[0] == 0xEF && raw[1] == 0xBB && raw[2] == 0xBF;
            var utf8 = new UTF8Encoding(bom, true);
            string text;
            try { text = utf8.GetString(raw, bom ? 3 : 0, raw.Length - (bom ? 3 : 0)); }
            catch (DecoderFallbackException) { throw new ArgumentException("The OBS settings file could not be read."); }
            string edited = Edit(text);
            if (edited == null) return;
            // OBS writes its settings when it closes and would undo this.
            if (string.IsNullOrEmpty(Rename.Env("OBS")) && Process.GetProcessesByName("obs64").Length > 0) throw new ArgumentException("Close OBS first, then try again.");
            string tmp = f + ".vantixdelay-new";
            File.WriteAllText(tmp, edited, utf8);
            File.Replace(tmp, f, f + ".vantixdelay-backup");
        }

        /// <summary>The settings with the option on, or null when it already is.</summary>
        static string Edit(string text)
        {
            string nl = text.Contains("\r\n") || !text.Contains("\n") ? "\r\n" : "\n";
            string[] l = text.Replace("\r\n", "\n").Split('\n');
            int general = -1;
            bool inside = false;
            for (int i = 0; i < l.Length; i++)
            {
                string s = l[i].Trim();
                if (s.StartsWith("[", StringComparison.Ordinal)) { inside = s == "[General]"; if (inside && general < 0) general = i; continue; }
                int eq = s.IndexOf('=');
                if (!inside || eq < 0 || s.Substring(0, eq).Trim() != Key) continue;
                if (s.Substring(eq + 1).Trim() == "true") return null;
                l[i] = Key + "=true";
                return string.Join(nl, l);
            }
            if (general < 0) return "[General]" + nl + Key + "=true" + nl + nl + string.Join(nl, l);
            l[general] += nl + Key + "=true";
            return string.Join(nl, l);
        }
    }
}
