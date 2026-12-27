using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Runtime;
using System.Threading;

namespace VantixDelay
{
    static class Clock
    {
        static readonly Stopwatch sw = Stopwatch.StartNew();
        public static long Now { get { return sw.ElapsedMilliseconds; } }
    }

    sealed class Session
    {
        public string Key;
        public long StartedAt, EndedAt;
        public MediaBuffer Buf;
        public byte[] Meta, VideoHeader, AudioHeader, VodHeader; // VodHeader: the sound track Twitch uses for the VOD
        public bool Ended, Enhanced, SawVideo;
        public readonly List<Output> Outputs = new List<Output>();
    }

    sealed class DestStatus
    {
        public string Id, Name, Platform, Url, State, Error;
        public bool HasKey, Enabled, Delayed;
        public int Current;
    }

    sealed class Snapshot
    {
        public string State, Mode, Error, Preview;
        public bool Streaming, VodTrack;
        public int Target, Current, Remaining, LastDelay, BufferSeconds, Buffered, StreamLag;
        public long Uptime, BytesIn, BytesOut;
        public List<DestStatus> Destinations = new List<DestStatus>();

        public Dictionary<string, object> ToJson(Config c)
        {
            var d = new Dictionary<string, object>();
            d["app"] = "VantixDelay"; d["version"] = App.Version;
            d["state"] = State; d["mode"] = Mode; d["error"] = Error; d["streaming"] = Streaming; d["vodTrack"] = VodTrack;
            d["target"] = Target; d["current"] = Current; d["remaining"] = Remaining; d["lastDelay"] = LastDelay; d["streamLag"] = StreamLag;
            d["bufferSeconds"] = BufferSeconds; d["buffered"] = Buffered;
            d["uptime"] = Uptime; d["bytesIn"] = BytesIn; d["bytesOut"] = BytesOut;
            var l = new List<object>();
            foreach (DestStatus x in Destinations)
            {
                var o = new Dictionary<string, object>();
                o["id"] = x.Id; o["name"] = x.Name; o["platform"] = x.Platform; o["url"] = x.Url;
                o["hasKey"] = x.HasKey; o["enabled"] = x.Enabled; o["delayed"] = x.Delayed;
                o["state"] = x.State; o["current"] = x.Current; o["error"] = x.Error;
                l.Add(o);
            }
            d["destinations"] = l;
            var ov = new Dictionary<string, object>();
            ov["theme"] = c.OverlayTheme; ov["position"] = c.OverlayPosition;
            ov["showLive"] = c.OverlayShowLive; ov["popup"] = c.OverlayPopup;
            ov["badge"] = c.OverlayBadge; ov["icon"] = c.OverlayIcon; ov["iconMinimal"] = c.OverlayIconMinimal; ov["iconMatch"] = c.OverlayIconMatch;
            ov["liveGreen"] = c.OverlayLiveGreen; ov["motion"] = c.OverlayMotion; ov["badgeSize"] = c.OverlayBadgeSize;
            ov["accent"] = c.OverlayAccent; ov["radius"] = c.OverlayRadius; ov["opacity"] = c.OverlayOpacity; ov["lang"] = c.Lang; ov["preview"] = Preview;
            d["overlay"] = ov;
            return d;
        }
    }

    sealed class Engine
    {
        public readonly object Gate = new object();
        public readonly Config Cfg;
        public event Action Changed;
        public long BytesOut;
        long bytesIn;
        int target;
        string preview = ""; // sample shown on the overlay while no stream runs: live, adding, delayed or nothing
        bool updating;
        long idleSince = -3600000;
        Session cur;
        TcpListener listener;
        string listenError = "";

        public Engine(Config c) { Cfg = c; }

        public void Start()
        {
            try
            {
                // Loopback only: nothing on the network can publish to or read from VantixDelay.
                listener = new TcpListener(IPAddress.Loopback, Cfg.RtmpPort);
                listener.ExclusiveAddressUse = true;
                listener.Start(4);
            }
            catch (SocketException)
            {
                listener = null;
                listenError = "Port " + Cfg.RtmpPort + " is already used by another program. Close it or change the RTMP port in Settings.";
                RaiseChanged();
                return;
            }
            new Thread(Accept, 128 * 1024) { IsBackground = true, Name = "rtmp" }.Start();
        }

        public bool Listening { get { return listener != null; } }
        public string ListenError { get { return listenError; } }

        public void RaiseChanged()
        {
            Action h = Changed;
            if (h != null) h();
        }

        void Accept()
        {
            while (true)
            {
                TcpClient t;
                try { t = listener.AcceptTcpClient(); }
                catch (SocketException) { Thread.Sleep(200); continue; }
                catch (ObjectDisposedException) { return; }
                new Thread(delegate() { Ingest(t); }, 256 * 1024) { IsBackground = true, Name = "ingest" }.Start();
            }
        }

        void Ingest(TcpClient t)
        {
            Session s = null;
            try
            {
                t.NoDelay = true;
                t.ReceiveBufferSize = 262144;
                t.ReceiveTimeout = 20000;
                t.SendTimeout = 10000;
                var c = new RtmpConn(t.GetStream());
                c.ServerHandshake();
                while (true)
                {
                    RtmpMessage m = c.Read();
                    if (m.Type == 20 || m.Type == 17)
                    {
                        List<object> a = Amf0.Decode(m.Data, m.Type == 17 ? 1 : 0, m.Len);
                        string cmd = a.Count > 0 ? a[0] as string : null;
                        double tx = a.Count > 1 && a[1] is double ? (double)a[1] : 0;
                        if (cmd == "connect")
                        {
                            c.Control(5, new ByteBuf(4).U32(2500000));
                            c.Control(6, new ByteBuf(5).U32(2500000).U8(2));
                            c.UseLargeChunks();
                            c.Command(0, new ByteBuf(256).Str("_result").Num(tx)
                                .Obj().Prop("fmsVer").Str("FMS/3,0,1,123").Prop("capabilities").Num(31).EndObj()
                                .Obj().Prop("level").Str("status").Prop("code").Str("NetConnection.Connect.Success")
                                .Prop("description").Str("Connection succeeded.").Prop("objectEncoding").Num(0).EndObj());
                        }
                        else if (cmd == "createStream") c.Command(0, new ByteBuf(64).Str("_result").Num(tx).Null().Num(1));
                        else if (cmd == "releaseStream" || cmd == "FCPublish") c.Command(0, new ByteBuf(64).Str("_result").Num(tx).Null().U8(6));
                        else if (cmd == "publish")
                        {
                            string key = a.Count > 3 ? a[3] as string ?? "" : "";
                            if (s == null) s = Begin(key);
                            bool ok = s != null;
                            c.Command(1, new ByteBuf(256).Str("onStatus").Num(0).Null().Obj()
                                .Prop("level").Str(ok ? "status" : "error")
                                .Prop("code").Str(ok ? "NetStream.Publish.Start" : "NetStream.Publish.BadName")
                                .Prop("description").Str(ok ? "Publishing" : "VantixDelay is already receiving a stream").EndObj());
                            if (!ok) return;
                            t.ReceiveTimeout = 0;
                        }
                        else if (cmd == "FCUnpublish" || cmd == "deleteStream" || cmd == "closeStream") { if (s != null) return; }
                        else if (cmd == "play") return; // VantixDelay only accepts publishers
                    }
                    else if (s != null) Media(s, m);
                }
            }
            catch (IOException) { }
            catch (InvalidDataException) { }
            catch (SocketException) { }
            finally
            {
                t.Close();
                if (s != null) End(s);
            }
        }

        Session Begin(string key)
        {
            if (key == App.LocalKey || key == App.OldLocalKey) key = ""; // never forwarded to a platform
            Session old, fresh;
            lock (Gate)
            {
                old = cur;
                if (updating || old != null && !old.Ended) return null;
                cur = fresh = new Session { Key = key, StartedAt = Clock.Now, Buf = new MediaBuffer(32) };
                preview = ""; // viewers must never see the sample
                bytesIn = BytesOut = 0;
                if (old != null) { foreach (Output o in old.Outputs) o.Stop(); old.Outputs.Clear(); old.Buf.Dispose(); }
                SyncOutputs();
            }
            RaiseChanged();
            return fresh;
        }

        void End(Session s)
        {
            lock (Gate)
            {
                s.Ended = true;
                s.EndedAt = Clock.Now;
                foreach (Output o in s.Outputs) o.OnMedia();
                if (s.Outputs.Count == 0) Close(s);
            }
            RaiseChanged();
        }

        public void OutputDone(Session s, Output o)
        {
            lock (Gate)
            {
                s.Outputs.Remove(o);
                if (s.Ended && s.Outputs.Count == 0) Close(s);
            }
            RaiseChanged();
        }

        void Close(Session s)
        {
            s.Buf.Dispose();
            if (cur != s) return;
            cur = null;
            idleSince = Clock.Now;
            GCSettings.LargeObjectHeapCompactionMode = GCLargeObjectHeapCompactionMode.CompactOnce;
            ThreadPool.QueueUserWorkItem(delegate { GC.Collect(); });
        }

        void Media(Session s, RtmpMessage m)
        {
            byte[] d = m.Data;
            int len = m.Len;
            if (len == 0 || (m.Type != 8 && m.Type != 9 && m.Type != 18)) return;
            bool key = false, header = false;
            int cts = 0;
            byte track = 0;
            if (m.Type == 9)
            {
                bool ex = (d[0] & 0x80) != 0; // Enhanced RTMP: HEVC, AV1, VP9
                int frame = d[0] >> 4 & 7;
                if (ex) { header = (d[0] & 15) == 0; key = frame == 1 && ((d[0] & 15) == 1 || (d[0] & 15) == 3); }
                else { header = (d[0] & 15) == 7 && len > 1 && d[1] == 0; key = frame == 1 && !header; }
                int at = !ex ? 2 : (d[0] & 15) == 1 && len > 5 && d[1] == 'h' && d[2] == 'v' ? 5 : -1; // HEVC and H.264 carry a display offset
                if (at > 0 && !header && len > at + 2) cts = (d[at] << 24 | d[at + 1] << 16 | d[at + 2] << 8) >> 8;
                s.Enhanced |= ex;
                s.SawVideo = true;
            }
            else if (m.Type == 8)
            {
                // Enhanced RTMP, one packet of an additional track: 0x95, kind, codec (4 bytes), track number
                if (d[0] == 0x95)
                {
                    if (len < 8 || d[1] >> 4 != 0 || d[6] != 1) return;
                    track = 1;
                    header = (d[1] & 15) == 0;
                }
                else header = (d[0] >> 4 == 10 && len > 1 && d[1] == 0) || (d[0] >> 4 == 9 && (d[0] & 15) == 0);
            }
            else header = MetaData(d, len);

            lock (Gate)
            {
                long now = Clock.Now;
                bytesIn += len;
                if (header)
                {
                    byte[] copy = new byte[len];
                    Buffer.BlockCopy(d, 0, copy, 0, len);
                    byte[] prev = m.Type == 9 ? s.VideoHeader : m.Type == 8 ? (track > 0 ? s.VodHeader : s.AudioHeader) : s.Meta;
                    if (m.Type == 9) s.VideoHeader = copy; else if (track > 0) s.VodHeader = copy; else if (m.Type == 8) s.AudioHeader = copy; else s.Meta = copy;
                    if (prev == null) return; // outputs send the first headers when they connect
                }
                // Audio-only streams can be cut anywhere.
                if (m.Type == 8 && track == 0 && !header && !s.SawVideo && now - s.StartedAt > 3000) key = true;
                s.Buf.Append(m.Type, key, m.Ts, now, d, len, cts, track);
                if ((s.Buf.Next & 63) == 0) s.Buf.Trim(now - KeepMs(s));
                foreach (Output o in s.Outputs) o.OnMedia();
            }
        }

        static bool MetaData(byte[] d, int len)
        {
            List<object> l = Amf0.Decode(d, 0, len);
            return l.Count > 0 && (l[0] as string == "@setDataFrame" || l[0] as string == "onMetaData");
        }

        long KeepMs(Session s)
        {
            long k = Cfg.Mode == "instant" ? Cfg.BufferSeconds * 1000L : 0;
            foreach (Output o in s.Outputs) k = Math.Max(k, Math.Max(o.Applied, o.Target));
            return k + 10000;
        }

        // ---- automatic updates ----

        public bool AutoUpdate { get { lock (Gate) return Cfg.AutoUpdate; } }

        /// <summary>True when nothing is streaming, nothing is still playing out and no delay is set for the next stream.</summary>
        public bool IdleFor(int ms) { lock (Gate) return cur == null && target == 0 && Clock.Now - idleSince >= ms; }

        /// <summary>Checks for idle and blocks new streams in one step, so a stream can never start in the middle of an update.</summary>
        public bool HoldForUpdate(int ms) { lock (Gate) return updating = IdleFor(ms); }
        public void ReleaseHold() { lock (Gate) updating = false; }

        // ---- control surface (GUI, HTTP API, hotkeys) ----

        public void SetDelay(int seconds)
        {
            lock (Gate)
            {
                // A total below the normal lag is impossible, so the smallest delay is one second more.
                seconds = seconds <= 0 ? 0 : Config.Clamp(seconds, Cfg.StreamLag + 1, Config.MaxDelay);
                target = seconds;
                bool save = seconds > 0 && Cfg.LastDelay != seconds;
                if (save) Cfg.LastDelay = seconds;
                SyncOutputs();
                if (save) TrySave();
            }
            RaiseChanged();
        }

        public void Toggle()
        {
            int next;
            lock (Gate) next = target > 0 ? 0 : Cfg.LastDelay;
            SetDelay(next);
        }

        public void Adjust(int by)
        {
            int next;
            lock (Gate) 
            {
                next = (target > 0 ? target : Cfg.StreamLag) + by;
                if (next <= Cfg.StreamLag) next = 0;
            }
            SetDelay(next);
        }

        /// <summary>Shows a sample on the overlay in OBS while no stream runs. It ends by itself when one starts.</summary>
        public void SetPreview(string s)
        {
            if (s == "off") s = "";
            if (s != "" && s != "live" && s != "adding" && s != "delayed") throw new ArgumentException("preview must be one of: live, adding, delayed, off.");
            lock (Gate)
            {
                if (s != "" && cur != null) throw new ArgumentException("The preview only works while no stream is running.");
                preview = s;
            }
            RaiseChanged();
        }

        public void Apply(Dictionary<string, object> change)
        {
            lock (Gate)
            {
                Cfg.Apply(change);
                if (target > 0) target = Math.Max(target, Cfg.StreamLag + 1);
                Cfg.Save();
                SyncOutputs();
            }
            RaiseChanged();
        }

        void TrySave()
        {
            try { Cfg.Save(); }
            catch (IOException) { } // remembering the last value is a convenience, never worth interrupting a stream
            catch (UnauthorizedAccessException) { }
        }

        /// <summary>What VantixDelay itself has to add to reach the chosen total. Gate held.</summary>
        long Added { get { return target > 0 ? (target - Cfg.StreamLag) * 1000L : 0; } }

        /// <summary>The total viewers see for a delay added here, in seconds. Gate held.</summary>
        int Total(long added) { return added > 0 ? (int)(added / 1000) + Cfg.StreamLag : 0; }

        /// <summary>Makes the running outputs match the configured destinations. Gate held.</summary>
        void SyncOutputs()
        {
            Session s = cur;
            if (s == null || s.Ended && s.Outputs.Count == 0) return;
            foreach (Output o in s.Outputs.ToArray())
            {
                Destination d = Cfg.Find(o.Id);
                if (d != null && d.Enabled && o.Matches(d)) o.Retarget(d.Delayed ? Added : 0);
                else { s.Outputs.Remove(o); o.Stop(); }
            }
            if (s.Ended) return;
            foreach (Destination d in Cfg.Destinations)
            {
                if (!d.Enabled || s.Outputs.Exists(delegate(Output o) { return o.Id == d.Id; })) continue;
                var n = new Output(this, s, d, d.Delayed ? Added : 0);
                s.Outputs.Add(n);
                n.Start();
            }
        }

        public Snapshot Snap()
        {
            lock (Gate)
            {
                long now = Clock.Now;
                Session s = cur;
                var r = new Snapshot
                {
                    Preview = preview, Mode = Cfg.Mode, Target = target, LastDelay = Cfg.LastDelay, BufferSeconds = Cfg.BufferSeconds, StreamLag = Cfg.StreamLag,
                    BytesIn = bytesIn, BytesOut = BytesOut, Error = listenError,
                    Streaming = s != null && !s.Ended,
                    State = s == null ? "offline" : target > 0 ? "delayed" : "live"
                };
                if (s != null)
                {
                    r.VodTrack = s.VodHeader != null;
                    r.Uptime = ((s.Ended ? s.EndedAt : now) - s.StartedAt) / 1000;
                    if (s.Buf.Next > s.Buf.First) r.Buffered = (int)((now - s.Buf[s.Buf.First].At) / 1000);
                }
                long applied = 0, remaining = 0;
                bool pending = false, any = false;
                foreach (Destination d in Cfg.Destinations)
                {
                    var x = new DestStatus { Id = d.Id, Name = d.Name, Platform = d.Platform, Url = d.Url, HasKey = d.Key.Length > 0, Enabled = d.Enabled, Delayed = d.Delayed, State = d.Enabled ? "waiting" : "off", Error = "" };
                    Output o = s == null ? null : s.Outputs.Find(delegate(Output y) { return y.Id == d.Id; });
                    if (o != null)
                    {
                        x.State = o.State; x.Error = o.Error;
                        x.Current = o.Started ? Total(o.Applied) : 0;
                        if (d.Delayed)
                        {
                            any = true;
                            if (o.Started) applied = Math.Max(applied, o.Applied);
                            long rem = o.Remaining(now);
                            remaining = Math.Max(remaining, rem);
                            pending |= o.Applied != o.Target || rem > 0;
                        }
                    }
                    r.Destinations.Add(x);
                }
                r.Current = any ? Total(applied) : s == null ? target : 0;
                r.Remaining = (int)((remaining + 999) / 1000);
                if (s != null && any && pending) r.State = Added > applied ? "buffering" : "switching";
                else if (s != null && !any) r.State = "live";
                return r;
            }
        }
    }
}
