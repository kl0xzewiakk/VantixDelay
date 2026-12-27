using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

namespace VantixDelay
{
    static class Program
    {
        [DllImport("user32.dll")] static extern bool SetProcessDPIAware();

        /// <summary>One instance per settings folder.</summary>
        static string MutexName
        {
            get
            {
                string h = Rename.Env("HOME");
                return "LightDelay.SingleInstance" /* the old name, so both can never run at once */ + (string.IsNullOrEmpty(h) ? "" : "." + h.ToLowerInvariant().GetHashCode());
            }
        }

        [STAThread]
        static int Main(string[] args)
        {
            // "VantixDelay.exe toggle" runs a CLI command without a console window: handy for Stream Deck and shortcuts.
            if (args.Length > 1 && args[0] == "-port") return StreamDeck.Run(args); // started by the Stream Deck software
            if (args.Length == 2 && args[0] == "--streamdeck-plugin") { StreamDeck.Save(args[1]); return 0; }
            bool tray = Array.IndexOf(args, "--tray") >= 0, updated = Array.IndexOf(args, "--updated") >= 0;
            if (args.Length > 0 && !tray && !updated) return Cli.Run(args);
            bool first;
            using (var m = new Mutex(true, MutexName, out first))
            {
                // After an update the previous version needs a moment to close.
                if (!first && updated) try { first = m.WaitOne(20000); } catch (AbandonedMutexException) { first = true; }
                Config cfg;
                try { cfg = Config.Load(); }
                catch (Exception e) { MessageBox.Show(e.Message, "VantixDelay", MessageBoxButtons.OK, MessageBoxIcon.Error); return 1; }
                if (!first)
                {
                    try { Client.Call(cfg.HttpPort, "POST", "/api/show", null); } catch (CliError) { }
                    return 0;
                }
                Rename.Adopt();
                if (Environment.OSVersion.Version.Major < 10) SetProcessDPIAware();
                Application.EnableVisualStyles();
                Application.SetCompatibleTextRenderingDefault(false);
                Application.Run(new MainForm(cfg, tray, updated));
                return 0;
            }
        }
    }

    sealed class MainForm : Form
    {
        const float Side = 204, Top0 = 58;

        [DllImport("dwmapi.dll")] static extern int DwmSetWindowAttribute(IntPtr h, int attr, ref int v, int size);
        [DllImport("user32.dll")] static extern bool RegisterHotKey(IntPtr h, int id, uint mod, uint vk);
        [DllImport("user32.dll")] static extern bool UnregisterHotKey(IntPtr h, int id);
        [DllImport("user32.dll")] static extern int GetDpiForWindow(IntPtr h);

        sealed class Hit { public RectangleF R; public string Id; public Action Click; public Action<float> Drag; public bool Text; }

        readonly Engine engine;
        readonly HttpServer http;
        readonly Config cfg;
        readonly List<Hit> hits = new List<Hit>();
        readonly System.Windows.Forms.Timer tick = new System.Windows.Forms.Timer { Interval = 1000 };
        readonly NotifyIcon tray;
        Snapshot snap;
        Bitmap backdrop;
        Action<float> drag; // the slider being held
        string dragId = "";
        string page = "dashboard", hot = "", toast = "";
        long toastUntil;
        float scale = 1, scroll, contentBottom;
        TextBox editor;
        Action<string> commit;
        bool quitting, startHidden, hotkeysOn, hotkeyFailed;
        int refreshQueued;
        readonly Updater updater;
        readonly bool justUpdated;
        volatile bool inUse;

        public MainForm(Config c, bool hidden, bool updated)
        {
            justUpdated = updated;
            cfg = c;
            startHidden = hidden;
            engine = new Engine(c);
            http = new HttpServer(engine);
            http.OnShow = delegate { Post(Reveal); };
            http.OnQuit = delegate { Post(Quit); };
            // Don't pull the window away from someone using it, except right after they opened it.
            updater = new Updater(engine, delegate { return !inUse || Clock.Now < 25000; }, delegate { Post(Relaunch); });
            updater.Changed += delegate { Post(Invalidate); };
            Text = "VantixDelay";
            BackColor = Theme.Main;
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.UserPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.Opaque, true);
            AutoScaleMode = AutoScaleMode.None;
            StartPosition = FormStartPosition.CenterScreen;
            KeyPreview = true;
            Icon = Icon.ExtractAssociatedIcon(Assembly.GetExecutingAssembly().Location);
            tray = new NotifyIcon { Icon = Icon, Text = "VantixDelay" };
            tray.MouseClick += delegate(object s, MouseEventArgs e) { if (e.Button == MouseButtons.Left) Reveal(); };
            tick.Tick += delegate { Tick(); };
            frame.Tick += delegate { Frame(); };
            engine.Changed += delegate { if (Interlocked.Exchange(ref refreshQueued, 1) == 0) Post(Refresh2); };
        }

        string T(string en, string fr) { return cfg.Lang == "fr" ? fr : en; }

        void Post(Action a)
        {
            if (IsHandleCreated && !IsDisposed) try { BeginInvoke(a); } catch (InvalidOperationException) { }
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            int on = 1, col = 0x060404;
            DwmSetWindowAttribute(Handle, 20, ref on, 4);  // dark title bar
            DwmSetWindowAttribute(Handle, 35, ref col, 4); // matching caption colour (Windows 11)
            try { scale = GetDpiForWindow(Handle) / 96f; } catch (EntryPointNotFoundException) { scale = DeviceDpi / 96f; }
            Rectangle wa = Screen.FromHandle(Handle).WorkingArea;
            // Shrink the whole layout on small screens so nothing is cut off.
            scale = Math.Min(scale, Math.Min((wa.Width - 40) / 1060f, (wa.Height - 60) / 804f));
            ClientSize = new Size((int)(1060 * scale), (int)(804 * scale));
            MinimumSize = SizeFromClientSize(new Size((int)(960 * scale), (int)(740 * scale)));
            Location = new Point(wa.X + (wa.Width - Width) / 2, wa.Y + (wa.Height - Height) / 2);
            if (snap == null)
            {
                snap = engine.Snap();
                engine.Start();
                http.Start();
                Refresh2();
                updater.Start();
                if (justUpdated) Toast(T("Updated to version ", "Mis à jour vers la version ") + App.Version);
            }
            ApplyHotkeys();
        }

        protected override void SetVisibleCore(bool v)
        {
            if (startHidden && v) { startHidden = false; CreateHandle(); tray.Visible = true; base.SetVisibleCore(false); return; }
            base.SetVisibleCore(v);
        }

        void Reveal()
        {
            Show();
            if (WindowState == FormWindowState.Minimized) WindowState = FormWindowState.Normal;
            Activate();
            tray.Visible = false;
            Refresh2();
        }

        void Relaunch()
        {
            var i = new ProcessStartInfo(Rename.Exe, "--updated" + (Visible ? "" : " --tray")) { UseShellExecute = true }; // false would hand our open ports to the new copy
            if (WindowState == FormWindowState.Minimized) i.WindowStyle = ProcessWindowStyle.Minimized;
            Process.Start(i);
            Quit();
        }

        protected override void OnActivated(EventArgs e) { base.OnActivated(e); inUse = true; }
        protected override void OnDeactivate(EventArgs e) { base.OnDeactivate(e); inUse = false; }

        void Quit() { quitting = true; Close(); }

        protected override void OnFormClosing(FormClosingEventArgs e)
        {
            if (!quitting && cfg.CloseToTray && e.CloseReason == CloseReason.UserClosing)
            {
                e.Cancel = true;
                EndEdit(false);
                Hide();
                tray.ContextMenu = new ContextMenu(new[] {
                    new MenuItem(T("Open VantixDelay", "Ouvrir VantixDelay"), delegate { Reveal(); }),
                    new MenuItem(T("Toggle delay", "Activer / désactiver le délai"), delegate { engine.Toggle(); }),
                    new MenuItem("-"),
                    new MenuItem(T("Quit", "Quitter"), delegate { Quit(); }) });
                tray.Visible = true;
                UpdateTimer();
                return;
            }
            tray.Visible = false;
            tray.Dispose();
            base.OnFormClosing(e);
        }

        // ---- refresh: only on change, or once a second while a stream is running and the window can be seen ----

        bool Showing { get { return Visible && WindowState != FormWindowState.Minimized; } }

        void Refresh2()
        {
            Interlocked.Exchange(ref refreshQueued, 0);
            snap = engine.Snap();
            UpdateTimer();
            if (Showing) Invalidate();
        }

        void UpdateTimer()
        {
            bool want = Showing && (snap.State != "offline" || toast.Length > 0);
            if (tick.Enabled != want) tick.Enabled = want;
        }

        void Tick()
        {
            snap = engine.Snap();
            if (toast.Length > 0 && Clock.Now > toastUntil) { toast = ""; Invalidate(); }
            else if (snap.State == "buffering" || page == "settings") Invalidate();
            else Invalidate(new Rectangle((int)((ClientSize.Width / scale - 390) * scale), 0, (int)(390 * scale) + 2, (int)(Top0 * scale)));
            UpdateTimer();
        }

        void Toast(string s) { toast = s; toastUntil = Clock.Now + 2500; Invalidate(); UpdateTimer(); }

        protected override void OnResize(EventArgs e)
        {
            base.OnResize(e);
            if (snap == null) return;
            EndEdit(true);
            if (backdrop != null) { backdrop.Dispose(); backdrop = null; }
            UpdateTimer();
            Invalidate();
        }

        // ---- input ----

        Hit At(Point p)
        {
            for (int i = hits.Count - 1; i >= 0; i--) if (hits[i].R.Contains(p.X / scale, p.Y / scale)) return hits[i];
            return null;
        }

        protected override void OnMouseMove(MouseEventArgs e)
        {
            if (drag != null) { drag(e.X / scale); return; }
            Hit h = At(e.Location);
            string id = h == null ? "" : h.Id;
            if (id == hot) return;
            hot = id;
            Cursor = h == null ? Cursors.Default : h.Text ? Cursors.IBeam : Cursors.Hand;
            Invalidate();
        }

        protected override void OnMouseLeave(EventArgs e) { if (hot.Length > 0) { hot = ""; Invalidate(); } }

        protected override void OnMouseDown(MouseEventArgs e)
        {
            EndEdit(true);
            if (e.Button != MouseButtons.Left) return;
            Hit h = At(e.Location);
            if (h == null) return;
            if (h.Drag != null) { drag = h.Drag; dragId = h.Id; drag(e.X / scale); }
            else h.Click();
            Invalidate();
        }

        protected override void OnMouseUp(MouseEventArgs e) { base.OnMouseUp(e); if (e.Button == MouseButtons.Left) Drop(); }
        protected override void OnMouseCaptureChanged(EventArgs e) { base.OnMouseCaptureChanged(e); if (!Capture) Drop(); }

        void Drop()
        {
            if (drag == null) return;
            drag = null;
            dragId = "";
            Invalidate();
        }

        protected override void OnMouseWheel(MouseEventArgs e)
        {
            EndEdit(true);
            ScrollTo(scroll - e.Delta / 2f);
        }

        void ScrollTo(float v)
        {
            float max = Math.Max(0, contentBottom - ClientSize.Height / scale + 24);
            scroll = Math.Max(0, Math.Min(max, v));
            Invalidate();
        }

        protected override void WndProc(ref Message m)
        {
            if (m.Msg == 0x312) { if ((int)m.WParam == 1) engine.Toggle(); else engine.SetDelay(0); }
            else if (m.Msg == 0x2E0 && snap != null) // moved to a monitor with a different DPI
            {
                scale = ((int)m.WParam & 0xFFFF) / 96f;
                MinimumSize = Size.Empty;
                var r = (Rect)Marshal.PtrToStructure(m.LParam, typeof(Rect));
                SetBounds(r.L, r.T, r.R - r.L, r.B - r.T);
                return;
            }
            base.WndProc(ref m);
        }

        [StructLayout(LayoutKind.Sequential)] struct Rect { public int L, T, R, B; }

        void ApplyHotkeys()
        {
            if (hotkeysOn) { UnregisterHotKey(Handle, 1); UnregisterHotKey(Handle, 2); hotkeysOn = false; }
            hotkeyFailed = false;
            if (!cfg.Hotkeys) return;
            const uint ctrlAltNoRepeat = 0x4003;
            hotkeysOn = true;
            hotkeyFailed = !RegisterHotKey(Handle, 1, ctrlAltNoRepeat, (uint)Keys.D) | !RegisterHotKey(Handle, 2, ctrlAltNoRepeat, (uint)Keys.L);
        }

        bool Change(params object[] kv)
        {
            var d = new Dictionary<string, object>();
            for (int i = 0; i < kv.Length; i += 2) d[(string)kv[i]] = kv[i + 1] is int ? (double)(int)kv[i + 1] : kv[i + 1];
            try { engine.Apply(d); return true; }
            catch (ArgumentException e) { Toast(e.Message); }
            catch (IOException e) { Toast(e.Message); }
            catch (UnauthorizedAccessException e) { Toast(e.Message); }
            return false;
        }

        void Set(string k, object v) { Change("op", "set", k, v); }
        void CopyText(string s)
        {
            try { Clipboard.SetText(s); Toast(T("Copied", "Copié")); }
            catch (ExternalException) { Toast(T("The clipboard is busy. Try again.", "Le presse-papiers est occupé. Réessayez.")); }
        }

        void Edit(RectangleF r, string value, bool secret, bool center, Action<string> done)
        {
            EndEdit(true);
            commit = done;
            editor = new TextBox
            {
                BorderStyle = BorderStyle.None, BackColor = Theme.Field, ForeColor = Theme.Text, Text = value, UseSystemPasswordChar = secret,
                TextAlign = center ? HorizontalAlignment.Center : HorizontalAlignment.Left, Font = new Font("Segoe UI", 14 * scale, GraphicsUnit.Pixel)
            };
            int h = editor.PreferredHeight;
            editor.SetBounds((int)(r.X * scale), (int)((r.Y + r.Height / 2) * scale) - h / 2, (int)(r.Width * scale), h);
            editor.KeyDown += delegate(object s, KeyEventArgs e)
            {
                if (e.KeyCode != Keys.Enter && e.KeyCode != Keys.Escape) return;
                e.SuppressKeyPress = true;
                EndEdit(e.KeyCode == Keys.Enter);
            };
            editor.LostFocus += delegate { if (!Disposing && !quitting) Post(delegate { EndEdit(true); }); };
            Controls.Add(editor);
            editor.Focus();
            editor.SelectAll();
        }

        void EndEdit(bool save)
        {
            TextBox t = editor;
            if (t == null) return;
            editor = null;
            string v = t.Text;
            Controls.Remove(t);
            t.Dispose();
            if (save) commit(v);
            Invalidate();
        }

        // ---- drawing ----

        void On(RectangleF r, string id, Action click, bool text = false) { hits.Add(new Hit { R = r, Id = id, Click = click, Text = text }); }
        static RectangleF R(float x, float y, float w, float h) { return new RectangleF(x, y, w, h); }

        protected override void OnPaint(PaintEventArgs e)
        {
            if (snap == null) { e.Graphics.Clear(Theme.Main); return; }
            hits.Clear();
            if (page != "dashboard") { glides.Clear(); rolls.Clear(); } // start from the current state when coming back
            Graphics g = e.Graphics;
            float w = ClientSize.Width / scale, h = ClientSize.Height / scale;
            g.Clear(Theme.Main);
            g.ScaleTransform(scale, scale);
            var p = new Painter(g);

            if (backdrop == null) backdrop = Backdrop.Make(Math.Max(2, (int)((w - Side) / 2)), Math.Max(2, (int)((h - Top0) / 2)));
            g.InterpolationMode = InterpolationMode.NearestNeighbor;
            g.DrawImage(backdrop, R(Side, Top0, w - Side, h - Top0));
            g.InterpolationMode = InterpolationMode.Default;

            GraphicsState st = g.Save();
            if (page != "dashboard")
            {
                using (var b = new SolidBrush(Color.FromArgb(200, Theme.Main))) g.FillRectangle(b, Side, Top0, w - Side, h - Top0);
                g.SetClip(R(Side, Top0, w - Side, h - Top0), CombineMode.Intersect);
            }
            switch (page)
            {
                case "dashboard": Dashboard(p, w, h); break;
                case "multi": Multi(p, w); break;
                case "overlay": OverlayPage(p, w); break;
                case "deck": DeckPage(p, w); break;
                case "setup": SetupPage(p, w); break;
                case "help": HelpPage(p, w); break;
                case "settings": SettingsPage(p, w); break;
            }
            g.Restore(st);
            // Scrolled content must not be clickable underneath the top bar.
            if (page != "dashboard") hits.Add(new Hit { R = R(Side, 0, w, Top0), Id = "", Click = delegate { } });
            Sidebar(p, h);
            TopBar(p, w);
            if (toast.Length > 0)
            {
                float tw = Math.Min(w - Side - 60, p.Measure(toast, 13.5f, W.Semi) + 36), tx = Side + (w - Side - tw) / 2;
                p.Box(R(tx, h - 64, tw, 40), 10, Color.FromArgb(30, 25, 52), Theme.Select);
                p.Text(toast, tx + 18, h - 44, 13.5f, W.Semi, Theme.Text, -1, false, tw - 36);
            }
        }

        void Sidebar(Painter p, float h)
        {
            using (var b = new SolidBrush(Theme.Sidebar)) p.G.FillRectangle(b, 0, 0, Side, h);
            p.Line(Side, 0, Side, h, Theme.Line);
            p.Line(0, 0, w0, 0, Theme.Line);
            p.Logo(12, 17, 32);
            p.Text("Vantix", 51, 32, 19, W.Bold, Theme.Text);
            p.Text("Delay", 51 + p.Measure("Vantix", 19, W.Bold), 32, 19, W.Bold, Theme.Accent);

            Nav(p, "dashboard", Icons.Dashboard, T("Dashboard", "Tableau de bord"), 90);
            Nav(p, "multi", Icons.Globe, T("Multi-stream", "Multi-stream"), 135);
            Nav(p, "overlay", Icons.Monitor, "Overlay", 179);
            Nav(p, "deck", Icons.Deck, "Stream Deck", 224);
            Nav(p, "setup", Icons.Tools, T("Setup", "Installation"), 269);
            Credit(p, h - 186);
            Nav(p, "help", Icons.Help, T("Help", "Aide"), h - 147);
            using (var b = new LinearGradientBrush(R(12, 0, 180, 1), Color.Transparent, Theme.Select, 0f) { InterpolationColors = new ColorBlend { Colors = new[] { Theme.Sidebar, Color.FromArgb(46, 40, 84), Theme.Sidebar }, Positions = new[] { 0f, .5f, 1f } } })
                p.G.FillRectangle(b, 13, h - 115, 178, 1);
            Nav(p, "settings", Icons.Gear, T("Settings", "Paramètres"), h - 83);

            p.Line(0, h - 52, Side, h - 52, Theme.Line);
            p.Box(R(10, h - 41, 182, 32), 7, Theme.Field, Theme.FieldLine);
            Lang(p, "en", 12, h); Lang(p, "fr", 101, h);
        }

        const float w0 = 4000;

        void Credit(Painter p, float cy)
        {
            string by = T("Designed by ", "Conçu par "), site = "www.vantixfps.pl";
            float x = 20, sx = x + p.Measure(by, 11.5f, W.Regular), sw = p.Measure(site, 11.5f, W.Semi);
            bool h = hot == "designer";
            p.Text(by, x, cy, 11.5f, W.Regular, Theme.Mute);
            p.Text(site, sx, cy, 11.5f, W.Semi, h ? Theme.Text : Theme.Accent);
            p.Line(sx, cy + 8, sx + sw, cy + 8, h ? Theme.Text : Theme.Select);
            On(R(x, cy - 12, sx + sw - x, 24), "designer", delegate { Process.Start(App.Designer); });
        }

        void Lang(Painter p, string l, float x, float h)
        {
            RectangleF r = R(x, h - 39, 89, 28);
            bool on = cfg.Lang == l;
            if (on) p.Box(r, 6, Color.FromArgb(38, 37, 40), Color.Transparent);
            p.Text(l.ToUpperInvariant(), x + 44.5f, h - 25, 12, W.Bold, on || hot == "lang" + l ? Theme.Text : Theme.Dim, 0);
            On(r, "lang" + l, delegate { Set("lang", l); });
        }

        void Nav(Painter p, string id, string icon, string label, float cy)
        {
            RectangleF r = R(6, cy - 21, 189, 42);
            bool on = page == id, h = hot == "nav" + id;
            if (on) p.Box(r, 9, Color.FromArgb(26, 22, 48), Color.FromArgb(52, 44, 92));
            else if (h) p.Box(r, 9, Color.FromArgb(14, 13, 20), Color.Transparent);
            Color c = on ? Theme.Accent : h ? Theme.Text : Theme.Soft;
            p.Icon(icon, 28, cy, 17, c, false);
            p.Text(label, 47, cy, 14, W.Semi, c);
            On(r, "nav" + id, delegate { page = id; scroll = 0; });
        }

        void TopBar(Painter p, float w)
        {
            using (var b = new SolidBrush(Color.FromArgb(page == "dashboard" ? 150 : 255, Theme.Main))) p.G.FillRectangle(b, Side + 1, 1, w, Top0 - 1);
            p.Line(Side, Top0, w, Top0, Theme.Line);
            string s; Color c, bg, ln;
            switch (snap.State)
            {
                case "live": s = "LIVE"; break;
                case "delayed": s = T("DELAYED", "DIFFÉRÉ"); break;
                case "buffering": s = T("BUFFERING", "MISE EN TAMPON"); break;
                case "switching": s = T("SWITCHING", "BASCULE"); break;
                default: s = T("OFFLINE", "HORS LIGNE"); break;
            }
            if (snap.State == "live") { c = Theme.Green; bg = Color.FromArgb(7, 22, 16); ln = Color.FromArgb(24, 66, 48); }
            else if (snap.State == "offline") { c = Theme.Mute; bg = Color.FromArgb(10, 9, 14); ln = Theme.FieldLine; }
            else { c = Theme.Accent; bg = Color.FromArgb(28, 22, 44); ln = Color.FromArgb(58, 48, 98); }
            float cw = p.Measure(s, 12.5f, W.Semi) + 43;
            p.Box(R(223, 14, cw, 32), 16, bg, ln);
            p.Dot(240, 30, 4, c);
            p.Text(s, 252, 30, 12.5f, W.Semi, c);

            long up = snap.Uptime;
            Chip(p, w - 366, 101, "IN", Human(snap.BytesIn));
            Chip(p, w - 252, 114, "OUT", Human(snap.BytesOut));
            p.Box(R(w - 127, 15, 107, 31), 8, Theme.Field, Color.FromArgb(44, 41, 56));
            p.Icon(Icons.Clock, w - 107, 30.5f, 14, Theme.Mute, false);
            p.Text(string.Format("{0:00}:{1:00}:{2:00}", up / 3600, up / 60 % 60, up % 60), w - 93, 30.5f, 12.5f, W.Bold, Theme.Soft, -1, true);
        }

        static void Chip(Painter p, float x, float w, string l, string v)
        {
            p.Box(R(x, 15, w, 31), 8, Theme.Field, Theme.FieldLine);
            p.Text(l, x + 11, 30.5f, 11.5f, W.Semi, Theme.Dim);
            p.Text(v, x + w - 11, 30.5f, 12, W.Bold, Theme.Text, 1);
        }

        static string Human(long b)
        {
            if (b < 1000) return b + " B";
            string[] u = { "KB", "MB", "GB", "TB" };
            double v = b; int i = -1;
            while (v >= 1000 && i < 3) { v /= 1000; i++; }
            return v.ToString(v < 100 ? "0.0" : "0", System.Globalization.CultureInfo.InvariantCulture) + " " + u[i];
        }

        string Problem
        {
            get
            {
                if (snap.Error.Length > 0) return snap.Error;
                if (http.Error.Length > 0) return http.Error;
                foreach (DestStatus d in snap.Destinations) if (d.Enabled && d.Error.Length > 0) return d.Name + ": " + d.Error;
                return "";
            }
        }

        // ---- motion: the timer below runs only while something on the dashboard is changing ----

        const int GlideMs = 480;
        readonly System.Windows.Forms.Timer frame = new System.Windows.Forms.Timer { Interval = 15 };
        long movingUntil;
        sealed class Glide { public float From, To; public long At; }
        sealed class Roll { public string Old, Text; public long At; public bool Up; }
        readonly Dictionary<string, Glide> glides = new Dictionary<string, Glide>();
        readonly Dictionary<string, Roll> rolls = new Dictionary<string, Roll>();

        void Frame()
        {
            if (Clock.Now > movingUntil || !Showing) frame.Stop();
            // The number down to the platform cards; the sidebar and the top bar stand still.
            float y = Math.Max(0, (ClientSize.Height / scale - 804) / 2) + 145;
            if (Showing) Invalidate(new Rectangle((int)(Side * scale) + 1, (int)(y * scale), ClientSize.Width, ClientSize.Height));
        }

        void Animate() { movingUntil = Clock.Now + GlideMs + 30; if (!frame.Enabled) frame.Start(); }

        /// <summary>0 to 1, fast at first and then settling softly.</summary>
        static float Ease(long since)
        {
            float t = 1 - Math.Min(1, (Clock.Now - since) / (float)GlideMs);
            return 1 - t * t * t * t;
        }

        /// <summary>Moves a value to its new target instead of jumping. A change on the way continues from where it is.</summary>
        float To(string key, float target)
        {
            Glide g;
            if (!glides.TryGetValue(key, out g)) { glides[key] = g = new Glide { From = target, To = target, At = -GlideMs }; }
            float v = g.From + (g.To - g.From) * Ease(g.At);
            if (g.To != target && SystemInformation.UIEffectsEnabled) { g.From = v; g.To = target; g.At = Clock.Now; Animate(); return v; }
            g.To = target;
            return g.From == target ? target : v;
        }

        /// <summary>Changes a text by rolling the old one out and the new one in. draw gets the text, its opacity and its offset (-1 to 1).</summary>
        void Rolling(string key, string text, bool up, Action<string, float, float> draw)
        {
            Roll r;
            if (!rolls.TryGetValue(key, out r)) { rolls[key] = r = new Roll { Text = text, At = -GlideMs }; }
            if (r.Text != text)
            {
                r.Old = r.Text; r.Text = text; r.Up = up; r.At = SystemInformation.UIEffectsEnabled ? Clock.Now : -GlideMs;
                Animate();
            }
            float t = Ease(r.At), way = r.Up ? 1 : -1;
            if (t < 1 && r.Old != null) draw(r.Old, 1 - t * 1.6f, -t * way);
            draw(text, t, (1 - t) * way);
        }

        int numberBefore;

        void Dashboard(Painter p, float w, float h)
        {
            float cx = Side + (w - Side) / 2, y = Math.Max(0, (h - 804) / 2);
            int cur = snap.State == "offline" ? snap.Target : snap.Current;

            // mode switch
            string m1 = "Instant Mode", m2 = "Overlay mode";
            p.Box(R(cx - 127, y + 148, 253, 41), 20.5f, Color.FromArgb(8, 7, 13), Theme.FieldLine);
            bool inst = cfg.Mode == "instant";
            float mo = To("mode", inst ? 0 : 1);
            p.Box(R(cx - 122 + 123 * mo, y + 152, 118 + 3 * mo, 33), 16.5f, Color.FromArgb(30, 29, 35), Color.FromArgb(48, 46, 56));
            p.Text(m1, cx - 63, y + 168.5f, 13.5f, W.Semi, Painter.Mix(Theme.Text, hot == "m1" ? Theme.Soft : Theme.Mute, mo), 0);
            p.Text(m2, cx + 61.5f, y + 168.5f, 13.5f, W.Semi, Painter.Mix(hot == "m2" ? Theme.Soft : Theme.Mute, Theme.Text, mo), 0);
            On(R(cx - 127, y + 148, 126, 41), "m1", delegate { Set("mode", "instant"); });
            On(R(cx, y + 148, 126, 41), "m2", delegate { Set("mode", "overlay"); });

            p.Spaced(T("CURRENT DELAY", "DÉLAI ACTUEL"), cx, y + 224, 13, W.Regular, Theme.Mute, 1.6f);
            float purple = To("purple", cur > 0 ? 1 : 0);
            PointF unit = PointF.Empty;
            bool up = cur > numberBefore;
            Rolling("number", cur.ToString(), up, delegate(string s, float a, float dy) { unit = p.BigNumber(s, cx - 9, y + 304 + dy * 30, purple, a); unit.Y -= dy * 30; });
            numberBefore = cur;
            p.Text("s", To("unitx", (float)Math.Round(unit.X)), unit.Y, 33, W.Semi, Theme.Mute);

            // presets
            int[] v = { 0, 15, 30, 60 };
            string[] n = { "LIVE", T("QUICK", "RAPIDE"), T("MEDIUM", "MOYEN"), "LONG" };
            for (int i = 0; i < 4; i++)
            {
                int sec = v[i];
                RectangleF r = R(cx - 247 + i * 126, y + 399, 118, 68);
                bool hh = hot == "p" + sec;
                float on = To("preset" + i, snap.Target == sec ? 1 : 0);
                p.Box(r, 11, Painter.Mix(Color.FromArgb(6, 5, 10), Theme.Select, on), Painter.Mix(hh ? Theme.Purple : Theme.FieldLine, Color.FromArgb(84, 70, 146), on));
                p.Text(sec + "s", r.X + 59, r.Y + 27, 15, W.Semi, Theme.Text, 0);
                p.Text(n[i], r.X + 59, r.Y + 46, 10, W.Semi, Painter.Mix(Theme.Mute, Color.FromArgb(178, 168, 220), on), 0);
                On(r, "p" + sec, delegate { engine.SetDelay(sec); });
            }

            // stepper + main button
            bool active = snap.Target > 0;
            string go = active ? T("Disable Delay", "Désactiver") : T("Enable Delay", "Activer le délai");
            RectangleF box = R(cx - 247, y + 479, 344, 52);
            p.Box(box, 11, Color.FromArgb(5, 4, 9), Theme.FieldLine);
            p.Line(box.X + 36, box.Y, box.X + 36, box.Bottom, Theme.FieldLine);
            p.Line(box.Right - 36, box.Y, box.Right - 36, box.Bottom, Theme.FieldLine);
            p.Text("−", box.X + 18, box.Y + 26, 17, W.Regular, hot == "minus" ? Theme.Text : Theme.Soft, 0);
            p.Text("+", box.Right - 18, box.Y + 26, 17, W.Regular, hot == "plus" ? Theme.Text : Theme.Soft, 0);
            string val = cfg.LastDelay.ToString();
            float vw = p.Measure(val, 16, W.Semi), sw = p.Measure(" sec", 11, W.Semi), vx = box.X + 172 - (vw + sw) / 2;
            p.Text(val, vx, box.Y + 26, 16, W.Semi, Theme.Text);
            p.Text(" sec", vx + vw, box.Y + 27.5f, 11, W.Semi, Theme.Mute);
            On(R(box.X, box.Y, 36, 52), "minus", delegate { Step(-5); });
            On(R(box.Right - 36, box.Y, 36, 52), "plus", delegate { Step(5); });
            RectangleF mid = R(box.X + 37, box.Y + 1, 270, 50);
            On(mid, "value", delegate { Edit(R(mid.X + 40, mid.Y, 190, 50), cfg.LastDelay.ToString(), false, true, delegate(string s) { int x; if (int.TryParse(s, out x)) SetValue(x); }); }, true);

            RectangleF b = R(cx + 105, y + 479, 143, 52);
            p.Gradient(b, 11, hot == "go" ? Color.FromArgb(168, 148, 244) : Color.FromArgb(150, 129, 232), hot == "go" ? Color.FromArgb(128, 104, 216) : Color.FromArgb(111, 88, 196), Color.FromArgb(150, 134, 228));
            Rolling("go", go, active, delegate(string s, float a, float dy) { p.Text(s, b.X + 71.5f, b.Y + 26 + dy * 9, 14.5f, W.Semi, Painter.Fade(Color.White, a), 0); });
            On(b, "go", delegate { if (snap.Target > 0) engine.SetDelay(0); else engine.SetDelay(cfg.LastDelay); });

            // status tag
            string tag = snap.State == "buffering" ? snap.Target + "s " + T("IN", "DANS") + " " + snap.Remaining + "s"
                : snap.State == "switching" ? T("AT NEXT KEYFRAME", "À LA PROCHAINE IMAGE CLÉ")
                : inst ? T("INSTANT MODE", "MODE INSTANTANÉ") : T("OVERLAY MODE", "MODE OVERLAY");
            float tw = p.Measure(tag, 11, W.Semi) + 24;
            p.Box(R(cx - tw / 2 - 5, y + 538, tw, 26), 13, Color.FromArgb(15, 10, 38), Color.FromArgb(58, 46, 110));
            p.Text(tag, cx - 5, y + 551, 11, W.Semi, Theme.Accent, 0);

            if (Problem.Length > 0) p.Text(Problem, cx, y + 594, 12.5f, W.Semi, Theme.Red, 0, false, w - Side - 60);
            else if (snap.State == "offline") p.Text(T("Waiting for OBS. See Setup if this is your first time.", "En attente d'OBS. Voir Installation pour la première utilisation."), cx, y + 594, 12.5f, W.Regular, Theme.Mute, 0);
            else if (snap.Target > 0 && cfg.StreamLag > 0) p.Text(T("VantixDelay adds " + (snap.Target - cfg.StreamLag) + "s to your normal " + cfg.StreamLag + "s of stream lag.", "VantixDelay ajoute " + (snap.Target - cfg.StreamLag) + " s à votre latence habituelle de " + cfg.StreamLag + " s."), cx, y + 594, 12.5f, W.Regular, Theme.Mute, 0);

            Cards(p, cx, h, up);
        }

        void SetValue(int s)
        {
            s = Config.Clamp(s, cfg.StreamLag + 1, Config.MaxDelay);
            if (snap.Target > 0) { engine.SetDelay(s); return; }
            lock (engine.Gate) cfg.LastDelay = s;
            Invalidate();
        }

        void Step(int by) { SetValue(by > 0 ? cfg.LastDelay / 5 * 5 + 5 : (cfg.LastDelay - 1) / 5 * 5); }

        string StateLabel(DestStatus d)
        {
            switch (d.State)
            {
                case "live": return "LIVE";
                case "connecting": return T("CONNECTING", "CONNEXION");
                case "error": return T("ERROR", "ERREUR");
                case "off": return T("OFF", "DÉSACTIVÉ");
                default: return T("WAITING FOR STREAM", "EN ATTENTE DU FLUX");
            }
        }

        void Pill(Painter p, DestStatus d, float x, float cy)
        {
            string s = StateLabel(d);
            Color c = d.State == "live" ? Theme.Green : d.State == "error" ? Theme.Red : Theme.Mute;
            float w = p.Measure(s, 9.5f, W.Bold) + 14;
            p.Box(R(x, cy - 8.5f, w, 17), 8.5f, d.State == "live" ? Color.FromArgb(7, 26, 18) : Color.FromArgb(17, 16, 23), d.State == "live" ? Color.FromArgb(28, 80, 56) : Theme.FieldLine);
            p.Text(s, x + 7, cy, 9.5f, W.Bold, c);
        }

        static void Mark(Painter p, string platform, float cx, float cy, float size, Color c)
        {
            string i = Icons.Platform(platform);
            p.Icon(i ?? Icons.Globe, cx, cy, size, c, i != null);
        }

        void Cards(Painter p, float cx, float h, bool up)
        {
            // Enabled destinations first; three fit, as many as four when needed.
            var l = new List<DestStatus>(snap.Destinations.FindAll(delegate(DestStatus d) { return d.Enabled; }));
            l.AddRange(snap.Destinations.FindAll(delegate(DestStatus d) { return !d.Enabled; }));
            float top = h - 129;
            string title = T("Current streaming platforms", "Plateformes de diffusion actuelles");
            int show = l.Count > 3 && l[3].Enabled ? 4 : Math.Min(3, l.Count);
            if (l.Count > show) title += "  (+" + (l.Count - show) + ")";
            p.Text(title, cx, h - 147, 11.5f, W.Semi, Theme.Mute, 0);
            float cw = show == 4 ? 190 : 241, gap = 11, x = cx - (show * cw + (show - 1) * gap) / 2;
            for (int i = 0; i < show; i++, x += cw + gap)
            {
                DestStatus d = l[i];
                bool live = d.State == "live";
                float lit = To("card" + d.Id, live ? 1 : 0), nx = x + cw - 23;
                RectangleF r = R(x, top, cw, 105);
                p.Box(r, 11, Color.FromArgb(3, 2, 6), hot == "card" + i ? Theme.Purple : live ? Color.FromArgb(44, 40, 60) : Theme.FieldLine);
                using (GraphicsPath path = Painter.Round(r, 11))
                using (var br = new SolidBrush(Painter.Mix(Color.FromArgb(19, 20, 28), Theme.Accent, lit)))
                {
                    GraphicsState st = p.G.Save();
                    p.G.SetClip(R(x, top + 69, cw, 37), CombineMode.Intersect);
                    p.G.FillPath(br, path);
                    p.G.Restore(st);
                }
                Mark(p, d.Platform, x + 34, top + 34, 32, live ? Color.FromArgb(160, 140, 248) : Color.FromArgb(94, 80, 156));
                p.Text(d.Name, x + 65, top + 23, 14, W.Semi, live ? Theme.Text : Theme.Mute, -1, false, cw - 72);
                Pill(p, d, x + 65, top + 43);
                Color fc = Painter.Mix(Theme.Mute, Color.FromArgb(22, 14, 54), lit);
                p.Text(T("Current delay", "Délai actuel"), x + 14, top + 87, 11.5f, W.Semi, fc);
                p.Text("s", x + cw - 14, top + 90, 11, W.Semi, fc, 1);
                Rolling("card" + d.Id, d.Current.ToString(), up, delegate(string s, float a, float dy) { p.Text(s, nx, top + 86.5f + dy * 9, 20, W.Bold, Painter.Fade(fc, a), 1, true); });
                On(r, "card" + i, delegate { page = "multi"; scroll = 0; });
            }
        }

        // ---- other pages ----

        float Header(Painter p, string t, string sub, float w)
        {
            float y = Top0 + 30 - scroll;
            p.Text(t, Side + 36, y + 14, 25, W.Bold, Theme.Text);
            y = p.Para(sub, Side + 36, y + 38, Math.Min(700, w - Side - 72), 14, Theme.Mute);
            return y + 20;
        }

        void Section(Painter p, string t, float y) { p.Text(t, Side + 36, y, 15, W.Semi, Theme.Text); }

        float Copyable(Painter p, string id, string label, string value, float y, float w, string shown = null)
        {
            float x = Side + 36, bw = Math.Min(784, w - Side - 72);
            p.Text(label, x, y + 9, 12.5f, W.Semi, Theme.Mute);
            RectangleF r = R(x, y + 22, bw, 42);
            p.Box(r, 9, Theme.Field, hot == id ? Theme.Purple : Theme.FieldLine);
            p.Text(shown ?? value, x + 14, y + 43, 13.5f, W.Regular, Theme.Text, -1, true, bw - 60);
            p.Icon(Icons.Copy, r.Right - 22, y + 43, 16, hot == id ? Theme.Accent : Theme.Mute, false);
            On(r, id, delegate { CopyText(value); });
            return y + 80;
        }

        void Switch(Painter p, string id, bool on, float x, float cy, Action click)
        {
            RectangleF r = R(x, cy - 11, 40, 22);
            p.Box(r, 11, on ? Theme.Purple : Color.FromArgb(24, 22, 32), hot == id ? Theme.Accent : on ? Theme.Purple : Color.FromArgb(48, 45, 60));
            p.Dot(on ? x + 29 : x + 11, cy, 7.5f, on ? Color.White : Theme.Mute);
            On(r, id, click);
        }

        float Option(Painter p, string id, string label, string sub, bool on, float y, float w, Action click)
        {
            float x = Side + 36, bw = Math.Min(784, w - Side - 72);
            p.Text(label, x, y + 11, 14, W.Semi, Theme.Text);
            if (sub.Length > 0) p.Text(sub, x, y + 31, 12.5f, W.Regular, Theme.Mute, -1, false, bw - 60);
            Switch(p, id, on, x + bw - 40, y + (sub.Length > 0 ? 20 : 11), click);
            return y + (sub.Length > 0 ? 56 : 38);
        }

        float Choices(Painter p, string id, string[] values, string[] labels, string cur, float x, float y, Action<string> pick)
        {
            for (int i = 0; i < values.Length; i++)
            {
                string v = values[i];
                float w = p.Measure(labels[i], 13, W.Semi) + 30;
                RectangleF r = R(x, y, w, 36);
                bool on = v == cur;
                p.Box(r, 9, on ? Theme.Select : Theme.Field, on ? Color.FromArgb(84, 70, 146) : hot == id + v ? Theme.Purple : Theme.FieldLine);
                p.Text(labels[i], x + w / 2, y + 18, 13, W.Semi, on ? Theme.Text : Theme.Soft, 0);
                On(r, id + v, delegate { pick(v); });
                x += w + 8;
            }
            return y + 36;
        }

        void Field(Painter p, string id, string shown, bool empty, string value, bool secret, RectangleF r, Action<string> done)
        {
            p.Box(r, 8, Theme.Field, hot == id ? Theme.Purple : Theme.FieldLine);
            p.Text(shown, r.X + 12, r.Y + r.Height / 2, 13, W.Regular, empty ? Theme.Mute : Theme.Text, -1, false, r.Width - 24);
            On(r, id, delegate { Edit(R(r.X + 12, r.Y, r.Width - 24, r.Height), value, secret, false, done); }, true);
        }

        void Multi(Painter p, float w)
        {
            float y = Header(p, "Multi-stream", T("Send one OBS stream to several platforms. Delay changes apply to all of them, or keep one always live.", "Envoyez un flux OBS vers plusieurs plateformes. Le délai s'applique à toutes, ou gardez-en une toujours en direct."), w);
            float x = Side + 36, bw = Math.Min(784, w - Side - 72);
            foreach (DestStatus ds in snap.Destinations)
            {
                DestStatus d = ds;
                RectangleF r = R(x, y, bw, 128);
                p.Box(r, 12, Color.FromArgb(5, 4, 9), Theme.FieldLine);
                Mark(p, d.Platform, x + 32, y + 32, 24, d.Enabled ? Theme.Accent : Theme.Dim);
                p.Text(d.Name, x + 58, y + 32, 15, W.Semi, Theme.Text, -1, false, 150);
                Pill(p, d, x + 66 + Math.Min(150, p.Measure(d.Name, 15, W.Semi)), y + 32);
                float rx = x + bw - 22;
                p.Icon(Icons.Trash, rx, y + 32, 17, hot == "del" + d.Id ? Theme.Red : Theme.Mute, false);
                On(R(rx - 14, y + 18, 28, 28), "del" + d.Id, delegate
                {
                    if (MessageBox.Show(this, T("Remove " + d.Name + " and its saved stream key?", "Supprimer " + d.Name + " et sa clé de stream ?"), "VantixDelay", MessageBoxButtons.OKCancel, MessageBoxIcon.Question) == DialogResult.OK)
                        Change("op", "remove", "id", d.Id);
                });
                Switch(p, "en" + d.Id, d.Enabled, rx - 68, y + 32, delegate { Change("op", "edit", "id", d.Id, "enabled", !d.Enabled); });
                p.Text(T("On", "Activé"), rx - 76, y + 32, 12.5f, W.Semi, Theme.Mute, 1);
                Switch(p, "dl" + d.Id, d.Delayed, rx - 176, y + 32, delegate { Change("op", "edit", "id", d.Id, "delayed", !d.Delayed); });
                p.Text(T("Use delay", "Délai"), rx - 184, y + 32, 12.5f, W.Semi, Theme.Mute, 1);

                float fw = (bw - 48) / 2;
                Field(p, "url" + d.Id, d.Url.Length > 0 ? d.Url : T("Paste the server URL (rtmp:// or rtmps://)", "Collez l'URL du serveur (rtmp:// ou rtmps://)"), d.Url.Length == 0, d.Url, false,
                    R(x + 18, y + 60, fw, 36), delegate(string s) { if (s.Trim() != d.Url) Change("op", "edit", "id", d.Id, "url", s); });
                // A saved key is never shown again; leaving the box empty keeps it.
                Field(p, "key" + d.Id, d.HasKey ? "••••••••••••" : T("Uses the stream key from OBS", "Utilise la clé de stream d'OBS"), !d.HasKey, "", true,
                    R(x + 30 + fw, y + 60, fw, 36), delegate(string s) { if (s.Trim().Length > 0) Change("op", "edit", "id", d.Id, "key", s); });
                p.Text(d.Error.Length > 0 ? d.Error : T("Server URL", "URL du serveur"), x + 18, y + 111, 11.5f, W.Regular, d.Error.Length > 0 ? Theme.Red : Theme.Dim, -1, false, fw);
                p.Text(T("Stream key", "Clé de stream"), x + 30 + fw, y + 111, 11.5f, W.Regular, Theme.Dim);
                if (d.HasKey)
                {
                    string cl = T("Use OBS key instead", "Utiliser la clé d'OBS");
                    float cwid = p.Measure(cl, 11.5f, W.Semi);
                    p.Text(cl, x + bw - 18, y + 111, 11.5f, W.Semi, hot == "clr" + d.Id ? Theme.Text : Theme.Accent, 1);
                    On(R(x + bw - 18 - cwid, y + 101, cwid, 20), "clr" + d.Id, delegate { Change("op", "edit", "id", d.Id, "key", ""); });
                }
                y += 140;
            }
            p.Text(T("Add a platform", "Ajouter une plateforme"), x, y + 12, 13, W.Semi, Theme.Mute);
            var names = new string[Destination.Platforms.Length];
            for (int i = 0; i < names.Length; i++) names[i] = "+ " + Destination.DefaultName(Destination.Platforms[i]);
            y = Choices(p, "add", Destination.Platforms, names, null, x, y + 28, delegate(string v) { if (Change("op", "add", "platform", v)) { Invalidate(); Update(); ScrollTo(99999); } });
            contentBottom = y + scroll;
        }

        string Base { get { return "http://127.0.0.1:" + engine.Cfg.HttpPort; } }

        string preview = "live"; // state shown in the overlay preview: live, adding or delayed

        void Card(Painter p, string title, float x, float y, float w, float h)
        {
            p.Box(R(x, y, w, h), 10, Theme.Field, Theme.FieldLine);
            p.Text(title, x + 14, y + 18, 11.5f, W.Bold, Theme.Soft);
        }

        /// <summary>A bar split into steps; clicking one picks it.</summary>
        /// <summary>A slider with steps. Press anywhere on it and drag; every new step applies at once.</summary>
        void Slider(Painter p, string id, string shown, int steps, int cur, float x, float y, float w, Action<int> pick)
        {
            float left = x + 9, len = w - 18 - 52, cy = y + 15, at = left + len * cur / (steps - 1);
            bool held = dragId == id;
            p.Box(R(left - 3, cy - 3, len + 6, 6), 3, Color.FromArgb(30, 28, 40), Color.Transparent);
            if (cur > 0) p.Box(R(left - 3, cy - 3, at - left + 3, 6), 3, Theme.Purple, Color.Transparent);
            p.Dot(at, cy, held ? 10 : 9, held || hot == id ? Theme.Accent : Theme.Purple);
            p.Dot(at, cy, held ? 7 : 6.5f, Color.White);
            p.Text(shown, x + w, cy, 13, W.Semi, Theme.Text, 1);
            int last = cur;
            hits.Add(new Hit { R = R(x - 4, y, len + 26, 30), Id = id, Drag = delegate(float px)
            {
                int v = Config.Clamp((int)Math.Round((px - left) / len * (steps - 1)), 0, steps - 1);
                if (v != last) { last = v; pick(v); }
            } });
        }

        void Tile(Painter p, string id, bool on, RectangleF r, Action click)
        {
            p.Box(r, 8, on ? Color.FromArgb(26, 22, 48) : Theme.Sidebar, on || hot == id ? Theme.Purple : Theme.FieldLine);
            On(r, id, click);
        }

        void OverlayPage(Painter p, float w)
        {
            float x = Side + 36, bw = Math.Min(784, w - Side - 72), lw = (float)Math.Round(bw * .53f), rx = x + lw + 12, rw = bw - lw - 12, iw = lw - 28;
            float top = Header(p, "Overlay", T("Show your delay on stream. Changes appear in OBS right away.", "Affichez votre délai à l'écran. Les changements apparaissent aussitôt dans OBS."), w), y = top;

            Card(p, T("STYLE", "STYLE"), x, y, lw, 192);
            string[] names = { T("Clean", "Épuré"), T("Light", "Clair"), T("Outline", "Contour"), T("Side bar", "Barre"), T("Dark Glass", "Verre sombre"), T("Light Glass", "Verre clair") };
            float tw = (iw - 16) / 3;
            for (int i = 0; i < 6; i++)
            {
                string v = Config.Themes[i];
                RectangleF r = R(x + 14 + i % 3 * (tw + 8), y + 32 + i / 3 * 76, tw, 68);
                bool on = cfg.OverlayTheme == v;
                int radius = v == "dark" ? 20 : 100;
                Tile(p, "th" + v, on, r, delegate { Change("op", "set", "overlayTheme", v, "overlayRadius", radius); });
                OverlayArt.Pill(p, cfg, v, T("LIVE", "DIRECT"), true, on ? cfg.OverlayRadius : radius, r.X + tw / 2, r.Y + 26, .5f, .5f, .27f);
                p.Text(names[i], r.X + tw / 2, r.Y + 55, 11.5f, W.Semi, on ? Theme.Text : Theme.Mute, 0);
            }
            y += 202;

            Card(p, T("POSITION", "POSITION"), x, y, lw, 122);
            string[] places = { T("Top left", "Haut gauche"), T("Top center", "Haut centre"), T("Top right", "Haut droite"), T("Bottom left", "Bas gauche"), T("Bottom center", "Bas centre"), T("Bottom right", "Bas droite") };
            for (int i = 0; i < 6; i++)
            {
                string v = Config.Positions[i];
                RectangleF r = R(x + 14 + i % 3 * (tw + 8), y + 32 + i / 3 * 42, tw, 34);
                Tile(p, "ps" + v, cfg.OverlayPosition == v, r, delegate { Set("overlayPosition", v); });
                p.Text(places[i], r.X + tw / 2, r.Y + 17, 12, W.Semi, cfg.OverlayPosition == v ? Theme.Text : Theme.Mute, 0);
            }
            y += 132;

            Card(p, T("SIZE", "TAILLE"), x, y, lw, 76);
            Slider(p, "bs", cfg.OverlayBadgeSize.ToUpperInvariant(), 4, Array.IndexOf(Config.Sizes, cfg.OverlayBadgeSize), x + 14, y + 32, iw, delegate(int i) { Set("overlayBadgeSize", Config.Sizes[i]); });
            y += 86;

            Card(p, T("ACCENT", "COULEUR"), x, y, lw, 108);
            for (int i = 0; i < 12; i++)
            {
                string v = Config.Accents[i];
                RectangleF r = R(x + 14 + i % 6 * 38, y + 32 + i / 6 * 35, 28, 28);
                Color c = OverlayArt.Accent(v);
                p.Box(r, 7, c, cfg.OverlayAccent == v ? Color.White : hot == "ac" + v ? Theme.Accent : c);
                if (cfg.OverlayAccent == v) p.Box(R(r.X - 2.5f, r.Y - 2.5f, 33, 33), 9, Color.Transparent, Color.White);
                On(r, "ac" + v, delegate { Set("overlayAccent", v); });
            }
            y += 118;

            Card(p, T("BORDER RADIUS", "ARRONDI DES COINS"), x, y, lw, 76);
            Slider(p, "rd", cfg.OverlayRadius + "%", 21, cfg.OverlayRadius / 5, x + 14, y + 32, iw, delegate(int i) { Set("overlayRadius", i * 5); });
            y += 86;

            Card(p, T("BACKGROUND OPACITY", "OPACITÉ DU FOND"), x, y, lw, 76);
            Slider(p, "op", cfg.OverlayOpacity + "%", 21, cfg.OverlayOpacity / 5, x + 14, y + 32, iw, delegate(int i) { Set("overlayOpacity", i * 5); });
            float left = y + 76;

            y = top;
            Card(p, "OPTIONS", rx, y, rw, 32 + 8 * 29 + 8);
            y += 32;
            y = Toggle(p, "overlayBadge", T("Always visible", "Toujours visible"), cfg.OverlayBadge, true, rx, y, rw);
            y = Toggle(p, "overlayPopup", T("Announce changes", "Annoncer les changements"), cfg.OverlayPopup, true, rx, y, rw);
            y = Toggle(p, "overlayIcon", T("Icon", "Icône"), cfg.OverlayIcon, true, rx, y, rw);
            y = Toggle(p, "overlayIconMinimal", T("Simple dot", "Simple point"), cfg.OverlayIconMinimal, cfg.OverlayIcon, rx + 10, y, rw - 10);
            y = Toggle(p, "overlayIconMatch", T("Icon color matches text", "Icône de la couleur du texte"), cfg.OverlayIconMatch, cfg.OverlayIcon, rx + 10, y, rw - 10);
            y = Toggle(p, "overlayShowLive", T("Hide while live", "Masquer en direct"), !cfg.OverlayShowLive, cfg.OverlayBadge, rx, y, rw, true);
            y = Toggle(p, "overlayLiveGreen", T("Live stays green", "Direct toujours vert"), cfg.OverlayLiveGreen, true, rx, y, rw);
            y = Toggle(p, "overlayMotion", T("Soft motion", "Animations douces"), cfg.OverlayMotion, true, rx, y, rw) + 18;

            float sw = rw - 24, sh = sw * 9 / 16;
            p.Box(R(rx, y, rw, sh + 92), 10, Theme.Field, Theme.Select);
            p.Text(T("PREVIEW", "APERÇU"), rx + 14, y + 22, 11.5f, W.Bold, Theme.Accent);
            string[] states = { "live", "adding", "delayed" }, tabs = { T("Live", "Direct"), T("Adding Delay", "Ajout"), T("Delayed", "Différé") };
            float tx = rx + rw - 12;
            for (int i = 2; i >= 0; i--)
            {
                string v = states[i];
                float cw = p.Measure(tabs[i], 11.5f, W.Semi) + 18;
                tx -= cw;
                if (preview == v) p.Box(R(tx, y + 10, cw, 24), 12, Color.FromArgb(38, 36, 46), Theme.FieldLine);
                p.Text(tabs[i], tx + cw / 2, y + 22, 11.5f, W.Semi, preview == v || hot == "pv" + v ? Theme.Text : Theme.Mute, 0);
                On(R(tx, y + 10, cw, 24), "pv" + v, delegate { preview = v; if (snap.Preview.Length > 0) InObs(v); Invalidate(); });
            }
            RectangleF s = R(rx + 12, y + 44, sw, sh);
            p.Box(s, 8, Color.FromArgb(20, 21, 26), Theme.FieldLine);
            PreviewOverlay(p, s);
            bool idle = snap.State == "offline";
            p.Text(idle ? T("Show in OBS without a stream", "Afficher dans OBS sans direct") : T("Show in OBS: off while streaming", "Afficher dans OBS : inactif en direct"), rx + 14, s.Bottom + 24, 13, W.Semi, idle ? Theme.Text : Theme.Dim, -1, false, rw - 78);
            Switch(p, "pvobs", snap.Preview.Length > 0, rx + rw - 54, s.Bottom + 24, delegate { InObs(snap.Preview.Length > 0 ? "" : preview); });
            y += sh + 92;

            y = Math.Max(left, y) + 6;
            y = Copyable(p, "ovurl", T("Overlay URL: add it in OBS as a Browser Source, 1920 x 1080", "URL de l'overlay : à ajouter dans OBS comme source navigateur, 1920 x 1080"), Base + "/overlay", y, w);
            y = Copyable(p, "dockurl", T("Control panel: add in OBS under Docks > Custom Browser Docks", "Panneau de contrôle : dans OBS, Docks > Docks navigateur personnalisés"), Base + "/", y, w);
            contentBottom = y + scroll;
        }

        float Toggle(Painter p, string key, string label, bool on, bool usable, float x, float y, float w, bool inverted = false)
        {
            p.Text(label, x + 14, y + 14, 13, W.Semi, usable ? Theme.Text : Theme.Dim, -1, false, w - 78);
            Switch(p, key, on, x + w - 54, y + 14, delegate { Set(key, inverted ? on : !on); });
            return y + 29;
        }

        void InObs(string state) { try { engine.SetPreview(state); } catch (ArgumentException) { Toast(T("The preview only works while no stream is running.", "L'aperçu ne fonctionne que sans direct en cours.")); } }

        void PreviewOverlay(Painter p, RectangleF s)
        {
            // Enlarged, so the pill can be read: on a 1080p stream the medium size is 32 px high.
            bool live = preview != "delayed", adding = preview == "adding";
            if (adding ? !cfg.OverlayPopup : !cfg.OverlayBadge || live && !cfg.OverlayShowLive) return;
            float[] size = { .26f, .32f, .42f, .56f };
            string[] at = cfg.OverlayPosition.Split('-');
            float ax = at[1] == "left" ? 0 : at[1] == "right" ? 1 : .5f, ay = at[0] == "top" ? 0 : 1;
            int secs = cfg.LastDelay;
            OverlayArt.Pill(p, cfg, cfg.OverlayTheme, adding ? T("-" + secs + "S DELAY in 12s", "DÉLAI -" + secs + "S dans 12s") : live ? T("LIVE", "EN DIRECT") : T("-" + secs + "S DELAY", "DÉLAI -" + secs + "S"), live, cfg.OverlayRadius,
                s.X + 14 + (s.Width - 28) * ax, s.Y + 14 + (s.Height - 28) * ay, ax, ay, size[Array.IndexOf(Config.Sizes, cfg.OverlayBadgeSize)] * s.Width / 332);
        }

        [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
        static extern string SHGetKnownFolderPath([MarshalAs(UnmanagedType.LPStruct)] Guid id, uint flags, IntPtr token);

        string pluginSaved = ""; // "", ok, open or failed

        void SavePlugin()
        {
            try
            {
                string test = Rename.Env("DOWNLOADS"), dir = string.IsNullOrEmpty(test) ? SHGetKnownFolderPath(new Guid("374DE290-123F-4565-9164-39C4925E467B"), 0, IntPtr.Zero) : test;
                string file = System.IO.Path.Combine(dir, StreamDeck.FileName);
                StreamDeck.Save(file);
                bool known;
                using (Microsoft.Win32.RegistryKey k = Microsoft.Win32.Registry.ClassesRoot.OpenSubKey(".streamDeckPlugin")) known = k != null;
                pluginSaved = known ? "open" : "ok";
                // With the Stream Deck software installed, opening the file makes it ask to install the plugin.
                if (string.IsNullOrEmpty(test)) { if (known) Process.Start(file); else Process.Start("explorer.exe", "/select,\"" + file + "\""); }
            }
            catch (Exception) { pluginSaved = "failed"; }
            Invalidate();
        }

        float PluginCard(Painter p, float y, float w)
        {
            float x = Side + 36, bw = Math.Min(784, w - Side - 72);
            p.Box(R(x, y, bw, 132), 10, Theme.Field, Theme.Select);
            p.Logo(x + 16, y + 16, 44);
            p.Text(T("Stream Deck plugin", "Plugin Stream Deck"), x + 74, y + 28, 16, W.Bold, Theme.Text);
            p.Text(T("Delay on/off, Set delay, Add seconds, Back to live", "Délai on/off, Régler, Ajouter, Retour au direct"), x + 74, y + 50, 12.5f, W.Regular, Theme.Mute, -1, false, bw - 290);
            string label = T("Download plugin", "Télécharger");
            float cw = p.Measure(label, 14, W.Semi) + 36;
            RectangleF r = R(x + bw - cw - 16, y + 18, cw, 40);
            p.Box(r, 8, hot == "sdplugin" ? Theme.Accent : Theme.Purple, Color.Transparent);
            p.Text(label, r.X + cw / 2, r.Y + 20, 14, W.Semi, Color.White, 0);
            On(r, "sdplugin", SavePlugin);
            string s = pluginSaved == "ok" ? T("Saved in Downloads. Double-click it on the PC where the Stream Deck software is installed.", "Enregistré dans Téléchargements. Double-cliquez dessus sur le PC où Stream Deck est installé.") :
                pluginSaved == "open" ? T("Saved in Downloads. Confirm the installation in Stream Deck, then drag the buttons onto your keys.", "Enregistré dans Téléchargements. Confirmez l'installation dans Stream Deck, puis placez les boutons.") :
                pluginSaved == "failed" ? T("Could not save the file in Downloads.", "Impossible d'enregistrer le fichier dans Téléchargements.") :
                T("The on/off button shows your current delay. Download the file, open it, and Stream Deck installs it.", "Le bouton on/off affiche votre délai. Téléchargez le fichier, ouvrez-le et Stream Deck l'installe.");
            p.Line(x + 16, y + 78, x + bw - 16, y + 78, Theme.FieldLine);
            p.Text(s, x + 16, y + 105, 13, W.Regular, pluginSaved == "failed" ? Theme.Red : pluginSaved == "" ? Theme.Soft : Theme.Green, -1, false, bw - 32);
            return y + 150;
        }

        void DeckPage(Painter p, float w)
        {
            float y = Header(p, "Stream Deck", T("One file adds VantixDelay buttons to your Stream Deck.", "Un seul fichier ajoute les boutons VantixDelay à votre Stream Deck."), w);
            y = PluginCard(p, y, w);
            Section(p, T("Without the plugin", "Sans le plugin"), y + 10);
            y = p.Para(T("Add a System > Open action in Stream Deck and paste one of these. Copying includes the full path.", "Ajoutez une action Système > Ouvrir dans Stream Deck et collez une de ces commandes. La copie inclut le chemin complet."), Side + 36, y + 24, Math.Min(760, w - Side - 72), 13.5f, Theme.Mute) + 8;
            string exe = "\"" + Rename.Exe + "\" ";
            y = Copyable(p, "d1", T("Toggle delay", "Activer / désactiver le délai"), exe + "toggle", y, w, "VantixDelay.exe toggle");
            y = Copyable(p, "d2", T("Back to live", "Retour au direct"), exe + "live", y, w, "VantixDelay.exe live");
            y = Copyable(p, "d3", T("Set 30 seconds (change the number to taste)", "Régler 30 secondes (changez le nombre)"), exe + "set 30", y, w, "VantixDelay.exe set 30");
            y = Copyable(p, "d4", T("Add 5 seconds", "Ajouter 5 secondes"), exe + "add 5", y, w, "VantixDelay.exe add 5") + 10;
            y = HotkeyOption(p, y, w);
            contentBottom = y + scroll;
        }

        float HotkeyOption(Painter p, float y, float w)
        {
            return Option(p, "hk", T("Global hotkeys", "Raccourcis globaux"), hotkeyFailed ? T("Another program already uses one of these shortcuts.", "Un autre programme utilise déjà un de ces raccourcis.") : T("Ctrl+Alt+D toggles the delay, Ctrl+Alt+L goes back to live.", "Ctrl+Alt+D active ou désactive le délai, Ctrl+Alt+L revient au direct."), cfg.Hotkeys, y, w, delegate { Set("hotkeys", !cfg.Hotkeys); ApplyHotkeys(); });
        }

        void SetupPage(Painter p, float w)
        {
            float x = Side + 36, pw = Math.Min(760, w - Side - 72);
            float y = Header(p, T("Setup", "Installation"), T("You only do this once.", "À faire une seule fois."), w);
            Section(p, T("1. Point OBS at VantixDelay", "1. Dirigez OBS vers VantixDelay"), y);
            y = p.Para(T("In OBS open Settings > Stream, set Service to Custom, and copy in this server and key.", "Dans OBS, ouvrez Paramètres > Flux, choisissez Personnalisé et copiez ce serveur et cette clé."), x, y + 16, pw, 13.5f, Theme.Mute) + 6;
            y = Copyable(p, "srv", T("Server", "Serveur"), "rtmp://127.0.0.1:" + cfg.RtmpPort + "/live", y, w);
            y = Copyable(p, "lkey", T("Stream key", "Clé de stream"), App.LocalKey, y, w) + 12;
            DestStatus main = snap.Destinations.Find(delegate(DestStatus d) { return d.Platform == "twitch" && d.Enabled; }) ?? snap.Destinations.Find(delegate(DestStatus d) { return d.Enabled; });
            if (main != null)
            {
                Section(p, T("2. Paste your " + main.Name + " stream key", "2. Collez votre clé de stream " + main.Name), y);
                y = p.Para(main.HasKey ? T("Saved and encrypted on this PC. Click the box to replace it.", "Enregistrée et chiffrée sur ce PC. Cliquez pour la remplacer.")
                    : T("VantixDelay needs your real key to send the stream on. It is encrypted and stays on this PC.", "VantixDelay a besoin de votre vraie clé pour transmettre le flux. Elle est chiffrée et reste sur ce PC."), x, y + 16, pw, 13.5f, Theme.Mute) + 10;
                bool tw = main.Platform == "twitch";
                string get = T("Get my Twitch key", "Obtenir ma clé Twitch");
                float full = Math.Min(784, w - Side - 72), gw = tw ? p.Measure(get, 13, W.Semi) + 30 : -10;
                Field(p, "setupkey", main.HasKey ? "••••••••••••" : T("Click to paste your stream key", "Cliquez pour coller votre clé de stream"), !main.HasKey, "", true,
                    R(x, y, full - gw - 10, 42), delegate(string s) { if (s.Trim().Length > 0 && Change("op", "edit", "id", main.Id, "key", s)) Toast(T("Stream key saved", "Clé de stream enregistrée")); });
                if (tw)
                {
                    RectangleF b = R(x + full - gw, y, gw, 42);
                    p.Box(b, 9, Theme.Select, hot == "getkey" ? Theme.Accent : Color.FromArgb(84, 70, 146));
                    p.Text(get, b.X + gw / 2, y + 21, 13, W.Semi, Theme.Text, 0);
                    On(b, "getkey", delegate { Process.Start("https://dashboard.twitch.tv/settings/stream"); });
                }
                y += 42 + 26;
            }
            Section(p, T("3. Other platforms (optional)", "3. Autres plateformes (facultatif)"), y);
            y = p.Para(T("For YouTube, Kick or TikTok, open Multi-stream and paste their server URL and key.", "Pour YouTube, Kick ou TikTok, ouvrez Multi-stream et collez leur URL et leur clé."), x, y + 16, pw, 13.5f, Theme.Mute) + 22;
            Section(p, T("4. Set a keyframe interval of 2 seconds", "4. Réglez l'intervalle d'images clés à 2 secondes"), y);
            y = p.Para(T("In OBS under Settings > Output. VantixDelay switches on keyframes, so this is the longest you wait for a change.", "Dans OBS, Paramètres > Sortie. VantixDelay bascule sur les images clés : c'est donc l'attente maximale."), x, y + 16, pw, 13.5f, Theme.Mute) + 22;
            Section(p, T("5. Go live as usual", "5. Lancez le direct comme d'habitude"), y);
            y = p.Para(T("Keep VantixDelay open while you stream. When you turn a delay on, viewers see the last seconds again. When you turn it off, they skip ahead to live.", "Laissez VantixDelay ouvert pendant le direct. À l'activation, les spectateurs revoient les dernières secondes. À la désactivation, ils reviennent au direct."), x, y + 16, pw, 13.5f, Theme.Mute) + 22;
            Section(p, T("Optional: music live, but not in the Twitch VOD", "Facultatif : musique en direct, mais pas dans la VOD Twitch"), y);
            y = p.Para(T("Twitch mutes copyrighted music in VODs. OBS can send Twitch a second sound track without the music, only for the VOD. Viewers still hear everything live.", "Twitch coupe la musique protégée dans les VOD. OBS peut envoyer à Twitch une seconde piste sans musique, uniquement pour la VOD. Les spectateurs entendent toujours tout en direct."), x, y + 16, pw, 13.5f, Theme.Mute) + 10;
            bool unlocked = ObsVod.Enabled;
            if (snap.VodTrack) { p.Text(T("Working: OBS is sending the VOD track.", "Actif : OBS envoie la piste VOD."), x, y + 14, 13.5f, W.Semi, Theme.Green); y += 36; }
            else if (unlocked) { p.Text(T("Unlocked in OBS. Now follow the steps below.", "Débloqué dans OBS. Suivez les étapes ci-dessous."), x, y + 14, 13.5f, W.Semi, Theme.Accent); y += 36; }
            else y = Choices(p, "vod", new[] { "" }, new[] { T("Unlock it in OBS (close OBS first)", "Débloquer dans OBS (fermez OBS d'abord)") }, null, x, y, delegate { UnlockVod(); }) + 10;
            y = p.Para(T("In OBS open Settings > Output, set Output Mode to Advanced, and on the Streaming tab tick Twitch VOD Track and choose 2.", "Dans OBS, ouvrez Paramètres > Sortie, mode Avancé, onglet Streaming, cochez Piste VOD Twitch et choisissez 2."), x, y, pw, 13.5f, Theme.Mute) + 6;
            y = p.Para(T("Then open Advanced Audio Properties in the Audio Mixer. Untick track 2 for your music only. Everything else keeps tracks 1 and 2.", "Ouvrez ensuite les Propriétés audio avancées. Décochez la piste 2 uniquement pour la musique. Tout le reste garde les pistes 1 et 2."), x, y, pw, 13.5f, Theme.Mute);
            contentBottom = y + scroll;
        }

        void UnlockVod()
        {
            try { ObsVod.Enable(); Toast(T("Unlocked. Start OBS and follow the steps.", "Débloqué. Lancez OBS et suivez les étapes.")); }
            catch (ArgumentException e) { Toast(ObsVod.Found ? T(e.Message, "Fermez OBS, puis réessayez.") : T(e.Message, "Paramètres d'OBS introuvables. Lancez OBS une fois.")); }
            catch (IOException e) { Toast(e.Message); }
            catch (UnauthorizedAccessException e) { Toast(e.Message); }
        }

        void HelpPage(Painter p, float w)
        {
            float y = Header(p, T("Help", "Aide"), T("Short answers to the usual questions.", "Réponses courtes aux questions fréquentes."), w);
            y = Faq(p, y, w, T("What is the difference between the two modes?", "Quelle est la différence entre les deux modes ?"), T("Instant mode always keeps the last seconds ready, so a delay starts right away. Overlay mode only starts buffering when you ask, so it uses less memory but you stay live until the buffer is full.", "Le mode instantané garde toujours les dernières secondes prêtes : le délai démarre aussitôt. Le mode overlay ne met en tampon qu'à la demande : moins de mémoire, mais vous restez en direct le temps du remplissage."));
            y = Faq(p, y, w, T("Can I start a stream with the delay already on?", "Puis-je démarrer avec le délai déjà actif ?"), T("Yes. Set the delay before you press Start Streaming in OBS. Your channel goes live once the delay has passed, so nothing is shown early.", "Oui. Réglez le délai avant de lancer le direct dans OBS. Votre chaîne passe en ligne une fois le délai écoulé."));
            y = Faq(p, y, w, T("What happens when I stop streaming?", "Que se passe-t-il à l'arrêt du direct ?"), T("The delayed part still plays out for viewers, then the stream ends. Go back to live first to end right away.", "La partie différée est diffusée jusqu'au bout, puis le direct s'arrête. Revenez au direct d'abord pour terminer tout de suite."));
            y = Faq(p, y, w, T("Where are my stream keys?", "Où sont mes clés de stream ?"), T("On this PC only, encrypted for your Windows account. They are sent only to the platform they belong to.", "Uniquement sur ce PC, chiffrées pour votre compte Windows. Elles ne sont envoyées qu'à leur plateforme."));
            y = Choices(p, "gh", new[] { App.Repo }, new[] { T("Open on GitHub", "Ouvrir sur GitHub") }, null, Side + 36, y + 4, delegate(string u) { Process.Start(u); });
            contentBottom = y + scroll;
        }

        float Faq(Painter p, float y, float w, string q, string a)
        {
            Section(p, q, y + 8);
            return p.Para(a, Side + 36, y + 24, Math.Min(760, w - Side - 72), 13.5f, Theme.Mute) + 22;
        }

        float Number(Painter p, string key, string label, string sub, int value, float y, float w)
        {
            float x = Side + 36, bw = Math.Min(784, w - Side - 72);
            p.Text(label, x, y + 11, 14, W.Semi, Theme.Text);
            p.Text(sub, x, y + 31, 12.5f, W.Regular, Theme.Mute, -1, false, bw - 120);
            Field(p, key, value.ToString(), false, value.ToString(), false, R(x + bw - 90, y + 2, 90, 36), delegate(string s)
            {
                int v;
                if (!int.TryParse(s, out v)) Toast(T("Enter a number.", "Entrez un nombre."));
                else if (v != value) Set(key, v);
            });
            return y + 58;
        }

        float UpdateRow(Painter p, float y, float w)
        {
            float x = Side + 36, bw = Math.Min(784, w - Side - 72);
            string s = updater.Status, v = updater.Found, sub =
                s == "checking" ? T("Checking...", "Vérification...") :
                s == "latest" ? T("You have the newest version.", "Vous avez la dernière version.") :
                s == "available" ? T("Version " + v + " is available.", "La version " + v + " est disponible.") :
                s == "waiting" ? T("Version " + v + " installs when no stream is running and no delay is set.", "La version " + v + " s'installera sans direct en cours ni délai réglé.") :
                s == "installing" ? T("Installing version " + v + "...", "Installation de la version " + v + "...") :
                s == "failed" ? T("The update did not work. Check your internet connection and try again.", "La mise à jour a échoué. Vérifiez votre connexion et réessayez.") :
                T("Installed version: ", "Version installée : ") + App.Version;
            string label = s == "available" ? T("Update to " + v, "Installer la " + v) : T("Check for updates", "Rechercher");
            float cw = p.Measure(label, 13, W.Semi) + 30;
            p.Text(T("Updates", "Mises à jour"), x, y + 11, 14, W.Semi, Theme.Text);
            p.Text(sub, x, y + 31, 12.5f, W.Regular, s == "failed" ? Theme.Red : s == "latest" ? Theme.Green : Theme.Mute, -1, false, bw - cw - 20);
            if (s == "available")
            {
                RectangleF r = R(x + bw - cw, y + 2, cw, 36);
                p.Box(r, 8, hot == "update" ? Theme.Accent : Theme.Purple, Color.Transparent);
                p.Text(label, r.X + cw / 2, r.Y + 18, 13, W.Semi, Color.White, 0);
                On(r, "update", delegate { updater.CheckNow(); });
            }
            else if (s != "checking" && s != "installing" && s != "waiting")
                Choices(p, "upd", new[] { "" }, new[] { label }, null, x + bw - cw, y + 2, delegate { updater.CheckNow(); });
            return y + 56;
        }

        void SettingsPage(Painter p, float w)
        {
            float y = Header(p, T("Settings", "Paramètres"), T("Changes are saved right away.", "Les modifications sont enregistrées immédiatement."), w);
            string restart = T("Applies after VantixDelay restarts.", "S'applique après redémarrage de VantixDelay.");
            y = Number(p, "streamLag", T("Your normal stream lag, in seconds", "Votre latence habituelle, en secondes"), T("How far behind viewers are with no delay (0 to 60). The delay you pick then includes it.", "Le retard des spectateurs sans délai (0 à 60). Le délai choisi l'inclut alors."), cfg.StreamLag, y, w);
            y = Number(p, "bufferSeconds", T("Instant buffer, in seconds", "Tampon instantané, en secondes"), T("The longest delay you can switch on without waiting (5 to 600).", "Le délai maximal disponible sans attente (5 à 600)."), cfg.BufferSeconds, y, w);
            y = HotkeyOption(p, y, w);
            y = Option(p, "ct", T("Keep running when the window is closed", "Continuer quand la fenêtre est fermée"), T("VantixDelay stays in the notification area.", "VantixDelay reste dans la zone de notification."), cfg.CloseToTray, y, w, delegate { Set("closeToTray", !cfg.CloseToTray); });
            y = Option(p, "au", T("Update automatically", "Mises à jour automatiques"), T("New versions install by themselves, never while you are streaming.", "Les nouvelles versions s'installent seules, jamais pendant un direct."), cfg.AutoUpdate, y, w, delegate { Set("autoUpdate", !cfg.AutoUpdate); if (cfg.AutoUpdate) updater.Poke(); });
            y = UpdateRow(p, y, w);
            y = Number(p, "rtmpPort", T("RTMP port", "Port RTMP"), restart, cfg.RtmpPort, y, w);
            y = Number(p, "httpPort", T("Control port, for the overlay, dock and CLI", "Port de contrôle, pour l'overlay, le dock et la CLI"), restart, cfg.HttpPort, y, w) + 8;
            using (Process me = Process.GetCurrentProcess())
                p.Text("VantixDelay " + App.Version + "   ·   " + T("Memory ", "Mémoire ") + me.PrivateMemorySize64 / 1048576 + " MB   ·   " + T("CPU time ", "Temps CPU ") + me.TotalProcessorTime.TotalSeconds.ToString("0.0") + " s", Side + 36, y + 8, 12.5f, W.Regular, Theme.Dim);
            contentBottom = y + 20 + scroll;
        }

        protected override void Dispose(bool d)
        {
            if (d) { tick.Dispose(); frame.Dispose(); if (backdrop != null) backdrop.Dispose(); }
            base.Dispose(d);
        }
    }
}
