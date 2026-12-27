using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Drawing.Text;
using System.Globalization;
using System.Runtime.InteropServices;

namespace VantixDelay
{
    static class Theme
    {
        public static readonly Color Sidebar = C(0x040406), Main = C(0x020207), Line = C(0x17161D), Field = C(0x07060C), FieldLine = C(0x211F2A),
            Text = C(0xECE9F7), Soft = C(0xC5C1D2), Mute = C(0x8B8798), Dim = C(0x5D5969),
            Purple = C(0x5E3ED3), Accent = C(0xAE9FF9), Select = C(0x3B326A), Green = C(0x5FD6A0), Red = C(0xF08A8A);
        static Color C(int rgb) { return Color.FromArgb(255, rgb >> 16 & 255, rgb >> 8 & 255, rgb & 255); }
    }

    enum W { Regular, Semi, Bold }

    static class Fonts
    {
        static readonly Dictionary<string, Font> cache = new Dictionary<string, Font>();
        static readonly HashSet<string> installed = Load();

        static HashSet<string> Load()
        {
            var h = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            using (var c = new InstalledFontCollection()) foreach (FontFamily f in c.Families) h.Add(f.Name);
            return h;
        }

        static string Pick(params string[] names)
        {
            foreach (string n in names) if (installed.Contains(n)) return n;
            return "Segoe UI";
        }

        public static Font Get(float px, W w, bool mono)
        {
            string k = px.ToString(CultureInfo.InvariantCulture) + w + mono;
            Font f;
            if (cache.TryGetValue(k, out f)) return f;
            string fam;
            FontStyle st = w == W.Bold ? FontStyle.Bold : FontStyle.Regular;
            if (mono) fam = Pick("JetBrains Mono", "Cascadia Mono", "Consolas");
            else if (w == W.Semi)
            {
                fam = Pick("Inter SemiBold", "Segoe UI Variable Text Semibold", "Segoe UI Semibold");
            }
            else fam = px > 24 ? Pick("Inter", "Segoe UI Variable Display") : Pick("Inter", "Segoe UI Variable Text");
            try { f = new Font(fam, px, st, GraphicsUnit.Pixel); }
            catch (ArgumentException) { f = new Font("Segoe UI", px, FontStyle.Bold, GraphicsUnit.Pixel); }
            return cache[k] = f;
        }
    }

    static class Icons
    {
        const string Ring = "M12 3C17 3 21 7 21 12C21 17 17 21 12 21C7 21 3 17 3 12C3 7 7 3 12 3Z";
        public const string
            Dashboard = "M4 4h6v6h-6zM14 4h6v6h-6zM14 14h6v6h-6zM4 14h6v6h-6z",
            Globe = Ring + "M3 12H21M12 3C8.3 6.5 8.3 17.5 12 21M12 3C15.7 6.5 15.7 17.5 12 21",
            Monitor = "M3 4h18v13h-18zM8 21h8M12 17v4",
            Deck = "M3 4h18v16h-18zM7 9l3 2.5L7 14M12.5 15h4",
            Tools = "M4 4l4.5 1L19 15.5L15.5 19L5 8.5zM20 4l-6 6M10 14l-6 6M17 3.5C20 4 20.5 7 20.5 7",
            Help = Ring + "M9.3 9.8C9.3 6.6 14.7 6.6 14.7 9.8C14.7 11.8 12 11.8 12 13.8M12 16.7v.6",
            Gear = "M12 2.5L20.2 7.2v9.6L12 21.5L3.8 16.8V7.2zM12 9C13.7 9 15 10.3 15 12C15 13.7 13.7 15 12 15C10.3 15 9 13.7 9 12C9 10.3 10.3 9 12 9z",
            Clock = Ring + "M12 7v5l3.2 2",
            Trash = "M4 7h16M9 7V4h6v3M6.5 7l1 13h9l1-13M10 11v5M14 11v5",
            Copy = "M9 9h11v11h-11zM5 15H4V4h11v1",
            Bolt = "M13.6 1.5L3.5 13.8h6.3L8.6 22.5L20.5 9.3h-7.2z",
            // Platform marks identify where the stream goes.
            Twitch = "M6 0L1.7 4.3v15.4h5.2V24l4.3-4.3h3.4L22.3 12V0zM20.6 11.1l-3.4 3.5h-3.5l-3 3v-3H6.9V1.7h13.7zM11.6 4.7h1.7v5.2h-1.7zM16.3 4.7h1.7v5.2h-1.7z",
            Kick = "M1.3 0h8v5.3H12V2.7h2.7V0h8v8H20v2.7h-2.7v2.6H20V16h2.7v8h-8v-2.7H12v-2.6H9.3V24h-8z",
            TikTok = "M12.5 0H16.4C16.6 3.3 18.9 5.7 22.3 6V10C20 10 18 9.3 16.4 8.1V16.2C16.4 20.7 13 24 8.9 24C4.700 24 1.500 20.700 1.500 16.600C1.500 12 5.500 8.700 10 9.400V13.500C7.700 12.900 5.600 14.300 5.600 16.500C5.600 18.500 7.100 20 9 20C11.100 20 12.500 18.500 12.500 16.300z",
            YouTube = "M4 3.500H20C22.500 3.500 24 5.500 24 8V16C24 18.500 22.500 20.500 20 20.500H4C1.500 20.500 0 18.500 0 16V8C0 5.500 1.500 3.500 4 3.500zM9.600 8V16L16.200 12z";

        public static string Platform(string p)
        {
            switch (p) { case "twitch": return Twitch; case "kick": return Kick; case "tiktok": return TikTok; case "youtube": return YouTube; default: return null; }
        }

        static readonly Dictionary<string, GraphicsPath> cache = new Dictionary<string, GraphicsPath>();

        /// <summary>Parses the M/L/H/V/C/Z subset of SVG path syntax on a 24-unit grid.</summary>
        public static GraphicsPath Parse(string d)
        {
            GraphicsPath g;
            if (cache.TryGetValue(d, out g)) return g;
            g = new GraphicsPath(FillMode.Alternate);
            int p = 0;
            float x = 0, y = 0, sx = 0, sy = 0;
            char cmd = 'M';
            Func<bool> more = delegate { while (p < d.Length && (d[p] == ' ' || d[p] == ',')) p++; return p < d.Length && !char.IsLetter(d[p]); };
            Func<float> num = delegate
            {
                more();
                int s = p;
                if (d[p] == '-') p++;
                bool dot = false;
                while (p < d.Length && (char.IsDigit(d[p]) || d[p] == '.' && !dot)) { dot |= d[p] == '.'; p++; }
                return float.Parse(d.Substring(s, p - s), CultureInfo.InvariantCulture);
            };
            while (true)
            {
                if (!more()) { if (p >= d.Length) break; cmd = d[p++]; }
                bool r = char.IsLower(cmd);
                float ox = r ? x : 0, oy = r ? y : 0;
                switch (char.ToUpperInvariant(cmd))
                {
                    case 'Z': g.CloseFigure(); x = sx; y = sy; break;
                    case 'M': x = ox + num(); y = oy + num(); sx = x; sy = y; g.StartFigure(); cmd = r ? 'l' : 'L'; break;
                    case 'H': { float nx = ox + num(); g.AddLine(x, y, nx, y); x = nx; break; }
                    case 'V': { float ny = oy + num(); g.AddLine(x, y, x, ny); y = ny; break; }
                    case 'L': { float nx = ox + num(), ny = oy + num(); g.AddLine(x, y, nx, ny); x = nx; y = ny; break; }
                    case 'C':
                        {
                            float a = ox + num(), b = oy + num(), c = ox + num(), e = oy + num(), nx = ox + num(), ny = oy + num();
                            g.AddBezier(x, y, a, b, c, e, nx, ny); x = nx; y = ny; break;
                        }
                    default: throw new FormatException("Unsupported path command " + cmd);
                }
            }
            return cache[d] = g;
        }
    }

    /// <summary>Drawing helpers in design units. The caller sets the DPI scale on the Graphics.</summary>
    sealed class Painter
    {
        public readonly Graphics G;
        static readonly StringFormat Fmt = MakeFormat();

        static StringFormat MakeFormat()
        {
            var f = new StringFormat(StringFormat.GenericTypographic);
            f.FormatFlags |= StringFormatFlags.MeasureTrailingSpaces | StringFormatFlags.NoWrap;
            f.Trimming = StringTrimming.EllipsisCharacter;
            return f;
        }

        public Painter(Graphics g)
        {
            G = g;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.TextRenderingHint = TextRenderingHint.AntiAlias;
            g.PixelOffsetMode = PixelOffsetMode.HighQuality;
        }

        public static GraphicsPath Round(RectangleF r, float rad)
        {
            var p = new GraphicsPath();
            float d = Math.Min(rad * 2, Math.Min(r.Width, r.Height));
            p.AddArc(r.X, r.Y, d, d, 180, 90);
            p.AddArc(r.Right - d, r.Y, d, d, 270, 90);
            p.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90);
            p.AddArc(r.X, r.Bottom - d, d, d, 90, 90);
            p.CloseFigure();
            return p;
        }

        public void Box(RectangleF r, float rad, Color fill, Color line)
        {
            using (GraphicsPath p = Round(r, rad))
            using (var b = new SolidBrush(fill))
            {
                G.FillPath(b, p);
                if (line.A > 0) using (var pen = new Pen(line)) G.DrawPath(pen, p);
            }
        }

        public void Gradient(RectangleF r, float rad, Color a, Color b, Color line)
        {
            using (GraphicsPath p = Round(r, rad))
            using (var br = new LinearGradientBrush(new RectangleF(r.X, r.Y - 1, r.Width, r.Height + 2), a, b, 90f))
            using (var pen = new Pen(line)) { G.FillPath(br, p); G.DrawPath(pen, p); }
        }

        /// <summary>The VANTIX mark, drawn from the same shapes as logo-mark.svg on vantixfps.pl (64-unit grid).</summary>
        public void Logo(float x, float y, float size)
        {
            GraphicsState st = G.Save();
            G.TranslateTransform(x, y);
            G.ScaleTransform(size / 64, size / 64);
            var mix = new ColorBlend { Colors = new[] { Color.FromArgb(196, 181, 253), Color.FromArgb(139, 92, 246), Color.FromArgb(59, 130, 246) }, Positions = new[] { 0f, .5f, 1f } };
            using (var b = new LinearGradientBrush(new PointF(70.2f, 32), new PointF(-6.2f, 32), Color.White, Color.White) { InterpolationColors = mix })
            using (var pen = new Pen(b, 4) { StartCap = LineCap.Round, EndCap = LineCap.Round }) G.DrawArc(pen, 5, 5, 54, 54, 135, 265.3f);
            Dot(52.7f, 49.4f, 3.4f, Color.FromArgb(147, 197, 253));
            using (var b = new LinearGradientBrush(new PointF(17, 19), new PointF(47, 48), Color.White, Color.White) { InterpolationColors = mix, WrapMode = WrapMode.TileFlipXY })
                G.FillPolygon(b, new[] { new PointF(17, 19), new PointF(27, 19), new PointF(32, 33), new PointF(37, 19), new PointF(47, 19), new PointF(35, 48), new PointF(29, 48) });
            using (var b = new SolidBrush(Color.FromArgb(36, 255, 255, 255))) G.FillPolygon(b, new[] { new PointF(32, 33), new PointF(37, 19), new PointF(47, 19), new PointF(35, 48) });
            G.Restore(st);
        }

        public void Line(float x1, float y1, float x2, float y2, Color c) { using (var p = new Pen(c)) G.DrawLine(p, x1, y1, x2, y2); }
        public void Dot(float cx, float cy, float r, Color c) { using (var b = new SolidBrush(c)) G.FillEllipse(b, cx - r, cy - r, r * 2, r * 2); }

        public float Measure(string s, float px, W w, bool mono = false) { return G.MeasureString(s, Fonts.Get(px, w, mono), 4000, Fmt).Width; }

        /// <summary>Draws one line, vertically centred on cy. align: -1 left of x, 0 centred, 1 right edge at x.</summary>
        public float Text(string s, float x, float cy, float px, W w, Color c, int align = -1, bool mono = false, float max = 0)
        {
            Font f = Fonts.Get(px, w, mono);
            float width = Measure(s, px, w, mono), h = f.GetHeight(96);
            float left = align < 0 ? x : align == 0 ? x - width / 2 : x - width;
            using (var b = new SolidBrush(c))
                if (max > 0 && width > max) G.DrawString(s, f, b, new RectangleF(left, cy - h / 2, max, h + 2), Fmt);
                else G.DrawString(s, f, b, left, cy - h / 2, Fmt);
            return width;
        }

        public void Spaced(string s, float cx, float cy, float px, W w, Color c, float gap)
        {
            float total = -gap;
            foreach (char ch in s) total += Measure(ch.ToString(), px, w) + gap;
            float x = cx - total / 2;
            foreach (char ch in s) x += Text(ch.ToString(), x, cy, px, w, c) + gap;
        }

        /// <summary>Wraps text into max width and returns the y below it.</summary>
        public float Para(string s, float x, float y, float max, float px, Color c)
        {
            string line = "";
            float lh = px * 1.5f;
            foreach (string word in s.Split(' '))
            {
                string t = line.Length == 0 ? word : line + " " + word;
                if (line.Length > 0 && Measure(t, px, W.Regular) > max) { Text(line, x, y + lh / 2, px, W.Regular, c); y += lh; line = word; }
                else line = t;
            }
            Text(line, x, y + lh / 2, px, W.Regular, c);
            return y + lh;
        }

        public void Icon(string d, float cx, float cy, float size, Color c, bool fill)
        {
            GraphicsState st = G.Save();
            G.TranslateTransform(cx - size / 2, cy - size / 2);
            G.ScaleTransform(size / 24, size / 24);
            GraphicsPath p = Icons.Parse(d);
            if (fill) using (var b = new SolidBrush(c)) G.FillPath(b, p);
            else using (var pen = new Pen(c, 1.4f * 24 / size) { LineJoin = LineJoin.Round, StartCap = LineCap.Round, EndCap = LineCap.Round }) G.DrawPath(pen, p);
            G.Restore(st);
        }

        /// <summary>The large delay number. purple and alpha run from 0 to 1. Returns where the unit belongs.</summary>
        public PointF BigNumber(string s, float cx, float cy, float purple, float alpha)
        {
            Font f = Fonts.Get(124, W.Bold, false);
            using (var p = new GraphicsPath())
            {
                p.AddString(s, f.FontFamily, (int)f.Style, 124, new PointF(0, 0), StringFormat.GenericTypographic);
                RectangleF b = p.GetBounds();
                using (var m = new Matrix()) { m.Translate(cx - b.X - b.Width / 2, cy - b.Y - b.Height / 2); p.Transform(m); }
                b = p.GetBounds();
                Color top = Mix(Color.White, Color.FromArgb(226, 218, 255), purple), bot = Mix(Color.FromArgb(196, 194, 204), Color.FromArgb(126, 98, 214), purple);
                using (var br = new LinearGradientBrush(new RectangleF(b.X, b.Y - 1, b.Width, b.Height + 2), Fade(top, alpha), Fade(bot, alpha), 90f)) G.FillPath(br, p);
                return new PointF(b.Right + 8, cy + b.Height / 2 - 15);
            }
        }

        public static Color Mix(Color a, Color b, float t)
        {
            return Color.FromArgb((int)(a.A + (b.A - a.A) * t), (int)(a.R + (b.R - a.R) * t), (int)(a.G + (b.G - a.G) * t), (int)(a.B + (b.B - a.B) * t));
        }

        public static Color Fade(Color c, float alpha) { return Color.FromArgb((int)(c.A * Math.Max(0, Math.Min(1, alpha))), c); }
    }

    /// <summary>Generates the dithered backdrop: warped sine ridges thresholded with a Bayer matrix. 2 design px per pixel.</summary>
    static class Backdrop
    {
        static readonly int[] Bayer = { 0, 32, 8, 40, 2, 34, 10, 42, 48, 16, 56, 24, 50, 18, 58, 26, 12, 44, 4, 36, 14, 46, 6, 38, 60, 28, 52, 20, 62, 30, 54, 22,
            3, 35, 11, 43, 1, 33, 9, 41, 51, 19, 59, 27, 49, 17, 57, 25, 15, 47, 7, 39, 13, 45, 5, 37, 63, 31, 55, 23, 61, 29, 53, 21 };

        public static Bitmap Make(int w, int h)
        {
            var px = new int[w * h];
            for (int cy = 0; cy < h; cy += 2)
                for (int cx = 0; cx < w; cx += 2)
                {
                    double u = (double)cx / w, v = (double)cy / h, r = (double)h / w;
                    double a = u * 5 + 1.4 * Math.Sin(v * r * 5.2 + 1.1) + .7 * Math.Sin(u * 7.3 + v * 4.1);
                    double b = v * r * 6 + 1.3 * Math.Sin(u * 4.4 + .6) + .6 * Math.Sin(v * 9 - u * 3.7);
                    double n = Math.Pow(.5 + .5 * Math.Sin(a * 1.25 + Math.Sin(b * 1.1) * 1.8), 3.2);
                    double dx = (u - .5) / .52, dy = (v - .5) / .62;
                    n *= Math.Min(1, .06 + Math.Pow(dx * dx + dy * dy, 1.3) * .95);
                    int t = Bayer[(cy / 2 & 7) * 8 + (cx / 2 & 7)];
                    if (n * 64 <= t + 1.5) continue;
                    int alpha = 45 + (int)(70 * Math.Min(1, n));
                    int col = alpha << 24 | 0x5E3ED3;
                    px[cy * w + cx] = col;
                    if (n > .5 && cx + 1 < w) px[cy * w + cx + 1] = col;
                    if (n > .5 && cy + 1 < h) px[(cy + 1) * w + cx] = col;
                    if (n > .5 && cx + 1 < w && cy + 1 < h) px[(cy + 1) * w + cx + 1] = col;
                }
            var bmp = new Bitmap(w, h, PixelFormat.Format32bppArgb);
            BitmapData d = bmp.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.WriteOnly, PixelFormat.Format32bppArgb);
            Marshal.Copy(px, 0, d.Scan0, px.Length);
            bmp.UnlockBits(d);
            return bmp;
        }
    }
}
