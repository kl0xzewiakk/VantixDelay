using System;
using System.Collections.Generic;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Reflection;
using System.Text;
using System.Threading;

namespace VantixDelay
{
    /// <summary>Loopback-only HTTP server for the overlay, the OBS dock, the CLI and Stream Deck.</summary>
    sealed class HttpServer
    {
        readonly Engine engine;
        readonly int port;
        TcpListener listener;
        readonly List<AutoResetEvent> clients = new List<AutoResetEvent>();
        public string Error = "";
        public Action OnShow { get; set; }
        public Action OnQuit { get; set; }

        public HttpServer(Engine e)
        {
            engine = e;
            port = e.Cfg.HttpPort;
            e.Changed += delegate { lock (clients) foreach (AutoResetEvent w in clients) w.Set(); };
        }

        public bool Start()
        {
            try
            {
                listener = new TcpListener(IPAddress.Loopback, port);
                listener.ExclusiveAddressUse = true;
                listener.Start(16);
            }
            catch (SocketException)
            {
                Error = "Port " + port + " is already used by another program. Change the control port in Settings.";
                return false;
            }
            new Thread(Accept, 128 * 1024) { IsBackground = true, Name = "http" }.Start();
            return true;
        }

        void Accept()
        {
            while (true)
            {
                TcpClient t;
                try { t = listener.AcceptTcpClient(); }
                catch (SocketException) { Thread.Sleep(200); continue; }
                catch (ObjectDisposedException) { return; }
                new Thread(delegate() { Serve(t); }, 256 * 1024) { IsBackground = true, Name = "http-client" }.Start();
            }
        }

        void Serve(TcpClient t)
        {
            try
            {
                using (t)
                {
                    t.ReceiveTimeout = t.SendTimeout = 5000;
                    Handle(t.GetStream());
                }
            }
            catch (IOException) { }
            catch (SocketException) { }
            catch (ObjectDisposedException) { }
        }

        static string ReadHead(Stream s)
        {
            var sb = new StringBuilder();
            while (sb.Length < 16384)
            {
                int b = s.ReadByte();
                if (b < 0) return null;
                sb.Append((char)b);
                if (b == '\n' && sb.Length > 3 && sb[sb.Length - 2] == '\r' && sb[sb.Length - 3] == '\n') return sb.ToString();
            }
            return null;
        }

        bool LocalName(string host)
        {
            return host == "127.0.0.1:" + port || string.Equals(host, "localhost:" + port, StringComparison.OrdinalIgnoreCase);
        }

        void Handle(Stream raw)
        {
            var s = new BufferedStream(raw, 4096);
            string head = ReadHead(s);
            if (head == null) return;
            string[] lines = head.Split(new[] { "\r\n" }, StringSplitOptions.RemoveEmptyEntries);
            string[] rq = lines.Length == 0 ? new string[0] : lines[0].Split(' ');
            if (rq.Length < 3) { Reply(raw, 400, "text/plain", "Bad request"); return; }
            string host = "", origin = null;
            int len = 0;
            for (int i = 1; i < lines.Length; i++)
            {
                int c = lines[i].IndexOf(':');
                if (c < 0) continue;
                string k = lines[i].Substring(0, c).ToLowerInvariant(), v = lines[i].Substring(c + 1).Trim();
                if (k == "host") host = v;
                else if (k == "origin") origin = v;
                else if (k == "content-length" && !int.TryParse(v, out len)) len = -1;
            }
            // Host check stops DNS rebinding; Origin check stops other websites from driving the stream.
            if (!LocalName(host)) { Reply(raw, 403, "text/plain", "Forbidden host"); return; }
            if (origin != null && !(origin.StartsWith("http://", StringComparison.Ordinal) && LocalName(origin.Substring(7)))) { Reply(raw, 403, "text/plain", "Forbidden origin"); return; }
            if (len < 0 || len > 65536) { Reply(raw, 413, "text/plain", "Body too large"); return; }

            string path = rq[1].Split('?')[0];
            if (rq[0] == "GET")
            {
                if (path == "/") Reply(raw, 200, "text/html; charset=utf-8", Resource("dock.html"));
                else if (path == "/overlay") Reply(raw, 200, "text/html; charset=utf-8", Resource("overlay.html"));
                else if (path == "/inter.woff2") Reply(raw, 200, "font/woff2", Bytes("inter.woff2"));
                else if (path == "/api/status") Reply(raw, 200, "application/json", Status());
                else if (path == "/api/events") Events(raw);
                else Reply(raw, 404, "text/plain", "Not found");
                return;
            }
            if (rq[0] != "POST") { Reply(raw, 405, "text/plain", "Method not allowed"); return; }
            var body = new byte[len];
            for (int n = 0; n < len; ) { int r = s.Read(body, n, len - n); if (r <= 0) return; n += r; }
            Action after = null;
            try
            {
                Dictionary<string, object> d = len == 0 ? new Dictionary<string, object>() : Json.ParseObject(Encoding.UTF8.GetString(body));
                switch (path)
                {
                    case "/api/delay":
                        int sec = Json.Int(d, "seconds", -1);
                        if (sec < 0 || sec > Config.MaxDelay) throw new ArgumentException("seconds must be a number from 0 to " + Config.MaxDelay + ".");
                        engine.SetDelay(sec); break;
                    case "/api/adjust": engine.Adjust(Config.Clamp(Json.Int(d, "by", 0), -Config.MaxDelay, Config.MaxDelay)); break;
                    case "/api/toggle": engine.Toggle(); break;
                    case "/api/live": engine.SetDelay(0); break;
                    case "/api/preview": engine.SetPreview(Json.Str(d, "state", "?")); break;
                    case "/api/config": engine.Apply(d); break;
                    case "/api/show": after = OnShow; break;
                    case "/api/quit": after = OnQuit; break;
                    default: Reply(raw, 404, "text/plain", "Not found"); return;
                }
            }
            catch (Exception e)
            {
                if (!(e is ArgumentException || e is FormatException || e is IOException || e is UnauthorizedAccessException)) throw;
                var err = new Dictionary<string, object>();
                err["error"] = e.Message;
                Reply(raw, 400, "application/json", Json.Write(err));
                return;
            }
            Reply(raw, 200, "application/json", Status());
            if (after != null) after();
        }

        string Status()
        {
            Snapshot s = engine.Snap();
            lock (engine.Gate) return Json.Write(s.ToJson(engine.Cfg));
        }

        /// <summary>Server-sent events. Pushes on change, plus once a second while streaming, so idle pages cost nothing.</summary>
        void Events(Stream s)
        {
            var w = new AutoResetEvent(true);
            lock (clients)
            {
                if (clients.Count >= 16) { Reply(s, 503, "text/plain", "Too many listeners"); return; }
                clients.Add(w);
            }
            try
            {
                Send(s, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n");
                bool ticking = false;
                while (true)
                {
                    bool signalled = w.WaitOne(ticking ? 1000 : 30000);
                    if (!signalled && !ticking) { Send(s, ": ping\n\n"); continue; }
                    string j = Status();
                    ticking = !j.Contains("\"state\":\"offline\"");
                    Send(s, "data: " + j + "\n\n");
                }
            }
            finally { lock (clients) clients.Remove(w); }
        }

        static string Resource(string name)
        {
            using (var r = new StreamReader(Assembly.GetExecutingAssembly().GetManifestResourceStream(name), Encoding.UTF8)) return r.ReadToEnd();
        }

        static void Send(Stream s, string t)
        {
            byte[] b = Encoding.UTF8.GetBytes(t);
            s.Write(b, 0, b.Length);
        }

        static byte[] Bytes(string name)
        {
            using (Stream s = Assembly.GetExecutingAssembly().GetManifestResourceStream(name))
            using (var m = new MemoryStream()) { s.CopyTo(m); return m.ToArray(); }
        }

        static void Reply(Stream s, int code, string type, string body) { Reply(s, code, type, Encoding.UTF8.GetBytes(body)); }

        static void Reply(Stream s, int code, string type, byte[] b)
        {
            Send(s, "HTTP/1.1 " + code + (code == 200 ? " OK" : " Error") + "\r\nContent-Type: " + type + "\r\nContent-Length: " + b.Length +
                "\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: SAMEORIGIN\r\nConnection: close\r\n\r\n");
            s.Write(b, 0, b.Length);
        }
    }
}
