using System;
using System.Collections.Generic;
using System.IO;
using System.Net.Security;
using System.Net.Sockets;
using System.Security.Authentication;
using System.Threading;

namespace VantixDelay
{
    /// <summary>
    /// Sends one session to one platform, <see cref="Applied"/> milliseconds behind live.
    ///
    /// Changing delay never pauses the upstream connection. The read cursor jumps to the keyframe that is
    /// exactly the new delay old, and outgoing timestamps are "capture time + delay", so the timeline the
    /// platform sees never drifts, however often you switch.
    ///
    /// The join is made by those timestamps, not by when data happened to arrive: the old position plays up to
    /// the moment the new keyframe takes over, so no frame is sent twice for one moment and none is missing.
    /// What cannot line up exactly (sound packets, a late keyframe) is shifted by a few milliseconds and eased back.
    /// </summary>
    sealed class Output
    {
        readonly Engine engine;
        readonly Session session;
        readonly MediaBuffer buf;
        readonly SegmentCache cache = new SegmentCache();
        readonly AutoResetEvent wake = new AutoResetEvent(false);
        readonly ManualResetEvent stopEvent = new ManualResetEvent(false);
        volatile bool stop, broken, hungry;
        string brokenReason;
        TcpClient tcp;

        public readonly string Id;
        readonly string url, key, platform;
        readonly bool vod; // only Twitch knows what to do with the VOD sound track

        // Guarded by engine.Gate
        public long Applied, Target;
        long requestedAt, scan, switchIndex = -1;
        bool started;
        public string State = "connecting", Error = "";
        public long BytesOut;

        public Output(Engine e, Session s, Destination d, long target)
        {
            engine = e; session = s; buf = s.Buf;
            Id = d.Id; url = d.Url; platform = d.Platform;
            key = d.Key.Length > 0 ? d.Key : s.Key;
            Applied = Target = target;
            vod = platform == "twitch" || url.IndexOf(".twitch.tv", StringComparison.OrdinalIgnoreCase) > 0;
        }

        public bool Matches(Destination d) { return d.Url == url && (d.Key.Length > 0 ? d.Key : session.Key) == key; }

        public void Start()
        {
            new Thread(Run, 256 * 1024) { IsBackground = true, Name = "out-" + Id }.Start();
        }

        /// <summary>Called with the gate held.</summary>
        public void Retarget(long ms)
        {
            if (Target == ms) return;
            Target = ms;
            if (!started) Applied = ms;
            requestedAt = Clock.Now + 150; // time to see the join coming and stop at the right frame

            scan = buf.First;
            switchIndex = -1;
            wake.Set();
        }

        public void Stop()
        {
            stop = true;
            stopEvent.Set();
            wake.Set();
            TcpClient t = tcp;
            if (t != null) t.Close();
        }

        /// <summary>Called with the gate held whenever new media arrived or the session ended.</summary>
        public void OnMedia() { if (hungry) { hungry = false; wake.Set(); } }

        /// <summary>Milliseconds until the requested delay is reached, or 0. Gate held.</summary>
        public long Remaining(long now)
        {
            if (!started)
            {
                long k = buf.FindKey(buf.First, 0);
                return Applied == 0 ? 0 : k < 0 ? Applied : Math.Max(0, buf[k].At + Applied - now);
            }
            if (Target <= Applied) return 0;
            long i = switchIndex >= buf.First ? switchIndex : buf.FindKey(scan, requestedAt - Target);
            return i < 0 ? Target : Math.Max(0, buf[i].At + Target - now);
        }

        public bool Started { get { return started; } }

        void SetState(string s, string err)
        {
            lock (engine.Gate) { State = s; Error = err; }
            engine.RaiseChanged();
        }

        void Run()
        {
            int backoff = 1000;
            while (!stop)
            {
                RtmpConn conn = null;
                long connectedAt = 0;
                try
                {
                    if (!WaitForFirstKeyframe()) break;
                    if (key.Length == 0 && platform != "custom") throw new InvalidDataException("No stream key. Paste your platform key in Setup.");
                    SetState("connecting", "");
                    conn = Connect();
                    connectedAt = Clock.Now;
                    SetState("live", "");
                    Pump(conn);
                    if (!stop)
                    {
                        conn.Command(0, new ByteBuf(64).Str("FCUnpublish").Num(6).Null().Str(key));
                        conn.Command(0, new ByteBuf(64).Str("deleteStream").Num(7).Null().Num(streamId));
                    }
                    break;
                }
                catch (Exception e)
                {
                    if (stop) break;
                    if (connectedAt > 0 && Clock.Now - connectedAt > 30000) backoff = 1000;
                    lock (engine.Gate) started = false;
                    SetState("error", brokenReason ?? Describe(e));
                }
                finally { if (tcp != null) tcp.Close(); tcp = null; }
                stopEvent.WaitOne(backoff);
                backoff = Math.Min(backoff * 2, 15000);
            }
            engine.OutputDone(session, this);
        }

        static string Describe(Exception e)
        {
            var io = e as IOException;
            if (io != null && io.InnerException is SocketException) e = io.InnerException;
            var se = e as SocketException;
            if (se != null)
            {
                if (se.SocketErrorCode == SocketError.HostNotFound || se.SocketErrorCode == SocketError.NoData) return "Server not found. Check the URL.";
                if (se.SocketErrorCode == SocketError.ConnectionRefused) return "Connection refused by the server.";
                if (se.SocketErrorCode == SocketError.TimedOut) return "The server did not respond.";
            }
            if (e is EndOfStreamException || e is ObjectDisposedException) return "The server closed the connection. Check the stream key.";
            return e.Message;
        }

        /// <summary>Waits until there is something due to send. Returns false when there never will be.</summary>
        bool WaitForFirstKeyframe()
        {
            while (!stop)
            {
                long wait = 1000;
                lock (engine.Gate)
                {
                    long now = Clock.Now;
                    long k = buf.FindKey(buf.First, 0);
                    if (session.Ended && (k < 0 || now > session.EndedAt + Applied)) return false;
                    if (k >= 0)
                    {
                        // Connect slightly early so a delayed start begins on time.
                        wait = buf[k].At + Applied - 1500 - now;
                        if (Applied == 0 || wait <= 0) return true;
                    }
                    else hungry = true;
                    if (State != "waiting") { State = "waiting"; }
                }
                wake.WaitOne((int)Math.Min(wait, 60000));
            }
            return false;
        }

        double streamId;

        RtmpConn Connect()
        {
            RtmpUrl u = RtmpUrl.Parse(url);
            broken = false;
            brokenReason = null;
            var t = new TcpClient { NoDelay = true, SendTimeout = 10000, ReceiveTimeout = 10000 };
            tcp = t;
            if (stop) throw new OperationCanceledException();
            IAsyncResult ar = t.BeginConnect(u.Host, u.Port, null, null);
            using (WaitHandle h = ar.AsyncWaitHandle)
            {
                if (!h.WaitOne(10000)) { t.Close(); throw new SocketException((int)SocketError.TimedOut); }
                t.EndConnect(ar);
            }
            Stream s = t.GetStream();
            if (u.Tls)
            {
                var ssl = new SslStream(s, false);
                ssl.AuthenticateAsClient(u.Host, null, SslProtocols.Tls12, false);
                s = ssl;
            }
            var c = new RtmpConn(s);
            c.ClientHandshake();
            c.UseLargeChunks();
            var o = new ByteBuf(512).Str("connect").Num(1).Obj()
                .Prop("app").Str(u.App).Prop("type").Str("nonprivate")
                .Prop("flashVer").Str("FMLE/3.0 (compatible; VantixDelay)")
                .Prop("tcUrl").Str(u.TcUrl);
            if (session.Enhanced)
            {
                o.Prop("fourCcList").U8(10).U32(3).Str("hvc1").Str("av01").Str("vp09");
            }
            c.Command(0, o.EndObj());
            AwaitResult(c, 1, "The server refused the connection");
            c.Command(0, new ByteBuf(64).Str("releaseStream").Num(2).Null().Str(key));
            c.Command(0, new ByteBuf(64).Str("FCPublish").Num(3).Null().Str(key));
            c.Command(0, new ByteBuf(64).Str("createStream").Num(4).Null());
            List<object> r = AwaitResult(c, 4, "The server refused to create a stream");
            streamId = r.Count > 3 && r[3] is double ? (double)r[3] : 1;
            c.Command((int)streamId, new ByteBuf(128).Str("publish").Num(5).Null().Str(key).Str("live"));
            while (true)
            {
                List<object> m = NextCommand(c);
                if (m[0] as string != "onStatus") continue;
                string code = StatusField(m, "code");
                if (code == "NetStream.Publish.Start") break;
                if (StatusField(m, "level") == "error") throw new InvalidDataException(StatusText(m, "The server rejected the stream key"));
            }
            t.ReceiveTimeout = 0;
            new Thread(delegate() { Drain(c); }, 128 * 1024) { IsBackground = true, Name = "in-" + Id }.Start();
            return c;
        }

        static List<object> NextCommand(RtmpConn c)
        {
            while (true)
            {
                RtmpMessage m = c.Read();
                if (m.Type != 20 && m.Type != 17) continue;
                List<object> l = Amf0.Decode(m.Data, m.Type == 17 ? 1 : 0, m.Len);
                if (l.Count > 0) return l;
            }
        }

        static List<object> AwaitResult(RtmpConn c, double tx, string error)
        {
            while (true)
            {
                List<object> m = NextCommand(c);
                if (m.Count < 2 || !(m[1] is double) || (double)m[1] != tx) continue;
                if (m[0] as string == "_result") return m;
                if (m[0] as string == "_error") throw new InvalidDataException(StatusText(m, error));
            }
        }

        static string StatusField(List<object> m, string k)
        {
            var d = m.Count > 3 ? m[3] as Dictionary<string, object> : null;
            object v;
            return d != null && d.TryGetValue(k, out v) ? v as string ?? "" : "";
        }

        static string StatusText(List<object> m, string def)
        {
            string s = StatusField(m, "description");
            if (s.Length == 0) s = StatusField(m, "code");
            return s.Length == 0 ? def : def + ": " + (s.Length > 160 ? s.Substring(0, 160) : s);
        }

        /// <summary>Blocks on the server's replies: answers pings, notices disconnects and rejections.</summary>
        void Drain(RtmpConn c)
        {
            string reason = null;
            try
            {
                while (true)
                {
                    List<object> m = NextCommand(c);
                    if (m[0] as string == "onStatus" && StatusField(m, "level") == "error") { reason = StatusText(m, "The server stopped the stream"); break; }
                }
            }
            catch (Exception) { /* the connection is gone; Pump reports it */ }
            brokenReason = reason;
            broken = true;
            wake.Set();
        }

        void Pump(RtmpConn c)
        {
            var o = new ByteBuf(65536);
            int sid = (int)streamId;
            long cursor = -1, baseTs = 0, lastVideo = -1, lastShown = -1;
            // Sound is kept per track: 0 is what viewers hear, 1 is the Twitch VOD.
            long[] lastSound = { -1, -1 }, soundShift = { 0, 0 };
            bool[] joinSound = { false, false };
            long slip = 0, joinedAt = 0; // milliseconds added at the last join, easing back to 0
            bool dropVideo = false;
            double soundStep = 0;
            while (true)
            {
                long wait = 60000;
                bool switched = false, join = false;
                o.N = 0;
                if (broken) throw new EndOfStreamException();
                lock (engine.Gate)
                {
                    if (stop) return;
                    long now = Clock.Now;
                    if (cursor < 0)
                    {
                        long k = buf.LastKey(now - Applied);
                        if (k >= 0)
                        {
                            cursor = k;
                            baseTs = buf[k].Ts + Applied;
                            started = switched = true;
                            Header(o, 4, 18, sid, session.Meta);
                            Header(o, 6, 9, sid, session.VideoHeader);
                            Header(o, 4, 8, sid, session.AudioHeader);
                            if (vod) Header(o, 4, 8, sid, session.VodHeader);
                        }
                        else
                        {
                            k = buf.FindKey(buf.First, 0);
                            if (k < 0 && session.Ended) return;
                            if (k < 0) hungry = true; else wait = buf[k].At + Applied - now;
                        }
                    }
                    if (cursor >= 0)
                    {
                        if (Target != Applied)
                        {
                            if (session.Ended) { if (Target == 0) return; Target = Applied; }
                            else
                            {
                                if (switchIndex < buf.First)
                                {
                                    switchIndex = buf.FindKey(scan, requestedAt - Target);
                                    if (switchIndex < 0) scan = buf.Next;
                                }
                                if (switchIndex < 0) hungry = true;
                                else
                                {
                                    // The loop below joins at the right frame. This is only for an upload too far behind to get there.
                                    long due = buf[switchIndex].At + Target - now;
                                    if (due <= -600) join = true; else wait = Math.Min(wait, due + 600);
                                }
                            }
                        }
                        // Upload too slow, or trimmed past us: skip ahead to the newest frame that is due.
                        if (cursor < buf.First || (cursor < buf.Next && buf[cursor].At + Applied < now - 8000))
                        {
                            long k = buf.LastKey(now - Applied);
                            if (k > cursor) cursor = k;
                            else if (cursor < buf.First) cursor = buf.First;
                        }
                        while ((join || cursor < buf.Next) && o.N < 65536)
                        {
                            bool pending = Target != Applied && switchIndex >= buf.First;
                            if (join && !pending) { join = false; continue; }
                            Entry e = join ? new Entry() : buf[cursor];
                            long due = e.At + Applied - now;
                            // While delayed, wake about 25 times a second and send what is due in one write.
                            if (!join && due > 0) { wait = Math.Min(wait, Math.Max(due, 40)); break; }
                            long plain = e.Ts + Applied - baseTs, ts = plain + Ease(slip, plain - joinedAt);
                            if (pending)
                            {
                                Entry k = buf[switchIndex];
                                double step = buf.Spacing(9, switchIndex, 16);
                                long at = k.Ts + Target - baseTs;
                                if (join || ts >= at - step / 2)
                                {
                                    // Join here. If the old position already went past this moment, continue right after it.
                                    long late = lastVideo < 0 ? 0 : (long)Math.Ceiling(Math.Max(0, Math.Max(lastVideo + step - at, lastShown + step - at - k.Cts)));
                                    if (late < step / 2) late = 0;
                                    soundStep = buf.Spacing(8, switchIndex, 21.333);
                                    for (int n = 0; n < 2; n++) { joinSound[n] = lastSound[n] >= 0; soundShift[n] = 0; }
                                    slip = late;
                                    joinedAt = at;
                                    // Sound packets never line up with a frame. Fill the space with the sound from just before the new keyframe.
                                    for (long i = Math.Max(buf.First, switchIndex - 400); i < switchIndex; i++)
                                    {
                                        Entry a = buf[i];
                                        int n = a.Track;
                                        if (a.Type != 8 || n > 0 && !vod || lastSound[n] < 0) continue;
                                        long t = a.Ts + Target - baseTs + late;
                                        if (t < lastSound[n] + soundStep / 2) continue;
                                        if (joinSound[n] && Math.Abs(lastSound[n] + soundStep - t) <= soundStep * 1.5) soundShift[n] = (long)Math.Round(lastSound[n] + soundStep - t);
                                        joinSound[n] = false;
                                        lastSound[n] = Math.Max(lastSound[n], t + soundShift[n]);
                                        RtmpConn.Frame(o, 4, 8, lastSound[n], sid, buf.Payload(a, cache), a.Off, a.Len, RtmpConn.OutChunk);
                                    }
                                    cursor = switchIndex; Applied = Target; switchIndex = -1;
                                    switched = true; join = dropVideo = false;
                                    continue;
                                }
                                // With B-frames, a frame shown after the join may be next in line before it. Nothing sent so far needs it.
                                if (e.Type == 9 && ts + e.Cts >= at + k.Cts - step / 2) dropVideo = true;
                            }
                            else if (dropVideo && e.Type == 9 && e.Key) dropVideo = false; // changed again halfway: resume at a keyframe
                            cursor++;
                            if (e.Type == 9)
                            {
                                if (dropVideo) continue;
                                ts = Math.Max(lastVideo, ts);
                                lastVideo = ts;
                                lastShown = Math.Max(lastShown, ts + e.Cts);
                            }
                            else if (e.Type == 8)
                            {
                                int n = e.Track;
                                if (n > 0 && !vod) continue;
                                if (joinSound[n])
                                {
                                    double off = lastSound[n] + soundStep - ts;
                                    if (off > soundStep / 2) continue; // this moment was already heard
                                    joinSound[n] = false;
                                    if (Math.Abs(off) <= soundStep * 1.5) soundShift[n] = (long)Math.Round(off);
                                }
                                ts = Math.Max(lastSound[n], ts + Ease(soundShift[n], plain - joinedAt));
                                lastSound[n] = ts;
                            }
                            RtmpConn.Frame(o, e.Type == 9 ? 6 : 4, e.Type, ts, sid, buf.Payload(e, cache), e.Off, e.Len, RtmpConn.OutChunk);
                        }
                        if (cursor >= buf.Next)
                        {
                            if (session.Ended && o.N == 0) return;
                            hungry = true;
                        }
                    }
                    BytesOut += o.N;
                    engine.BytesOut += o.N;
                }
                if (switched) engine.RaiseChanged();
                if (o.N > 0)
                {
                    c.Write(o.A, o.N);
                    if (o.A.Length > 1 << 20) o.A = new byte[65536]; // don't hold on to a rare huge keyframe
                    continue;
                }
                wake.WaitOne((int)Math.Max(1, wait));
            }
        }

        /// <summary>Takes a shift back by 1 ms every 200 ms: too little to see or hear.</summary>
        static long Ease(long ms, long since)
        {
            long back = Math.Max(0, since / 200);
            return ms > 0 ? Math.Max(0, ms - back) : Math.Min(0, ms + back);
        }

        static void Header(ByteBuf o, int csid, int type, int sid, byte[] d)
        {
            if (d != null) RtmpConn.Frame(o, csid, type, 0, sid, d, 0, d.Length, RtmpConn.OutChunk);
        }
    }
}
