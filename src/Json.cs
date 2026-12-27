using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text;

namespace VantixDelay
{
    /// <summary>Tiny JSON reader/writer. Avoids loading System.Web.Extensions just for a config file.</summary>
    static class Json
    {
        public static Dictionary<string, object> ParseObject(string s)
        {
            int p = 0;
            var d = ReadValue(s, ref p, 0) as Dictionary<string, object>;
            Skip(s, ref p);
            if (d == null || p != s.Length) throw new FormatException("Expected a JSON object");
            return d;
        }

        static void Skip(string s, ref int p)
        {
            while (p < s.Length && (s[p] == ' ' || s[p] == '\n' || s[p] == '\r' || s[p] == '\t' || s[p] == '\uFEFF')) p++;
        }

        static object ReadValue(string s, ref int p, int depth)
        {
            if (depth > 32) throw new FormatException("JSON is nested too deeply");
            Skip(s, ref p);
            if (p >= s.Length) throw new FormatException("Unexpected end of JSON");
            char c = s[p];
            if (c == '{')
            {
                var d = new Dictionary<string, object>();
                p++; Skip(s, ref p);
                if (p < s.Length && s[p] == '}') { p++; return d; }
                while (true)
                {
                    Skip(s, ref p);
                    string k = ReadString(s, ref p);
                    Expect(s, ref p, ':');
                    d[k] = ReadValue(s, ref p, depth + 1);
                    Skip(s, ref p);
                    if (p < s.Length && s[p] == ',') { p++; continue; }
                    Expect(s, ref p, '}');
                    return d;
                }
            }
            if (c == '[')
            {
                var l = new List<object>();
                p++; Skip(s, ref p);
                if (p < s.Length && s[p] == ']') { p++; return l; }
                while (true)
                {
                    l.Add(ReadValue(s, ref p, depth + 1));
                    Skip(s, ref p);
                    if (p < s.Length && s[p] == ',') { p++; continue; }
                    Expect(s, ref p, ']');
                    return l;
                }
            }
            if (c == '"') return ReadString(s, ref p);
            if (Word(s, ref p, "true")) return true;
            if (Word(s, ref p, "false")) return false;
            if (Word(s, ref p, "null")) return null;
            int st = p;
            while (p < s.Length && "+-0123456789.eE".IndexOf(s[p]) >= 0) p++;
            double v;
            if (!double.TryParse(s.Substring(st, p - st), NumberStyles.Float, CultureInfo.InvariantCulture, out v))
                throw new FormatException("Invalid JSON near position " + st);
            return v;
        }

        static bool Word(string s, ref int p, string w)
        {
            if (string.CompareOrdinal(s, p, w, 0, w.Length) != 0) return false;
            p += w.Length;
            return true;
        }

        static void Expect(string s, ref int p, char c)
        {
            Skip(s, ref p);
            if (p >= s.Length || s[p] != c) throw new FormatException("Expected '" + c + "' at position " + p);
            p++;
        }

        static string ReadString(string s, ref int p)
        {
            if (p >= s.Length || s[p] != '"') throw new FormatException("Expected a string at position " + p);
            p++;
            var sb = new StringBuilder();
            while (true)
            {
                if (p >= s.Length) throw new FormatException("Unterminated string");
                char c = s[p++];
                if (c == '"') return sb.ToString();
                if (c != '\\') { sb.Append(c); continue; }
                if (p >= s.Length) throw new FormatException("Unterminated string");
                c = s[p++];
                switch (c)
                {
                    case 'n': sb.Append('\n'); break;
                    case 'r': sb.Append('\r'); break;
                    case 't': sb.Append('\t'); break;
                    case 'b': sb.Append('\b'); break;
                    case 'f': sb.Append('\f'); break;
                    case 'u':
                        if (p + 4 > s.Length) throw new FormatException("Bad unicode escape");
                        sb.Append((char)int.Parse(s.Substring(p, 4), NumberStyles.HexNumber, CultureInfo.InvariantCulture));
                        p += 4; break;
                    default: sb.Append(c); break;
                }
            }
        }

        public static string Write(object o)
        {
            var sb = new StringBuilder();
            Write(sb, o, -1);
            return sb.ToString();
        }

        public static string WritePretty(object o)
        {
            var sb = new StringBuilder();
            Write(sb, o, 0);
            return sb.ToString();
        }

        static void Line(StringBuilder sb, int ind)
        {
            if (ind >= 0) sb.Append("\r\n").Append(' ', ind * 2);
        }

        static void Write(StringBuilder sb, object o, int ind)
        {
            int next = ind < 0 ? -1 : ind + 1;
            if (o == null) { sb.Append("null"); return; }
            if (o is bool) { sb.Append((bool)o ? "true" : "false"); return; }
            var str = o as string;
            if (str != null) { WriteString(sb, str); return; }
            var d = o as Dictionary<string, object>;
            if (d != null)
            {
                sb.Append('{');
                bool first = true;
                foreach (var kv in d)
                {
                    if (!first) sb.Append(',');
                    first = false;
                    Line(sb, next);
                    WriteString(sb, kv.Key);
                    sb.Append(ind < 0 ? ":" : ": ");
                    Write(sb, kv.Value, next);
                }
                if (!first) Line(sb, ind);
                sb.Append('}');
                return;
            }
            var l = o as List<object>;
            if (l != null)
            {
                sb.Append('[');
                for (int i = 0; i < l.Count; i++)
                {
                    if (i > 0) sb.Append(',');
                    Line(sb, next);
                    Write(sb, l[i], next);
                }
                if (l.Count > 0) Line(sb, ind);
                sb.Append(']');
                return;
            }
            sb.Append(Convert.ToString(o, CultureInfo.InvariantCulture));
        }

        static void WriteString(StringBuilder sb, string s)
        {
            sb.Append('"');
            foreach (char c in s)
            {
                if (c == '"' || c == '\\') sb.Append('\\').Append(c);
                else if (c < 32 || c == '<' || c == '\u2028' || c == '\u2029') sb.Append("\\u").Append(((int)c).ToString("x4"));
                else sb.Append(c);
            }
            sb.Append('"');
        }

        public static string Str(Dictionary<string, object> d, string k, string def)
        {
            object v;
            return d.TryGetValue(k, out v) && v is string ? (string)v : def;
        }

        public static int Int(Dictionary<string, object> d, string k, int def)
        {
            object v;
            if (!d.TryGetValue(k, out v) || !(v is double)) return def;
            double n = (double)v;
            return n >= int.MinValue && n <= int.MaxValue ? (int)n : def;
        }

        public static bool Bool(Dictionary<string, object> d, string k, bool def)
        {
            object v;
            return d.TryGetValue(k, out v) && v is bool ? (bool)v : def;
        }
    }
}
