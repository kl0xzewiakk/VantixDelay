using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Net.Sockets;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

namespace VantixDelay
{
    sealed class CliError : Exception
    {
        public readonly int Code;
        public CliError(int code, string m) : base(m) { Code = code; }
    }

    /// <summary>Talks to the running app's loopback API.</summary>
    static class Client
    {
        static TcpClient Open(int port)
        {
            var t = new TcpClient();
            try { t.Connect("127.0.0.1", port); return t; }
            catch (SocketException) { t.Close(); return null; }
        }

        static void Request(Stream s, int port, string method, string path, string body)
        {
            byte[] b = Encoding.UTF8.GetBytes(body ?? "");
            byte[] h = Encoding.ASCII.GetBytes(method + " " + path + " HTTP/1.1\r\nHost: 127.0.0.1:" + port + "\r\nContent-Length: " + b.Length + "\r\nConnection: close\r\n\r\n");
            s.Write(h, 0, h.Length);
            s.Write(b, 0, b.Length);
        }

        /// <summary>Returns null when the app is not running.</summary>
        public static Dictionary<string, object> Call(int port, string method, string path, string body)
        {
            using (TcpClient t = Open(port))
            {
                if (t == null) return null;
                t.ReceiveTimeout = 10000;
                Stream s = t.GetStream();
                string all;
                try
                {
                    Request(s, port, method, path, body);
                    using (var r = new StreamReader(s, Encoding.UTF8)) all = r.ReadToEnd();
                }
                catch (IOException) { all = ""; }
                int i = all.IndexOf("\r\n\r\n", StringComparison.Ordinal);
                Dictionary<string, object> d = null;
                try { if (i > 0) d = Json.ParseObject(all.Substring(i + 4)); } catch (FormatException) { }
                if (d != null && d.ContainsKey("error") && !d.ContainsKey("app")) throw new CliError(1, Json.Str(d, "error", "Request failed"));
                string app = d == null ? "" : Json.Str(d, "app", "");
                if (app != "VantixDelay" && app != "LightDelay") throw new CliError(3, "Port " + port + " is used by a program that is not VantixDelay.");
                return d;
            }
        }

        public static void Watch(int port, Action<string> onJson)
        {
            using (TcpClient t = Open(port))
            {
                if (t == null) throw new CliError(3, Cli.NotRunning);
                Request(t.GetStream(), port, "GET", "/api/events", "");
                using (var r = new StreamReader(t.GetStream(), Encoding.UTF8))
                {
                    string l;
                    try { while ((l = r.ReadLine()) != null) if (l.StartsWith("data: ", StringComparison.Ordinal)) onJson(l.Substring(6)); }
                    catch (IOException) { }
                }
            }
        }
    }

    static class Cli
    {
        public const string NotRunning = "VantixDelay is not running. Start it with: vdelay start";

        const string Help =
@"VantixDelay {0} - change stream delay while you are live

Usage: vdelay <command> [options]

Delay
  set <seconds>            Set the delay (0-600)
  on                       Turn on the last delay you used
  off | live               Drop the delay and go back to live
  toggle                   Switch between live and the last delay
  add <seconds>            Increase the delay
  sub <seconds>            Decrease the delay

Status
  status                   Show the current state
  watch                    Print a line whenever something changes

Destinations
  dest list
  dest add <platform>      twitch, youtube, kick, tiktok or custom
  dest edit <id>
      --url <rtmp url>     Server URL
      --key-prompt         Type the stream key without showing it
      --key-stdin          Read the stream key from standard input
      --clear-key          Use the stream key OBS sends
      --name <name>
      --delayed yes|no     Whether delay applies to this destination
  dest enable <id>
  dest disable <id>
  dest remove <id>

Settings
  mode instant|overlay     instant buffers all the time, overlay only on demand
  lag <seconds>            Your normal stream lag (0-60). Delays then mean the total viewers see
  buffer <seconds>         Delay available right away in instant mode (5-600)
  preview live|adding|delayed|off
                           Show a sample on the overlay in OBS while no stream runs
  obs-vod                  Unlock the Twitch VOD Track option in OBS for VantixDelay
  config                   Show settings
  config <name> <value>    Change one, for example: config rtmpPort 1936

App
  start                    Open the VantixDelay window
  run                      Run without a window, until Ctrl+C
  stop                     Quit VantixDelay

Options
  --json                   Machine-readable output
  --version, --help

Exit codes: 0 ok, 1 invalid request, 2 bad usage, 3 not running
";

        static bool json;
        static TextWriter Out { get { return Console.Out; } }

        public static int Run(string[] argv)
        {
            var a = new List<string>(argv);
            json = a.Remove("--json");
            try { return Dispatch(a); }
            catch (CliError e) { return Fail(e.Message, e.Code); }
            catch (ArgumentException e) { return Fail(e.Message, 1); }
            catch (IOException e) { return Fail(e.Message, 1); }
            catch (UnauthorizedAccessException e) { return Fail(e.Message, 1); }
        }

        static int Fail(string m, int code)
        {
            if (json) { var d = new Dictionary<string, object>(); d["error"] = m; Console.Error.WriteLine(Json.Write(d)); }
            else Console.Error.WriteLine("vdelay: " + m);
            return code;
        }

        static CliError Usage(string m) { return new CliError(2, m + " See: vdelay --help"); }

        static string Arg(List<string> a, int i, string what)
        {
            if (a.Count <= i) throw Usage("Missing " + what + ".");
            return a[i];
        }

        static void Max(List<string> a, int n) { if (a.Count > n) throw Usage("Unexpected argument '" + a[n] + "'."); }

        static int Seconds(string s)
        {
            int v;
            string n = s.EndsWith("s", StringComparison.OrdinalIgnoreCase) ? s.Substring(0, s.Length - 1) : s;
            if (!int.TryParse(n, System.Globalization.NumberStyles.None, System.Globalization.CultureInfo.InvariantCulture, out v) || v > Config.MaxDelay)
                throw new CliError(1, "'" + s + "' is not a number of seconds from 0 to " + Config.MaxDelay + ".");
            return v;
        }

        static int Dispatch(List<string> a)
        {
            string cmd = a.Count == 0 ? "--help" : a[0].ToLowerInvariant();
            switch (cmd)
            {
                case "--help": case "-h": case "help": Out.Write(Help, App.Version); return 0;
                case "--version": case "-v": case "version": Out.WriteLine(App.Version); return 0;
                case "set": Max(a, 2); return Post("/api/delay", "seconds", Seconds(Arg(a, 1, "number of seconds")));
                case "add": Max(a, 2); return Post("/api/adjust", "by", Seconds(Arg(a, 1, "number of seconds")));
                case "sub": Max(a, 2); return Post("/api/adjust", "by", -Seconds(Arg(a, 1, "number of seconds")));
                case "on": Max(a, 1); return Post("/api/delay", "seconds", Json.Int(Call("GET", "/api/status", null), "lastDelay", 30));
                case "off": case "live": Max(a, 1); return Post("/api/live", null, 0);
                case "toggle": Max(a, 1); return Post("/api/toggle", null, 0);
                case "status": Max(a, 1); Print(Call("GET", "/api/status", null)); return 0;
                case "watch": Max(a, 1); return Watch();
                case "mode": Max(a, 2); return Change("mode", Arg(a, 1, "mode (instant or overlay)").ToLowerInvariant());
                case "lag": Max(a, 2); return Change("streamLag", (double)Seconds(Arg(a, 1, "number of seconds")));
                case "buffer": Max(a, 2); return Change("bufferSeconds", (double)Seconds(Arg(a, 1, "number of seconds")));
                case "preview":
                    Max(a, 2);
                    var pv = new Dictionary<string, object>(); pv["state"] = Arg(a, 1, "preview (live, adding, delayed or off)").ToLowerInvariant();
                    Call("POST", "/api/preview", Json.Write(pv));
                    if (!json) Out.WriteLine("Overlay preview: " + pv["state"]);
                    return 0;
                case "obs-vod":
                    Max(a, 1);
                    try { ObsVod.Enable(); } catch (ArgumentException e) { throw new CliError(1, e.Message); }
                    if (!json) Out.WriteLine("The Twitch VOD Track option is unlocked in OBS.");
                    return 0;
                case "config": return ConfigCmd(a);
                case "dest": case "destination": return Dest(a);
                case "start": Max(a, 1); return Start();
                case "run": Max(a, 1); return Headless();
                case "stop": case "quit": Max(a, 1); Call("POST", "/api/quit", null); if (!json) Out.WriteLine("VantixDelay stopped."); return 0;
                default: throw Usage("Unknown command '" + a[0] + "'.");
            }
        }

        static Dictionary<string, object> Call(string method, string path, string body)
        {
            Dictionary<string, object> d = Client.Call(Config.Load().HttpPort, method, path, body);
            if (d == null) throw new CliError(3, NotRunning);
            return d;
        }

        static int Post(string path, string k, int v)
        {
            string body = null;
            if (k != null) { var d = new Dictionary<string, object>(); d[k] = v; body = Json.Write(d); }
            Print(Call("POST", path, body));
            return 0;
        }

        static string Summary(Dictionary<string, object> d)
        {
            int cur = Json.Int(d, "current", 0), target = Json.Int(d, "target", 0), rem = Json.Int(d, "remaining", 0);
            switch (Json.Str(d, "state", ""))
            {
                case "offline": return "OFFLINE    waiting for OBS" + (target > 0 ? ", next stream starts with " + target + "s delay" : "");
                case "live": return "LIVE       0s";
                case "delayed": return "DELAYED    " + cur + "s";
                case "buffering": return "BUFFERING  " + target + "s in " + rem + "s (now " + cur + "s)";
                default: return "SWITCHING  " + cur + "s to " + target + "s at the next keyframe";
            }
        }

        static void Print(Dictionary<string, object> d)
        {
            if (json) { Out.WriteLine(Json.Write(d)); return; }
            Out.WriteLine(Summary(d));
            string err = Json.Str(d, "error", "");
            if (err.Length > 0) Out.WriteLine("Problem:   " + err);
            Out.WriteLine("Mode:      " + Json.Str(d, "mode", "") + (Json.Str(d, "mode", "") == "instant" ? " (" + Json.Int(d, "bufferSeconds", 0) + "s buffer)" : ""));
            if (Json.Int(d, "streamLag", 0) > 0) Out.WriteLine("Lag:       " + Json.Int(d, "streamLag", 0) + "s, counted in the delay");
            foreach (object o in (List<object>)d["destinations"])
            {
                var x = (Dictionary<string, object>)o;
                if (!Json.Bool(x, "enabled", false)) continue;
                Out.WriteLine("  " + Json.Str(x, "name", "").PadRight(12) + Json.Str(x, "state", "").PadRight(12) + Json.Int(x, "current", 0) + "s  " + Json.Str(x, "error", ""));
            }
        }

        static int Watch()
        {
            string last = null;
            Client.Watch(Config.Load().HttpPort, delegate(string j)
            {
                if (json) { Out.WriteLine(j); Out.Flush(); return; }
                string s = Summary(Json.ParseObject(j));
                if (s == last) return;
                last = s;
                Out.WriteLine(DateTime.Now.ToString("HH:mm:ss") + "  " + s);
            });
            return 0;
        }

        /// <summary>Sends a config change to the running app, or edits the config file when it is closed.</summary>
        static void Submit(Dictionary<string, object> change)
        {
            Config c = Config.Load();
            if (Client.Call(c.HttpPort, "POST", "/api/config", Json.Write(change)) != null) return;
            c.Apply(change);
            c.Save();
        }

        static int Change(string k, object v)
        {
            var d = new Dictionary<string, object>();
            d["op"] = "set"; d[k] = v;
            Submit(d);
            if (!json) Out.WriteLine(k + " = " + Json.Write(v).Trim('"') + (k == "rtmpPort" || k == "httpPort" ? " (applies after VantixDelay restarts)" : ""));
            return 0;
        }

        static int ConfigCmd(List<string> a)
        {
            Max(a, 3);
            if (a.Count == 2) throw Usage("Missing value for " + a[1] + ".");
            if (a.Count == 3)
            {
                double n; object v = a[2];
                if (a[2] == "true" || a[2] == "yes" || a[2] == "on") v = true;
                else if (a[2] == "false" || a[2] == "no" || a[2] == "off") v = false;
                else if (double.TryParse(a[2], System.Globalization.NumberStyles.None, System.Globalization.CultureInfo.InvariantCulture, out n)) v = n;
                return Change(a[1], v);
            }
            Config c = Config.Load();
            var d = new Dictionary<string, object>();
            d["mode"] = c.Mode; d["streamLag"] = c.StreamLag; d["bufferSeconds"] = c.BufferSeconds; d["rtmpPort"] = c.RtmpPort; d["httpPort"] = c.HttpPort;
            d["lang"] = c.Lang; d["closeToTray"] = c.CloseToTray; d["hotkeys"] = c.Hotkeys; d["autoUpdate"] = c.AutoUpdate;
            d["overlayTheme"] = c.OverlayTheme; d["overlayPosition"] = c.OverlayPosition;
            d["overlayShowLive"] = c.OverlayShowLive; d["overlayPopup"] = c.OverlayPopup;
            c.OverlayExtras(d);
            if (json) { Out.WriteLine(Json.Write(d)); return 0; }
            foreach (var kv in d) Out.WriteLine(kv.Key.PadRight(18) + Json.Write(kv.Value).Trim('"'));
            Out.WriteLine("File:             " + Config.FilePath);
            return 0;
        }

        static int Dest(List<string> a)
        {
            string op = Arg(a, 1, "dest command").ToLowerInvariant();
            if (op == "list" || op == "ls")
            {
                Max(a, 2);
                var l = new List<object>();
                foreach (Destination x in Config.Load().Destinations)
                {
                    var o = new Dictionary<string, object>();
                    o["id"] = x.Id; o["name"] = x.Name; o["platform"] = x.Platform; o["enabled"] = x.Enabled;
                    o["delayed"] = x.Delayed; o["url"] = x.Url; o["hasKey"] = x.Key.Length > 0;
                    l.Add(o);
                    if (!json) Out.WriteLine(x.Id.PadRight(12) + (x.Enabled ? "on   " : "off  ") + (x.Delayed ? "delayed      " : "always live  ") +
                        (x.Key.Length > 0 ? "own key  " : "OBS key  ") + (x.Url.Length > 0 ? x.Url : "(no URL yet)"));
                }
                if (json) Out.WriteLine(Json.Write(l));
                return 0;
            }
            string who = Arg(a, 2, op == "add" ? "platform" : "destination id");
            var d = new Dictionary<string, object>();
            d[op == "add" ? "platform" : "id"] = who;
            switch (op)
            {
                case "add": d["op"] = "add"; break;
                case "edit": d["op"] = "edit"; break;
                case "remove": case "rm": d["op"] = "remove"; Max(a, 3); break;
                case "enable": case "disable": d["op"] = "edit"; d["enabled"] = op == "enable"; Max(a, 3); break;
                default: throw Usage("Unknown dest command '" + op + "'.");
            }
            for (int i = 3; i < a.Count; i++)
            {
                switch (a[i])
                {
                    case "--url": d["url"] = Arg(a, ++i, "URL"); break;
                    case "--name": d["name"] = Arg(a, ++i, "name"); break;
                    case "--clear-key": d["key"] = ""; break;
                    case "--key-stdin": d["key"] = (Console.In.ReadLine() ?? "").Trim(); break;
                    case "--key-prompt": d["key"] = Prompt(); break;
                    case "--delayed":
                        string v = Arg(a, ++i, "yes or no").ToLowerInvariant();
                        if (v != "yes" && v != "no") throw Usage("--delayed takes yes or no.");
                        d["delayed"] = v == "yes"; break;
                    default: throw Usage("Unknown option '" + a[i] + "'.");
                }
            }
            if (op == "add" && d.ContainsKey("url")) d["enabled"] = true;
            Submit(d);
            if (!json) Out.WriteLine(op == "add" ? "Added " + who + "." : op == "remove" || op == "rm" ? "Removed " + who + "." : "Updated " + who + ".");
            return 0;
        }

        static string Prompt()
        {
            if (Console.IsInputRedirected) throw Usage("--key-prompt needs a terminal. Use --key-stdin.");
            Console.Error.Write("Stream key: ");
            var sb = new StringBuilder();
            while (true)
            {
                ConsoleKeyInfo k = Console.ReadKey(true);
                if (k.Key == ConsoleKey.Enter) break;
                if (k.Key == ConsoleKey.Backspace) { if (sb.Length > 0) sb.Length--; }
                else if (k.KeyChar >= ' ') sb.Append(k.KeyChar);
            }
            Console.Error.WriteLine();
            return sb.ToString();
        }

        static int Start()
        {
            string exe = Rename.Exe;
            if (!File.Exists(exe)) throw new CliError(1, "VantixDelay.exe must be in the same folder as vdelay.exe.");
            Process.Start(new ProcessStartInfo(exe) { UseShellExecute = true });
            return 0;
        }

        static int Headless()
        {
            var e = new Engine(Config.Load());
            var quit = new ManualResetEvent(false);
            var h = new HttpServer(e) { OnQuit = delegate { quit.Set(); } };
            if (!h.Start()) throw new CliError(1, h.Error);
            e.Start();
            if (!e.Listening) throw new CliError(1, e.ListenError);
            Console.CancelKeyPress += delegate(object s, ConsoleCancelEventArgs x) { x.Cancel = true; quit.Set(); };
            Out.WriteLine("VantixDelay " + App.Version + " is ready.");
            Out.WriteLine("  OBS server:  rtmp://127.0.0.1:" + e.Cfg.RtmpPort + "/live");
            Out.WriteLine("  Control:     http://127.0.0.1:" + e.Cfg.HttpPort + "/");
            quit.WaitOne();
            return 0;
        }
    }
}
