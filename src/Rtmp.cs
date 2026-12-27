using System;
using System.Collections.Generic;
using System.IO;
using System.Text;

namespace VantixDelay
{
    sealed class ByteBuf
    {
        public byte[] A;
        public int N;
        public ByteBuf(int cap) { A = new byte[cap]; }

        public void Ensure(int n)
        {
            if (N + n > A.Length) Array.Resize(ref A, Math.Max(A.Length * 2, N + n));
        }
        public ByteBuf U8(int v) { Ensure(1); A[N++] = (byte)v; return this; }
        public ByteBuf U16(int v) { return U8(v >> 8).U8(v); }
        public ByteBuf U24(int v) { return U8(v >> 16).U16(v); }
        public ByteBuf U32(long v) { return U16((int)(v >> 16) & 0xFFFF).U16((int)v & 0xFFFF); }
        public ByteBuf Raw(byte[] s, int off, int n) { Ensure(n); Buffer.BlockCopy(s, off, A, N, n); N += n; return this; }
        public byte[] ToArray() { var r = new byte[N]; Buffer.BlockCopy(A, 0, r, 0, N); return r; }

        // AMF0
        ByteBuf Utf(string s) { byte[] b = Encoding.UTF8.GetBytes(s); return U16(b.Length).Raw(b, 0, b.Length); }
        public ByteBuf Num(double v)
        {
            byte[] b = BitConverter.GetBytes(v);
            Array.Reverse(b);
            return U8(0).Raw(b, 0, 8);
        }
        public ByteBuf Str(string s) { return U8(2).Utf(s); }
        public ByteBuf Null() { return U8(5); }
        public ByteBuf Obj() { return U8(3); }
        public ByteBuf Prop(string k) { return Utf(k); }
        public ByteBuf EndObj() { return U24(9); }
    }

    static class Amf0
    {
        public static List<object> Decode(byte[] a, int p, int end)
        {
            var r = new List<object>();
            // An unknown trailing type ends the list; commands only need their leading values.
            while (p < end) { object v; if (!Read(a, ref p, end, out v, 0)) break; r.Add(v); }
            return r;
        }

        static string Utf(byte[] a, ref int p, int end, int lenBytes)
        {
            if (p + lenBytes > end) throw new InvalidDataException("Bad AMF string");
            int n = 0;
            for (int i = 0; i < lenBytes; i++) n = n << 8 | a[p++];
            if (n < 0 || n > end - p) throw new InvalidDataException("Bad AMF string");
            string s = Encoding.UTF8.GetString(a, p, n);
            p += n;
            return s;
        }

        static bool Read(byte[] a, ref int p, int end, out object v, int depth)
        {
            v = null;
            if (depth > 16) return false;
            switch (a[p++])
            {
                case 0:
                    if (p + 8 > end) return false;
                    var b = new byte[8];
                    for (int i = 0; i < 8; i++) b[7 - i] = a[p + i];
                    p += 8; v = BitConverter.ToDouble(b, 0); return true;
                case 1: if (p >= end) return false; v = a[p++] != 0; return true;
                case 2: v = Utf(a, ref p, end, 2); return true;
                case 12: v = Utf(a, ref p, end, 4); return true;
                case 5: case 6: return true;
                case 8: p += 4; goto case 3;
                case 3:
                    var d = new Dictionary<string, object>();
                    while (p + 3 <= end)
                    {
                        if (a[p] == 0 && a[p + 1] == 0 && a[p + 2] == 9) { p += 3; break; }
                        string k = Utf(a, ref p, end, 2);
                        object x;
                        if (p >= end || !Read(a, ref p, end, out x, depth + 1)) return false;
                        d[k] = x;
                    }
                    v = d; return true;
                case 10:
                    if (p + 4 > end) return false;
                    int n = a[p] << 24 | a[p + 1] << 16 | a[p + 2] << 8 | a[p + 3];
                    p += 4;
                    var l = new List<object>();
                    for (int i = 0; i < n; i++) { object x; if (p >= end || !Read(a, ref p, end, out x, depth + 1)) return false; l.Add(x); }
                    v = l; return true;
                case 11: p += 10; return p <= end;
                default: return false;
            }
        }
    }

    sealed class RtmpMessage
    {
        public byte Type;
        public long Ts;
        public byte[] Data; // valid until the next Read()
        public int Len;
    }

    /// <summary>RTMP chunk-stream framing shared by the ingest server and the outgoing client.</summary>
    sealed class RtmpConn
    {
        sealed class ChunkState { public long Ts, Delta; public int Len, Got; public byte Type; public bool Ext; public byte[] Buf = new byte[256]; }

        public const int OutChunk = 4096;
        readonly Stream s;
        readonly byte[] rb = new byte[32768];
        int rp, rn, inChunk = 128;
        long bytesIn, acked, ackWindow = 2500000;
        readonly Dictionary<int, ChunkState> chunks = new Dictionary<int, ChunkState>();
        readonly RtmpMessage msg = new RtmpMessage();
        readonly object writeLock = new object();

        public RtmpConn(Stream s) { this.s = s; }

        int Byte()
        {
            if (rp == rn) Fill();
            return rb[rp++];
        }

        void Fill()
        {
            rn = s.Read(rb, 0, rb.Length);
            rp = 0;
            if (rn <= 0) { rn = 0; throw new EndOfStreamException("Connection closed"); }
            bytesIn += rn;
            if (bytesIn - acked >= ackWindow / 2)
            {
                acked = bytesIn;
                Control(3, new ByteBuf(4).U32(bytesIn & 0xFFFFFFFFL));
            }
        }

        void Bytes(byte[] d, int off, int n)
        {
            while (n > 0)
            {
                if (rp == rn) Fill();
                int c = Math.Min(n, rn - rp);
                Buffer.BlockCopy(rb, rp, d, off, c);
                rp += c; off += c; n -= c;
            }
        }

        int U24() { int a = Byte(), b = Byte(), c = Byte(); return a << 16 | b << 8 | c; }
        long U32() { long a = Byte(); return a << 24 | (uint)U24(); }

        public void ServerHandshake()
        {
            if (Byte() != 3) throw new InvalidDataException("Not an RTMP client");
            var c1 = new byte[1536];
            Bytes(c1, 0, 1536);
            var o = new byte[1 + 1536 * 2];
            o[0] = 3;
            new Random().NextBytes(o);
            o[0] = 3;
            for (int i = 1; i < 9; i++) o[i] = 0;
            Buffer.BlockCopy(c1, 0, o, 1537, 1536);
            Write(o, o.Length);
            Bytes(c1, 0, 1536);
        }

        public void ClientHandshake()
        {
            var c = new byte[1537];
            new Random().NextBytes(c);
            c[0] = 3;
            for (int i = 1; i < 9; i++) c[i] = 0;
            Write(c, c.Length);
            if (Byte() != 3) throw new InvalidDataException("The server does not speak RTMP");
            var s1 = new byte[1536];
            Bytes(s1, 0, 1536);
            Write(s1, 1536);
            Bytes(s1, 0, 1536);
        }

        public void Write(byte[] a, int n)
        {
            lock (writeLock) { s.Write(a, 0, n); s.Flush(); }
        }

        /// <summary>Appends one complete message, split into chunks, to a buffer.</summary>
        public static void Frame(ByteBuf o, int csid, int type, long ts, int streamId, byte[] d, int off, int len, int chunk)
        {
            ts &= 0xFFFFFFFFL;
            bool ext = ts >= 0xFFFFFF;
            o.U8(csid).U24(ext ? 0xFFFFFF : (int)ts).U24(len).U8(type);
            o.U8(streamId).U8(streamId >> 8).U8(streamId >> 16).U8(streamId >> 24);
            if (ext) o.U32(ts);
            while (true)
            {
                int n = Math.Min(len, chunk);
                o.Raw(d, off, n);
                off += n; len -= n;
                if (len <= 0) return;
                o.U8(0xC0 | csid);
                if (ext) o.U32(ts);
            }
        }

        int outChunk = 128;

        public void Send(int csid, int type, int streamId, ByteBuf body)
        {
            var o = new ByteBuf(body.N + 64);
            Frame(o, csid, type, 0, streamId, body.A, 0, body.N, outChunk);
            Write(o.A, o.N);
        }

        public void Command(int streamId, ByteBuf body) { Send(streamId == 0 ? 3 : 5, 20, streamId, body); }
        public void Control(int type, ByteBuf body) { Send(2, type, 0, body); }

        public void UseLargeChunks()
        {
            Control(1, new ByteBuf(4).U32(OutChunk));
            outChunk = OutChunk;
        }

        /// <summary>Returns the next non-control message.</summary>
        public RtmpMessage Read()
        {
            while (true)
            {
                int b = Byte(), fmt = b >> 6, id = b & 63;
                if (id == 0) id = Byte() + 64;
                else if (id == 1) { id = Byte() + 64; id += Byte() * 256; }
                ChunkState c;
                if (!chunks.TryGetValue(id, out c))
                {
                    if (fmt != 0 && fmt != 1) throw new InvalidDataException("RTMP stream is out of sync");
                    if (chunks.Count >= 64) throw new InvalidDataException("Too many RTMP chunk streams");
                    chunks[id] = c = new ChunkState();
                }
                if (fmt < 3)
                {
                    long t = U24();
                    if (fmt < 2) { c.Len = U24(); c.Type = (byte)Byte(); c.Got = 0; }
                    if (fmt == 0) { Byte(); Byte(); Byte(); Byte(); }
                    c.Ext = t == 0xFFFFFF;
                    if (c.Ext) t = U32();
                    c.Delta = t;
                    c.Ts = fmt == 0 ? t : c.Ts + t;
                }
                else
                {
                    if (c.Ext) U32();
                    if (c.Got == 0) c.Ts += c.Delta;
                }
                if (c.Buf.Length < c.Len)
                {
                    // Grow with received data so a bogus length cannot reserve memory by itself.
                    int want = Math.Min(c.Len, Math.Max(c.Got + inChunk, c.Buf.Length * 2));
                    if (c.Buf.Length < want) Array.Resize(ref c.Buf, want);
                }
                int n = Math.Min(inChunk, c.Len - c.Got);
                Bytes(c.Buf, c.Got, n);
                c.Got += n;
                if (c.Got < c.Len) continue;
                c.Got = 0;
                if (c.Type >= 1 && c.Type <= 6) { HandleControl(c); continue; }
                msg.Type = c.Type; msg.Ts = c.Ts; msg.Data = c.Buf; msg.Len = c.Len;
                return msg;
            }
        }

        void HandleControl(ChunkState c)
        {
            byte[] a = c.Buf;
            long v = c.Len >= 4 ? (long)a[0] << 24 | (uint)(a[1] << 16 | a[2] << 8 | a[3]) : 0;
            if (c.Type == 1 && c.Len >= 4)
            {
                if (v < 1 || v > 0xFFFFFF) throw new InvalidDataException("Bad RTMP chunk size");
                inChunk = (int)v;
            }
            else if (c.Type == 2 && c.Len >= 4)
            {
                ChunkState x;
                if (chunks.TryGetValue((int)v, out x)) x.Got = 0;
            }
            else if (c.Type == 5 && v > 0) ackWindow = v;
            else if (c.Type == 4 && c.Len >= 6 && a[0] == 0 && a[1] == 6) // ping request
                Control(4, new ByteBuf(6).U16(7).Raw(a, 2, 4));
        }
    }
}
