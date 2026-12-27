using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.IO.Compression;
using System.Net.WebSockets;
using System.Reflection;
using System.Text;
using System.Threading;

namespace VantixDelay
{
    /// <summary>
    /// The Stream Deck plugin. The app writes it as one .streamDeckPlugin file that holds a copy of this program;
    /// Stream Deck starts that copy with -port, and it passes key presses on to the running app.
    /// </summary>
    static class StreamDeck
    {
        public const string FileName = "VantixDelay.streamDeckPlugin";
        const string Id = "pl.vantixfps.delay", Folder = Id + ".sdPlugin/", Program = "vantixdelay-streamdeck.exe";

        sealed class Key { public string Action, Title; public int Seconds, State = -1; }

        static readonly Dictionary<string, Key> keys = new Dictionary<string, Key>();
        static readonly ClientWebSocket ws = new ClientWebSocket();
        static readonly object sending = new object();
        static Dictionary<string, object> last; // the app's latest status, null while it is closed

        public static int Run(string[] args)
        {
            var a = new Dictionary<string, object>();
            for (int i = 0; i + 1 < args.Length; i += 2) a[args[i]] = args[i + 1];
            try
            {
                ws.ConnectAsync(new Uri("ws://127.0.0.1:" + Json.Str(a, "-port", "")), CancellationToken.None).Wait();
                var hello = new Dictionary<string, object>();
                hello["event"] = Json.Str(a, "-registerEvent", ""); hello["uuid"] = Json.Str(a, "-pluginUUID", "");
                Send(hello);
                new Thread(Follow) { IsBackground = true }.Start();
                var buf = new byte[8192];
                using (var m = new MemoryStream())
                    while (true)
                    {
                        WebSocketReceiveResult r = ws.ReceiveAsync(new ArraySegment<byte>(buf), CancellationToken.None).Result;
                        if (r.MessageType == WebSocketMessageType.Close) return 0;
                        m.Write(buf, 0, r.Count);
                        if (!r.EndOfMessage) continue;
                        string text = Encoding.UTF8.GetString(m.ToArray());
                        m.SetLength(0);
                        try { Handle(Json.ParseObject(text)); } catch (FormatException) { }
                    }
            }
            catch (AggregateException) { return 0; } // Stream Deck closed
        }

        static void Handle(Dictionary<string, object> d)
        {
            string ev = Json.Str(d, "event", ""), context = Json.Str(d, "context", ""), action = Json.Str(d, "action", "");
            if (ev == "willDisappear") { lock (keys) keys.Remove(context); return; }
            if (ev != "willAppear" && ev != "didReceiveSettings" && ev != "keyDown") return;
            string kind = action.Substring(action.LastIndexOf('.') + 1);
            int seconds = kind == "add" ? 5 : 30;
            object o;
            var payload = d.TryGetValue("payload", out o) ? o as Dictionary<string, object> : null;
            var settings = payload != null && payload.TryGetValue("settings", out o) ? o as Dictionary<string, object> : null;
            if (settings != null) seconds = Config.Clamp(Json.Int(settings, "seconds", seconds), 1, Config.MaxDelay);
            if (ev == "keyDown") { ThreadPool.QueueUserWorkItem(delegate { Press(kind, seconds, context); }); return; }
            lock (keys)
            {
                keys[context] = new Key { Action = kind, Seconds = seconds };
                Show();
            }
        }

        static void Press(string kind, int seconds, string context)
        {
            bool ok = false;
            try
            {
                string path = kind == "toggle" ? "toggle" : kind == "live" ? "live" : kind == "add" ? "adjust" : "delay";
                string body = kind == "add" ? "{\"by\":" + seconds + "}" : kind == "set" ? "{\"seconds\":" + seconds + "}" : "";
                ok = Client.Call(Config.Load().HttpPort, "POST", "/api/" + path, body) != null;
            }
            catch (CliError) { }
            catch (IOException) { }
            catch (FormatException) { }
            if (!ok) Tell("showAlert", context, null);
        }

        /// <summary>Listens to the app and keeps the keys up to date. Waits quietly while the app is closed.</summary>
        static void Follow()
        {
            while (true)
            {
                try
                {
                    Client.Watch(Config.Load().HttpPort, delegate(string j)
                    {
                        lock (keys) { last = Json.ParseObject(j); Show(); }
                    });
                }
                catch (CliError) { }
                catch (IOException) { }
                catch (FormatException) { }
                lock (keys) { last = null; Show(); }
                Thread.Sleep(2000);
            }
        }

        static void Show()
        {
            int target = last == null ? 0 : Json.Int(last, "target", 0);
            // Going back takes until the next keyframe: do not say LIVE before it is.
            int shown = target > 0 || last == null ? target : Json.Int(last, "current", 0);
            foreach (KeyValuePair<string, Key> p in keys)
            {
                Key k = p.Value;
                string title = k.Action == "set" ? k.Seconds + "s" : k.Action == "add" ? "+" + k.Seconds + "s" : k.Action == "live" ? "LIVE" :
                    last == null ? "OFF" : Json.Str(last, "state", "") == "buffering" ? "in " + Json.Int(last, "remaining", 0) + "s" : shown > 0 ? shown + "s" : "LIVE";
                int state = k.Action == "toggle" ? (shown > 0 ? 1 : 0) : k.Action == "set" && target == k.Seconds ? 1 : 0;
                if (title != k.Title) { var d = new Dictionary<string, object>(); d["title"] = k.Title = title; Tell("setTitle", p.Key, d); }
                if (state != k.State && (k.Action == "toggle" || k.Action == "set")) { var d = new Dictionary<string, object>(); d["state"] = k.State = state; Tell("setState", p.Key, d); }
            }
        }

        static void Tell(string ev, string context, Dictionary<string, object> payload)
        {
            var d = new Dictionary<string, object>();
            d["event"] = ev; d["context"] = context;
            if (payload != null) d["payload"] = payload;
            Send(d);
        }

        static void Send(Dictionary<string, object> d)
        {
            byte[] b = Encoding.UTF8.GetBytes(Json.Write(d));
            try { lock (sending) ws.SendAsync(new ArraySegment<byte>(b), WebSocketMessageType.Text, true, CancellationToken.None).Wait(); }
            catch (AggregateException) { }
            catch (InvalidOperationException) { }
        }

        // ---- the file ----

        public static void Save(string path)
        {
            using (var m = new MemoryStream())
            {
                using (var z = new ZipArchive(m, ZipArchiveMode.Create, true))
                {
                    Put(z, "manifest.json", Encoding.UTF8.GetBytes(Json.WritePretty(Manifest())));
                    Put(z, "settings.html", Encoding.UTF8.GetBytes(SettingsPage));
                    Put(z, Program, File.ReadAllBytes(Assembly.GetExecutingAssembly().Location));
                    Images(z, "plugin", 256, null, false, false);
                    Images(z, "category", 28, null, false, false);
                    string[] names = { "toggle", "set", "add", "live" }, icons = { Icons.Clock, Icons.Clock, "M12 5v14M5 12h14", Icons.Bolt };
                    for (int i = 0; i < 4; i++)
                    {
                        string icon = icons[i];
                        Images(z, names[i], 20, icon, false, false);
                        Images(z, names[i] + "-key", 72, icon, true, false);
                        if (i < 2) Images(z, names[i] + "-on", 72, icon, true, true);
                    }
                }
                File.WriteAllBytes(path, m.ToArray());
            }
        }

        static void Put(ZipArchive z, string name, byte[] data)
        {
            using (Stream s = z.CreateEntry(Folder + name, CompressionLevel.Optimal).Open()) s.Write(data, 0, data.Length);
        }

        /// <summary>One picture in normal and double size: the logo, a white list icon, or a full key.</summary>
        static void Images(ZipArchive z, string name, int size, string icon, bool key, bool on)
        {
            foreach (int k in new[] { 1, 2 })
                using (var b = new Bitmap(size * k, size * k, PixelFormat.Format32bppArgb))
                using (Graphics g = Graphics.FromImage(b))
                using (var m = new MemoryStream())
                {
                    var p = new Painter(g);
                    g.ScaleTransform(k, k);
                    if (icon == null) p.Logo(0, 0, size);
                    else if (key)
                    {
                        using (var br = new System.Drawing.Drawing2D.LinearGradientBrush(new Rectangle(0, -1, 72, 74), on ? Color.FromArgb(139, 92, 246) : Color.FromArgb(24, 20, 40), on ? Color.FromArgb(82, 60, 200) : Color.FromArgb(9, 8, 14), 90f)) g.FillRectangle(br, 0, 0, 72, 72);
                        p.Icon(icon, 36, 27, 32, on ? Color.White : Theme.Accent, false);
                    }
                    else p.Icon(icon, 10, 10, 17, Color.White, false);
                    b.Save(m, ImageFormat.Png);
                    Put(z, name + (k == 2 ? "@2x.png" : ".png"), m.ToArray());
                }
        }

        static Dictionary<string, object> Obj(params object[] kv)
        {
            var d = new Dictionary<string, object>();
            for (int i = 0; i < kv.Length; i += 2) d[(string)kv[i]] = kv[i + 1];
            return d;
        }

        static Dictionary<string, object> State(string image, string name)
        {
            return Obj("Image", image, "Name", name, "TitleAlignment", "bottom", "FontSize", 14, "FontStyle", "Bold", "TitleColor", "#ffffff");
        }

        static Dictionary<string, object> Act(string id, string name, string tip, bool seconds, params object[] states)
        {
            var d = Obj("UUID", Id + "." + id, "Name", name, "Tooltip", tip, "Icon", id, "States", new List<object>(states), "DisableAutomaticStates", true);
            if (seconds) d["PropertyInspectorPath"] = "settings.html";
            return d;
        }

        static Dictionary<string, object> Manifest()
        {
            return Obj("$schema", "https://schemas.elgato.com/streamdeck/plugins/manifest.json",
                "UUID", Id, "Name", "VantixDelay", "Version", App.Version + ".0", "Author", "VANTIX", "URL", App.Designer,
                "Description", "Change your stream delay from Stream Deck. Needs the VantixDelay app.",
                "Icon", "plugin", "Category", "VantixDelay", "CategoryIcon", "category", "CodePath", Program, "SDKVersion", 2,
                "Software", Obj("MinimumVersion", "6.4"), "OS", new List<object> { Obj("Platform", "windows", "MinimumVersion", "10") },
                "Actions", new List<object> {
                    Act("toggle", "Delay on/off", "Switches between live and your last delay, and shows which one is on", false, State("toggle-key", "Live"), State("toggle-on", "Delayed")),
                    Act("set", "Set delay", "Sets the delay to the seconds you choose", true, State("set-key", "Off"), State("set-on", "On")),
                    Act("add", "Add seconds", "Makes the delay longer", true, State("add-key", "Add")),
                    Act("live", "Back to live", "Turns the delay off", false, State("live-key", "Live")) });
        }

        const string SettingsPage = @"<!doctype html><html><head><meta charset=""utf-8""><style>
body{margin:12px;background:#2d2d2d;color:#d8d8d8;font:12px 'Segoe UI',sans-serif}label{display:flex;align-items:center;gap:12px}
input{width:80px;padding:6px 8px;border:0;border-radius:3px;background:#3d3d3d;color:#fff;font:inherit}
</style></head><body><label>Seconds <input id=""s"" type=""number"" min=""1"" max=""600""></label><script>
function connectElgatoStreamDeckSocket(port, uuid, event, info, actionInfo) {
  const a = JSON.parse(actionInfo), box = document.getElementById('s'), ws = new WebSocket('ws://127.0.0.1:' + port);
  box.value = a.payload.settings.seconds || (a.action.endsWith('.add') ? 5 : 30);
  ws.onopen = () => ws.send(JSON.stringify({ event, uuid }));
  box.oninput = () => { const n = Math.round(+box.value); if (n >= 1 && n <= 600) ws.send(JSON.stringify({ event: 'setSettings', context: uuid, payload: { seconds: n } })); };
}
</script></body></html>";
    }
}
