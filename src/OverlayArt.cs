using System;
using System.Drawing;
using System.Drawing.Drawing2D;

namespace LightDelay
{
    /// <summary>Draws the overlay's badge and popup inside the app. Keep the look in step with web/overlay.html.</summary>
    static class OverlayArt
    {
        const string RadioArcs = "M8.5 3C3 13 3 25 8.5 35M19 9C15 15 15 23 19 29M48 9C52 15 52 23 48 29M58.5 3C64 13 64 25 58.5 35";
        const string BoltLine = "M13 2L3 14h9l-1 8L21 10h-9z";
        static readonly int[] Rgb = { 0xDC524E, 0xE97B34, 0xE2B541, 0x93C941, 0x5DC269, 0x57B5A7, 0x51B3CD, 0x4F81EF, 0x6466E8, 0x8A5CF6, 0xDB5597, 0xF4F4F6 };

        public static Color Accent(string name) { return Hex(Rgb[Math.Max(0, Array.IndexOf(Config.Accents, name))]); }
        static Color Hex(int v) { return Color.FromArgb(255, v >> 16 & 255, v >> 8 & 255, v & 255); }
        static bool Light(string theme) { return theme == "light" || theme == "light-glass"; }

        static Color Tint(Config c, bool live)
        {
            if (live && c.OverlayLiveGreen) return Hex(0x22B573);
            return Light(c.OverlayTheme) && c.OverlayAccent == "white" ? Hex(0x1A1A1E) : Accent(c.OverlayAccent);
        }

        static Color Face(Painter p, string theme, Color acc, RectangleF r, float rad, float k)
        {
            Color bg = Hex(0x101216), line = Hex(0x2C2E31), edge = acc, fg = Color.White;
            float b = 4, l = 11, u = 4;
            switch (theme)
            {
                case "light": bg = Hex(0xF2F2F4); fg = Hex(0x1A1A1E); b = l = u = 0; break;
                case "dark-glass": bg = Color.FromArgb(209, 52, 52, 57); edge = line = Color.FromArgb(51, 255, 255, 255); l = 4; break;
                case "light-glass": bg = Color.FromArgb(214, 205, 205, 210); fg = Hex(0x050505); edge = line = Hex(0xE1E0E3); l = 4; break;
                case "minimalist": bg = Color.FromArgb(240, 3, 3, 6); line = Hex(0x3C3A41); l = 4; edge = Color.FromArgb((acc.R * 3 + 255) / 4, (acc.G * 3 + 255) / 4, (acc.B * 3 + 255) / 4); break;
                case "outline": bg = Hex(0x0C0E12); line = acc; l = 4; u = 14; break;
            }
            b *= k; l *= k; u *= k; rad *= k;
            GraphicsState st = p.G.Save();
            using (GraphicsPath shape = Rounded(r, rad)) p.G.SetClip(shape, CombineMode.Intersect);
            using (var f = new SolidBrush(bg)) p.G.FillRectangle(f, r);
            if (b > 0)
            {
                using (var ring = new GraphicsPath())
                using (var f = new SolidBrush(line))
                {
                    ring.AddRectangle(r);
                    using (GraphicsPath hole = Rounded(new RectangleF(r.X + l, r.Y + b, r.Width - l - b, r.Height - b - u), Math.Max(0, rad - b))) ring.AddPath(hole, false);
                    p.G.FillPath(f, ring);
                    // The left edge carries the accent and ends halfway round the corners, as a CSS border does.
                    p.G.SetClip(new RectangleF(r.X, r.Y + rad * .3f, Math.Max(l, rad * .5f), r.Height - rad * .6f), CombineMode.Intersect);
                    f.Color = edge;
                    p.G.FillPath(f, ring);
                }
            }
            p.G.Restore(st);
            return fg;
        }

        static GraphicsPath Rounded(RectangleF r, float rad)
        {
            if (rad >= .5f) return Painter.Round(r, rad);
            var p = new GraphicsPath();
            p.AddRectangle(r);
            return p;
        }

        static void Stroke(Painter p, string d, float x, float y, float k, float width, Color c)
        {
            GraphicsState st = p.G.Save();
            p.G.TranslateTransform(x, y);
            p.G.ScaleTransform(k, k);
            using (var pen = new Pen(c, width) { LineJoin = LineJoin.Round, StartCap = LineCap.Round, EndCap = LineCap.Round }) p.G.DrawPath(pen, Icons.Parse(d));
            p.G.Restore(st);
        }

        /// <summary>k = 1 draws the badge 124 units high. ax and ay (0, 0.5 or 1) say which point of the badge sits at x, y.</summary>
        public static void Badge(Painter p, Config c, string theme, string text, bool live, float radius, float x, float y, float ax, float ay, float k)
        {
            Color acc = Tint(c, live);
            float icon = !c.OverlayIcon ? 0 : c.OverlayIconMinimal ? 20 : 50, gap = icon > 0 ? 19 : 0;
            float w = (116 + icon + gap) * k + p.Measure(text, 47 * k, W.Bold), h = 124 * k;
            var r = new RectangleF(x - w * ax, y - h * ay, w, h);
            Color fg = Face(p, theme, acc, r, radius * .5f, k), ic = c.OverlayIconMatch ? fg : acc;
            float ix = r.X + 58 * k, cy = r.Y + h / 2 - (theme == "outline" ? 5 * k : 0);
            if (icon == 20) p.Dot(ix + 10 * k, cy, 10 * k, ic);
            else if (icon > 0)
            {
                float s = k * 50 / 67;
                Stroke(p, RadioArcs, ix, cy - 19 * s, s, 6, ic);
                p.Dot(ix + 33.5f * s, cy, 6.5f * s, ic);
            }
            p.Text(text, ix + (icon + gap) * k, cy, 47 * k, W.Bold, fg);
        }

        public static void Popup(Painter p, Config c, string title, string sub, bool live, float cx, float cy, float k)
        {
            Color acc = Tint(c, live);
            float w = Math.Max(456 * k, p.Measure(title, 46 * k, W.Bold) + 112 * k), h = 340 * k;
            var r = new RectangleF(cx - w / 2, cy - h / 2, w, h);
            Color fg = Face(p, c.OverlayTheme, acc, r, c.OverlayRadius * .5f, k);
            Stroke(p, live ? BoltLine : Icons.Clock, cx - 30 * k, cy - 92 * k, k * 60 / 24, 1.9f, acc);
            p.Text(title, cx, cy + 22 * k, 46 * k, W.Bold, acc, 0);
            p.Text(sub, cx, cy + 74 * k, 23 * k, W.Regular, Color.FromArgb(217, fg), 0);
        }
    }
}
