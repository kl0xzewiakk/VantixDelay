using System;
using System.Collections.Generic;
using System.IO;
using System.Security.Cryptography;
using System.Text;

namespace VantixDelay
{
    sealed class Destination
    {
        public string Id, Name, Platform, Url = "", Key = "";
        public bool Enabled, Delayed = true;

        public static readonly string[] Platforms = { "twitch", "youtube", "kick", "tiktok", "custom" };

        public static string DefaultName(string p)
        {
            switch (p)
            {
                case "twitch": return "Twitch";
                case "youtube": return "YouTube";
                case "kick": return "Kick";
                case "tiktok": return "TikTok";
                default: return "Custom";
            }
        }

        public static string DefaultUrl(string p)
        {
            switch (p)
            {
                case "twitch": return "rtmp://live.twitch.tv/app";
                case "youtube": return "rtmp://a.rtmp.youtube.com/live2";
                default: return ""; // Kick and TikTok show the server URL in their own dashboards.
            }
        }
    }

    sealed class Config
    {
        public const int MaxDelay = 600, MaxLag = 60;
        public int RtmpPort = 1935, HttpPort = 7788;
        public string Mode = "instant";
        public int BufferSeconds = 60, LastDelay = 30;
        /// <summary>Seconds viewers are behind anyway. Every delay in the app is the total they see, so this part is not added again.</summary>
        public int StreamLag;
        public string Lang = "en";
        public bool CloseToTray, Hotkeys, AutoUpdate = true;
        public string OverlayTheme = "clean", OverlayPosition = "top-right", OverlayBadgeSize = "m", OverlayAccent = "violet";
        public int OverlayRadius = 100;
        /// <summary>How solid the background is, in percent. Text, icon and border always stay solid.</summary>
        public int OverlayOpacity = 80;
        public bool OverlayShowLive = true, OverlayPopup = true, OverlayBadge = true, OverlayIcon = true, OverlayMotion = true, OverlayIconMinimal = true,
            OverlayIconMatch, OverlayLiveGreen;
        public List<Destination> Destinations = new List<Destination>();

        public static string Home { get { return Rename.Home; } }

        public static string FilePath { get { return Path.Combine(Home, "config.json"); } }

        // Never change this text: saved stream keys could no longer be read.
        static readonly byte[] Entropy = Encoding.UTF8.GetBytes("LightDelay.StreamKey.v1");

        static string Protect(string s)
        {
            if (s.Length == 0) return "";
            return Convert.ToBase64String(ProtectedData.Protect(Encoding.UTF8.GetBytes(s), Entropy, DataProtectionScope.CurrentUser));
        }

        static string Unprotect(string s)
        {
            if (s.Length == 0) return "";
            try { return Encoding.UTF8.GetString(ProtectedData.Unprotect(Convert.FromBase64String(s), Entropy, DataProtectionScope.CurrentUser)); }
            catch (CryptographicException) { return ""; } // written by another Windows user
            catch (FormatException) { return ""; }
        }

        public static Config Load()
        {
            var c = new Config();
            if (!File.Exists(FilePath))
            {
                c.Destinations.Add(Make("twitch", "twitch", true));
                c.Destinations.Add(Make("tiktok", "tiktok", false));
                c.Destinations.Add(Make("kick", "kick", false));
                return c;
            }
            Dictionary<string, object> d;
            try { d = Json.ParseObject(File.ReadAllText(FilePath)); }
            catch (FormatException e) { throw new InvalidDataException("Cannot read " + FilePath + ": " + e.Message); }
            c.RtmpPort = Port(Json.Int(d, "rtmpPort", c.RtmpPort), c.RtmpPort);
            c.HttpPort = Port(Json.Int(d, "httpPort", c.HttpPort), c.HttpPort);
            c.Mode = Json.Str(d, "mode", "instant") == "overlay" ? "overlay" : "instant";
            c.BufferSeconds = Clamp(Json.Int(d, "bufferSeconds", 60), 5, MaxDelay);
            c.StreamLag = Clamp(Json.Int(d, "streamLag", 0), 0, MaxLag);
            c.LastDelay = Clamp(Json.Int(d, "lastDelay", 30), c.StreamLag + 1, MaxDelay);
            c.Lang = Json.Str(d, "lang", "en") == "fr" ? "fr" : "en";
            c.CloseToTray = Json.Bool(d, "closeToTray", false);
            c.Hotkeys = Json.Bool(d, "hotkeys", false);
            c.AutoUpdate = Json.Bool(d, "autoUpdate", true);
            // 1.2.1 replaced the large badge and popup with one small pill. Looks saved before that start over once.
            bool pill = Json.Int(d, "overlayDesign", 0) >= 2;
            c.OverlayTheme = pill ? OneOf(Json.Str(d, "overlayTheme", "clean"), Themes) : "clean";
            c.OverlayPosition = OneOf(Json.Str(d, "overlayPosition", "top-right"), Positions);
            c.OverlayShowLive = Json.Bool(d, "overlayShowLive", true);
            c.OverlayPopup = Json.Bool(d, "overlayPopup", true);
            c.OverlayBadge = Json.Bool(d, "overlayBadge", true);
            c.OverlayIcon = Json.Bool(d, "overlayIcon", true);
            c.OverlayMotion = Json.Bool(d, "overlayMotion", true);
            c.OverlayIconMinimal = !pill || Json.Bool(d, "overlayIconMinimal", true);
            c.OverlayIconMatch = Json.Bool(d, "overlayIconMatch", false);
            c.OverlayLiveGreen = Json.Bool(d, "overlayLiveGreen", false);
            c.OverlayBadgeSize = pill ? OneOf(Json.Str(d, "overlayBadgeSize", "m"), Sizes, "m") : "m";
            c.OverlayAccent = OneOf(Json.Str(d, "overlayAccent", "violet"), Accents, "violet");
            c.OverlayOpacity = Clamp(Json.Int(d, "overlayOpacity", c.OverlayTheme == "light" || c.OverlayTheme == "dark" ? 100 : 80), 0, 100);
            c.OverlayRadius = pill ? Clamp(Json.Int(d, "overlayRadius", 100), 0, 100) : 100;
            object list;
            if (d.TryGetValue("destinations", out list) && list is List<object>)
                foreach (object o in (List<object>)list)
                {
                    var x = o as Dictionary<string, object>;
                    if (x == null) continue;
                    string p = OneOf(Json.Str(x, "platform", "custom"), Destination.Platforms, "custom");
                    string id = Json.Str(x, "id", "");
                    if (id.Length == 0 || c.Find(id) != null) id = c.FreeId(p);
                    c.Destinations.Add(new Destination
                    {
                        Id = id, Platform = p,
                        Name = Json.Str(x, "name", Destination.DefaultName(p)),
                        Url = Json.Str(x, "url", ""),
                        Key = Unprotect(Json.Str(x, "keyProtected", "")),
                        Enabled = Json.Bool(x, "enabled", false),
                        Delayed = Json.Bool(x, "delayed", true)
                    });
                }
            return c;
        }

        public static readonly string[] Themes = { "clean", "light", "outline", "dark", "dark-glass", "light-glass" };
        public static readonly string[] Sizes = { "s", "m", "l", "xl" };
        public static readonly string[] Accents = { "red", "orange", "yellow", "lime", "green", "teal", "cyan", "blue", "indigo", "violet", "pink", "white" };
        public static readonly string[] Positions = { "top-left", "top-center", "top-right", "bottom-left", "bottom-center", "bottom-right" };

        static string OneOf(string v, string[] a) { return OneOf(v, a, a[0]); }
        static string OneOf(string v, string[] a, string def) { return Array.IndexOf(a, v) >= 0 ? v : def; }
        static int Port(int v, int def) { return v > 0 && v < 65536 ? v : def; }
        public static int Clamp(int v, int lo, int hi) { return v < lo ? lo : v > hi ? hi : v; }

        static Destination Make(string id, string platform, bool enabled)
        {
            return new Destination { Id = id, Platform = platform, Name = Destination.DefaultName(platform), Url = Destination.DefaultUrl(platform), Enabled = enabled };
        }

        public Destination Find(string id)
        {
            foreach (var d in Destinations)
                if (string.Equals(d.Id, id, StringComparison.OrdinalIgnoreCase)) return d;
            return null;
        }

        string FreeId(string p)
        {
            if (Find(p) == null) return p;
            for (int i = 2; ; i++) if (Find(p + i) == null) return p + i;
        }

        public void Save()
        {
            var list = new List<object>();
            foreach (var x in Destinations)
            {
                var o = new Dictionary<string, object>();
                o["id"] = x.Id; o["platform"] = x.Platform; o["name"] = x.Name; o["url"] = x.Url;
                o["keyProtected"] = Protect(x.Key); o["enabled"] = x.Enabled; o["delayed"] = x.Delayed;
                list.Add(o);
            }
            var d = new Dictionary<string, object>();
            d["rtmpPort"] = RtmpPort; d["httpPort"] = HttpPort; d["mode"] = Mode;
            d["bufferSeconds"] = BufferSeconds; d["lastDelay"] = LastDelay; d["streamLag"] = StreamLag; d["lang"] = Lang;
            d["closeToTray"] = CloseToTray; d["hotkeys"] = Hotkeys; d["autoUpdate"] = AutoUpdate;
            d["overlayTheme"] = OverlayTheme; d["overlayPosition"] = OverlayPosition;
            d["overlayShowLive"] = OverlayShowLive; d["overlayPopup"] = OverlayPopup;
            d["overlayDesign"] = 2;
            OverlayExtras(d);
            d["destinations"] = list;
            Directory.CreateDirectory(Home);
            string tmp = FilePath + ".tmp";
            File.WriteAllText(tmp, Json.WritePretty(d));
            if (File.Exists(FilePath)) File.Replace(tmp, FilePath, null);
            else File.Move(tmp, FilePath);
        }

        /// <summary>
        /// Applies a settings or destination change. The API, the GUI and the CLI (when the app is closed)
        /// all come through here, so validation lives in one place. Throws ArgumentException on bad input.
        /// </summary>
        public void Apply(Dictionary<string, object> d)
        {
            string op = Json.Str(d, "op", "");
            if (op == "add")
            {
                string p = Json.Str(d, "platform", "custom").ToLowerInvariant();
                if (Array.IndexOf(Destination.Platforms, p) < 0) throw new ArgumentException("Unknown platform '" + p + "'. Use " + string.Join(", ", Destination.Platforms) + ".");
                if (Destinations.Count >= 12) throw new ArgumentException("You can have at most 12 destinations.");
                var n = Make(FreeId(p), p, false);
                Edit(n, d);
                Destinations.Add(n);
            }
            else if (op == "remove") Destinations.Remove(Need(d));
            else if (op == "edit") Edit(Need(d), d);
            else if (op == "set") Set(d);
            else throw new ArgumentException("Unknown operation '" + op + "'.");
        }

        Destination Need(Dictionary<string, object> d)
        {
            string id = Json.Str(d, "id", "");
            var x = Find(id);
            if (x == null) throw new ArgumentException("No destination called '" + id + "'.");
            return x;
        }

        void Edit(Destination x, Dictionary<string, object> d)
        {
            string url = Json.Str(d, "url", x.Url).Trim().TrimEnd('/');
            string key = Json.Str(d, "key", x.Key).Trim();
            string name = Json.Str(d, "name", x.Name).Trim();
            bool enabled = Json.Bool(d, "enabled", x.Enabled);
            if (url.Length > 0)
            {
                var u = RtmpUrl.Parse(url);
                if (u.IsLoopback && u.Port == RtmpPort) throw new ArgumentException("That URL points back to VantixDelay itself.");
            }
            else if (enabled) throw new ArgumentException("Set a server URL for " + x.Name + " before turning it on.");
            if (key.Length > 512 || name.Length > 40) throw new ArgumentException("That value is too long.");
            x.Url = url; x.Key = key; x.Enabled = enabled;
            if (name.Length > 0) x.Name = name;
            x.Delayed = Json.Bool(d, "delayed", x.Delayed);
        }

        /// <summary>The look of the overlay, for the config file and the CLI.</summary>
        public void OverlayExtras(Dictionary<string, object> d)
        {
            d["overlayBadge"] = OverlayBadge; d["overlayIcon"] = OverlayIcon; d["overlayIconMinimal"] = OverlayIconMinimal;
            d["overlayIconMatch"] = OverlayIconMatch; d["overlayLiveGreen"] = OverlayLiveGreen; d["overlayMotion"] = OverlayMotion;
            d["overlayBadgeSize"] = OverlayBadgeSize;
            d["overlayAccent"] = OverlayAccent; d["overlayRadius"] = OverlayRadius; d["overlayOpacity"] = OverlayOpacity;
        }

        void Set(Dictionary<string, object> d)
        {
            foreach (var kv in d)
            {
                string k = kv.Key;
                if (k == "op") continue;
                switch (k)
                {
                    case "mode": Mode = Choice(d, k, new[] { "instant", "overlay" }); break;
                    case "lang": Lang = Choice(d, k, new[] { "en", "fr" }); break;
                    case "overlayTheme": OverlayTheme = Choice(d, k, Themes); break;
                    case "overlayPosition": OverlayPosition = Choice(d, k, Positions); break;
                    case "bufferSeconds": BufferSeconds = Range(d, k, 5, MaxDelay); break;
                    case "streamLag": StreamLag = Range(d, k, 0, MaxLag); LastDelay = Math.Max(LastDelay, StreamLag + 1); break;
                    case "rtmpPort": RtmpPort = Range(d, k, 1, 65535); break;
                    case "httpPort": HttpPort = Range(d, k, 1, 65535); break;
                    case "closeToTray": CloseToTray = Flag(d, k); break;
                    case "hotkeys": Hotkeys = Flag(d, k); break;
                    case "autoUpdate": AutoUpdate = Flag(d, k); break;
                    case "overlayShowLive": OverlayShowLive = Flag(d, k); break;
                    case "overlayPopup": OverlayPopup = Flag(d, k); break;
                    case "overlayBadge": OverlayBadge = Flag(d, k); break;
                    case "overlayIcon": OverlayIcon = Flag(d, k); break;
                    case "overlayMotion": OverlayMotion = Flag(d, k); break;
                    case "overlayIconMinimal": OverlayIconMinimal = Flag(d, k); break;
                    case "overlayIconMatch": OverlayIconMatch = Flag(d, k); break;
                    case "overlayLiveGreen": OverlayLiveGreen = Flag(d, k); break;
                    case "overlayBadgeSize": OverlayBadgeSize = Choice(d, k, Sizes); break;
                    case "overlayAccent": OverlayAccent = Choice(d, k, Accents); break;
                    case "overlayOpacity": OverlayOpacity = Range(d, k, 0, 100); break;
                    case "overlayRadius": OverlayRadius = Range(d, k, 0, 100); break;
                    default: throw new ArgumentException("Unknown setting '" + k + "'.");
                }
            }
        }

        static string Choice(Dictionary<string, object> d, string k, string[] a)
        {
            string v = Json.Str(d, k, "");
            if (Array.IndexOf(a, v) < 0) throw new ArgumentException(k + " must be one of: " + string.Join(", ", a) + ".");
            return v;
        }

        static int Range(Dictionary<string, object> d, string k, int lo, int hi)
        {
            int v = Json.Int(d, k, int.MinValue);
            if (v < lo || v > hi) throw new ArgumentException(k + " must be a number from " + lo + " to " + hi + ".");
            return v;
        }

        static bool Flag(Dictionary<string, object> d, string k)
        {
            if (!(d[k] is bool)) throw new ArgumentException(k + " must be true or false.");
            return (bool)d[k];
        }
    }

    sealed class RtmpUrl
    {
        public bool Tls;
        public string Host, App, TcUrl;
        public int Port;
        public bool IsLoopback { get { return Host == "127.0.0.1" || Host == "::1" || Host.Equals("localhost", StringComparison.OrdinalIgnoreCase); } }

        public static RtmpUrl Parse(string s)
        {
            Uri u;
            if (!Uri.TryCreate(s, UriKind.Absolute, out u) || (u.Scheme != "rtmp" && u.Scheme != "rtmps") || u.Host.Length == 0)
                throw new ArgumentException("The server URL must look like rtmp://host/app or rtmps://host/app.");
            var r = new RtmpUrl { Tls = u.Scheme == "rtmps", Host = u.DnsSafeHost };
            r.Port = u.Port > 0 ? u.Port : r.Tls ? 443 : 1935;
            r.App = u.PathAndQuery.Trim('/');
            if (r.App.Length == 0 && !r.Tls) throw new ArgumentException("The server URL is missing its app name, for example /app or /live2.");
            // Some dashboards (Kick, for example) show an rtmps host without its app.
            if (r.App.Length == 0) r.App = "app";
            r.TcUrl = u.Scheme + "://" + u.Authority + "/" + r.App;
            return r;
        }
    }
}
