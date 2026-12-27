using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Net;
using System.Reflection;
using System.Security.Cryptography;
using System.Threading;

namespace LightDelay
{
    /// <summary>
    /// Installs new GitHub releases by itself. It does nothing at all while a stream is running, while a delayed
    /// ending is still playing out, or while a delay is set for the next stream.
    /// </summary>
    sealed class Updater
    {
        static readonly string[] Files = { "LightDelay.exe", "ldelay.exe" };
        readonly Engine engine;
        readonly Func<bool> uiReady;
        readonly Action restart;
        readonly Timer timer;
        readonly string api = "https://api.github.com/repos/kl0xzewiakk/LightDelay/releases/latest";
        readonly int first = 10000, retry = 60000, grace = 60000;
        const int Period = 6 * 3600 * 1000;
        string staged;

        static string Dir { get { return Path.GetDirectoryName(Assembly.GetExecutingAssembly().Location); } }
        static string Staging { get { return Path.Combine(Config.Home, "update"); } }

        public Updater(Engine e, Func<bool> uiReady, Action restart)
        {
            engine = e; this.uiReady = uiReady; this.restart = restart;
            // For the tests. Only this PC is accepted, so the variable cannot redirect updates elsewhere.
            string test = Environment.GetEnvironmentVariable("LIGHTDELAY_UPDATE_URL");
            if (!string.IsNullOrEmpty(test) && test.StartsWith("http://127.0.0.1:", StringComparison.Ordinal)) { api = test; first = 3000; retry = 1000; grace = 2000; }
            timer = new Timer(delegate { Tick(); }, null, Timeout.Infinite, Timeout.Infinite);
        }

        public void Start()
        {
            foreach (string f in Files) try { File.Delete(Path.Combine(Dir, f + ".old")); } catch (Exception) { /* still closing; removed next time */ }
            timer.Change(first, Timeout.Infinite);
        }

        /// <summary>Checks soon, for example after the setting was switched on.</summary>
        public void Poke() { timer.Change(1000, Timeout.Infinite); }

        void Tick()
        {
            int next = Period;
            try
            {
                if (engine.AutoUpdate)
                {
                    if (!engine.IdleFor(grace)) next = retry;
                    else
                    {
                        if (staged == null) staged = Download();
                        if (staged != null)
                        {
                            if (uiReady() && engine.HoldForUpdate(grace))
                            {
                                try { Install(); }
                                catch (Exception) { engine.ReleaseHold(); throw; }
                                restart();
                                return;
                            }
                            next = retry;
                        }
                    }
                }
            }
            catch (Exception) { staged = null; } // offline, read-only folder, bad download: keep running, try again later
            timer.Change(next, Timeout.Infinite);
        }

        static HttpWebResponse Get(string url)
        {
            ServicePointManager.SecurityProtocol |= SecurityProtocolType.Tls12;
            var r = (HttpWebRequest)WebRequest.Create(url);
            r.UserAgent = "LightDelay";
            r.Timeout = r.ReadWriteTimeout = 20000;
            return (HttpWebResponse)r.GetResponse();
        }

        static byte[] Read(string url, int max)
        {
            using (HttpWebResponse r = Get(url))
            using (Stream s = r.GetResponseStream())
            using (var m = new MemoryStream())
            {
                var b = new byte[16384];
                int n;
                while ((n = s.Read(b, 0, b.Length)) > 0)
                {
                    m.Write(b, 0, n);
                    if (m.Length > max) throw new InvalidDataException("Download is too large");
                }
                return m.ToArray();
            }
        }

        /// <summary>Fetches and verifies a newer release. Returns its version, or null when up to date.</summary>
        string Download()
        {
            Dictionary<string, object> rel = Json.ParseObject(System.Text.Encoding.UTF8.GetString(Read(api, 1 << 20)));
            Version v;
            if (!Version.TryParse(Json.Str(rel, "tag_name", "").TrimStart('v'), out v) || v <= new Version(App.Version)) return null;
            object assets;
            if (!rel.TryGetValue("assets", out assets) || !(assets is List<object>)) return null;
            foreach (object o in (List<object>)assets)
            {
                var a = o as Dictionary<string, object>;
                if (a == null || Json.Str(a, "name", "") != "LightDelay-" + v + "-win64.zip") continue;
                byte[] zip = Read(Json.Str(a, "browser_download_url", ""), 50 << 20);
                string hash;
                using (SHA256 sha = SHA256.Create()) hash = BitConverter.ToString(sha.ComputeHash(zip)).Replace("-", "");
                if (!string.Equals("sha256:" + hash, Json.Str(a, "digest", ""), StringComparison.OrdinalIgnoreCase)) throw new InvalidDataException("Checksum mismatch");
                Unpack(zip, v);
                return v.ToString();
            }
            return null;
        }

        static void Unpack(byte[] zip, Version v)
        {
            Directory.CreateDirectory(Staging);
            using (var z = new ZipArchive(new MemoryStream(zip), ZipArchiveMode.Read))
                foreach (string f in Files)
                {
                    ZipArchiveEntry e = z.GetEntry(f);
                    if (e == null || e.Length > 50 << 20) throw new InvalidDataException(f + " is missing from the release");
                    string to = Path.Combine(Staging, f);
                    using (Stream s = e.Open()) using (FileStream d = File.Create(to)) s.CopyTo(d);
                    // A release whose files carry another version would update itself forever.
                    FileVersionInfo i = FileVersionInfo.GetVersionInfo(to);
                    if (i.FileMajorPart != v.Major || i.FileMinorPart != v.Minor || i.FileBuildPart != v.Build) throw new InvalidDataException("The release contains the wrong version");
                }
        }

        /// <summary>Windows lets a running exe be renamed but not overwritten. Puts everything back if any step fails.</summary>
        static void Install()
        {
            var done = new List<string>();
            try
            {
                foreach (string f in Files)
                {
                    string cur = Path.Combine(Dir, f), old = cur + ".old";
                    File.Delete(old);
                    if (File.Exists(cur)) File.Move(cur, old);
                    done.Add(cur);
                    File.Copy(Path.Combine(Staging, f), cur);
                }
            }
            catch (Exception)
            {
                foreach (string cur in done) { File.Delete(cur); if (File.Exists(cur + ".old")) File.Move(cur + ".old", cur); }
                throw;
            }
            try { Directory.Delete(Staging, true); } catch (IOException) { }
        }
    }
}
