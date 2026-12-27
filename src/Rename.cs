using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Reflection;

namespace VantixDelay
{
    /// <summary>
    /// The app was called LightDelay until 1.2.3. Copies from then keep their folders, and the old file names stay as
    /// working copies, so saved settings, Stream Deck buttons and shortcuts do not break.
    /// </summary>
    static class Rename
    {
        static readonly string[] Now = { "VantixDelay.exe", "vdelay.exe" }, Before = { "LightDelay.exe", "ldelay.exe" };

        static string Dir { get { return Path.GetDirectoryName(Assembly.GetExecutingAssembly().Location); } }

        /// <summary>The window's program file, under its current name when that exists.</summary>
        public static string Exe
        {
            get
            {
                string e = Path.Combine(Dir, Now[0]);
                return File.Exists(e) ? e : Path.Combine(Dir, Before[0]);
            }
        }

        /// <summary>Settings: test override, else %APPDATA%\VantixDelay, or the folder from before when only that exists.</summary>
        public static string Home
        {
            get
            {
                string h = Env("HOME");
                if (!string.IsNullOrEmpty(h)) return h;
                string data = Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), now = Path.Combine(data, "VantixDelay"), before = Path.Combine(data, "LightDelay");
                return !File.Exists(Path.Combine(now, "config.json")) && File.Exists(Path.Combine(before, "config.json")) ? before : now;
            }
        }

        public static string Env(string name)
        {
            string v = Environment.GetEnvironmentVariable("VANTIXDELAY_" + name);
            return string.IsNullOrEmpty(v) ? Environment.GetEnvironmentVariable("LIGHTDELAY_" + name) : v;
        }

        /// <summary>File names an update writes, each with the file from the release it comes from.</summary>
        public static List<KeyValuePair<string, string>> Targets()
        {
            var l = new List<KeyValuePair<string, string>>();
            for (int i = 0; i < Now.Length; i++)
            {
                l.Add(new KeyValuePair<string, string>(Now[i], Now[i]));
                if (File.Exists(Path.Combine(Dir, Before[i]))) l.Add(new KeyValuePair<string, string>(Before[i], Now[i]));
            }
            return l;
        }

        /// <summary>After the update that brought the new name: adds the new program files and renames the Start menu entry.</summary>
        public static void Adopt()
        {
            if (!File.Exists(Path.Combine(Dir, Before[0]))) return;
            try
            {
                for (int i = 0; i < Now.Length; i++)
                {
                    string to = Path.Combine(Dir, Now[i]), from = Path.Combine(Dir, Before[i]);
                    if (!File.Exists(to) && File.Exists(from) && FileVersionInfo.GetVersionInfo(from).FileVersion == App.Version + ".0") File.Copy(from, to);
                }
                Shortcut();
            }
            catch (Exception) { /* a read-only folder: everything still works under the old names */ }
        }

        static void Shortcut()
        {
            string menu = Env("PROGRAMS");
            if (string.IsNullOrEmpty(menu)) menu = Environment.GetFolderPath(Environment.SpecialFolder.Programs);
            string old = Path.Combine(menu, "LightDelay.lnk"), now = Path.Combine(menu, "VantixDelay.lnk"), exe = Path.Combine(Dir, Now[0]);
            if (!File.Exists(old) || !File.Exists(exe)) return;
            Type t = Type.GetTypeFromProgID("WScript.Shell");
            object shell = Activator.CreateInstance(t);
            object link = t.InvokeMember("CreateShortcut", BindingFlags.InvokeMethod, null, shell, new object[] { old });
            string target = (string)link.GetType().InvokeMember("TargetPath", BindingFlags.GetProperty, null, link, null);
            if (!string.Equals(target, Path.Combine(Dir, Before[0]), StringComparison.OrdinalIgnoreCase)) return; // another copy's
            link = t.InvokeMember("CreateShortcut", BindingFlags.InvokeMethod, null, shell, new object[] { now });
            link.GetType().InvokeMember("TargetPath", BindingFlags.SetProperty, null, link, new object[] { exe });
            link.GetType().InvokeMember("WorkingDirectory", BindingFlags.SetProperty, null, link, new object[] { Dir });
            link.GetType().InvokeMember("Save", BindingFlags.InvokeMethod, null, link, null);
            File.Delete(old);
        }
    }
}
