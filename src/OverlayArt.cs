using System;
using System.Drawing;
using System.Drawing.Drawing2D;

namespace VantixDelay
{
    /// <summary>Draws the overlay's pill inside the app. Keep the look in step with web/overlay.html.</summary>
    static class OverlayArt
    {
        const string RadioArcs = "M8.5 3C3 13 3 25 8.5 35M19 9C15 15 15 23 19 29M48 9C52 15 52 23 48 29M58.5 3C64 13 64 25 58.5 35";
        static readonly int[] Rgb = { 0xDC524E, 0xE97B34, 0xE2B541, 0x93C941, 0x5DC269, 0x57B5A7, 0x51B3CD, 0x4F81EF, 0x6466E8, 0x8A5CF6, 0xDB5597, 0xF4F4F6 };

        public static Color Accent(string name) { return Hex(Rgb[Math.Max(0, Array.IndexOf(Config.Accents, name))]); }
        static Color Hex(int v) { return Color.FromArgb(255, v >> 16 & 255, v >> 8 & 255, v & 255); }
        static bool Light(string theme) { return theme == "light" || theme == "light-glass"; }

        static Color Tint(Config c, bool live)
        {
            if (live && c.OverlayLiveGreen) return Hex(0x22B573);
            return Light(c.OverlayTheme) && c.OverlayAccent == "white" ? Hex(0x1A1A1E) : Accent(c.OverlayAccent);
        }

        static Color Face(Painter p, string theme, Color acc, RectangleF r, float rad, float k, float alpha)
        {
            Color bg = Color.FromArgb(204, 10, 10, 14), line = Color.Transparent, edge = acc, fg = Color.White;
            float b = 0, l = 0, u = 0;
            switch (theme)
            {
                case "light": bg = Hex(0xF6F6F8); fg = Hex(0x18181B); break;
                case "dark": bg = Hex(0x101216); l = 8; break;
                case "outline": line = acc; b = l = u = 4; break;
                case "dark-glass": bg = Color.FromArgb(184, 52, 52, 57); edge = line = Color.FromArgb(46, 255, 255, 255); b = l = u = 3; break;
                case "light-glass": bg = Color.FromArgb(204, 225, 225, 230); fg = Hex(0x09090B); edge = line = Color.FromArgb(178, 255, 255, 255); b = l = u = 3; break;
            }
            bg = Painter.Fade(bg, alpha); line = Painter.Fade(line, alpha); edge = Painter.Fade(edge, alpha); fg = Painter.Fade(fg, alpha);
            b *= k; l *= k; u *= k; rad *= k;
            GraphicsState st = p.G.Save();
            using (GraphicsPath shape = Rounded(r, rad)) p.G.SetClip(shape, CombineMode.Intersect);
            using (var f = new SolidBrush(bg)) p.G.FillRectangle(f, r);
            if (l > 0)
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

        /// <summary>k = 1 draws the pill 100 units high. ax and ay (0, 0.5 or 1) say which point of it sits at x, y.</summary>
        public static void Pill(Painter p, Config c, string theme, string text, bool live, float radius, float x, float y, float ax, float ay, float k, float alpha = 1)
        {
            Color acc = Tint(c, live);
            float icon = !c.OverlayIcon ? 0 : c.OverlayIconMinimal ? 20 : live ? 50 : 40, gap = icon > 0 ? 20 : 0;
            float w = (76 + icon + gap) * k + p.Measure(text, 42 * k, W.Semi), h = 100 * k;
            var r = new RectangleF(x - w * ax, y - h * ay, w, h);
            Color fg = Face(p, theme, acc, r, radius * .5f, k, alpha), ic = c.OverlayIconMatch ? fg : Painter.Fade(acc, alpha);
            float ix = r.X + 38 * k, cy = r.Y + h / 2;
            if (icon == 20) p.Dot(ix + 10 * k, cy, 10 * k, ic);
            else if (icon == 40) Stroke(p, Icons.Clock, ix, cy - 20 * k, k * 40 / 24, 2.4f, ic);
            else if (icon > 0)
            {
                float s = k * 50 / 67;
                Stroke(p, RadioArcs, ix, cy - 19 * s, s, 6, ic);
                p.Dot(ix + 33.5f * s, cy, 6.5f * s, ic);
            }
            p.Text(text, ix + (icon + gap) * k, cy, 42 * k, W.Semi, fg);
        }
    }
}
