using System;
using System.Collections.Generic;
using System.IO;

namespace VantixDelay
{
    /// <summary>1 MB block of packed payloads. Lives in RAM, or in the spill file once the RAM cap is reached.</summary>
    sealed class Segment
    {
        public byte[] Data;
        public int Used, Refs;
        public long Slot = -1;
    }

    struct Entry
    {
        public byte Type, Track; // Track: 0, or 1 for the Twitch VOD sound
        public bool Key;
        public long Ts, At;
        public Segment Seg;
        public int Off, Len;
        public int Cts; // how much later than Ts a video frame is shown (B-frames)
    }

    /// <summary>Per-reader cache of the one spilled segment it is currently reading.</summary>
    sealed class SegmentCache
    {
        public Segment Seg;
        public byte[] Data;
    }

    /// <summary>
    /// Time-ordered FIFO of media messages with a hard RAM cap; anything above it goes to a
    /// delete-on-close file in the VantixDelay folder. Not thread-safe: callers hold the engine gate.
    /// </summary>
    sealed class MediaBuffer : IDisposable
    {
        const int SegSize = 1 << 20;
        readonly int maxRamSegments;
        Entry[] ring = new Entry[1024];
        readonly Stack<byte[]> pool = new Stack<byte[]>();
        readonly Stack<long> freeSlots = new Stack<long>();
        long slotCount;
        FileStream spill;
        bool spillBroken;
        Segment head;
        int ramSegments;

        public long First, Next;

        public MediaBuffer(int ramMb) { maxRamSegments = Math.Max(4, ramMb); }

        public Entry this[long i] { get { return ring[i & (ring.Length - 1)]; } }
        public int RamBytes { get { return ramSegments * SegSize; } }

        public void Append(byte type, bool key, long ts, long at, byte[] src, int len, int cts, byte track)
        {
            if (Next - First == ring.Length)
            {
                var bigger = new Entry[ring.Length * 2];
                for (long i = First; i < Next; i++) bigger[i & (bigger.Length - 1)] = this[i];
                ring = bigger;
            }
            if (head == null || head.Used + len > head.Data.Length)
            {
                Seal();
                head = new Segment { Data = len <= SegSize && pool.Count > 0 ? pool.Pop() : new byte[Math.Max(SegSize, len)] };
                ramSegments++;
            }
            Buffer.BlockCopy(src, 0, head.Data, head.Used, len);
            ring[Next & (ring.Length - 1)] = new Entry { Type = type, Key = key, Ts = ts, At = at, Seg = head, Off = head.Used, Len = len, Cts = cts, Track = track };
            head.Used += len;
            head.Refs++;
            Next++;
        }

        void Seal()
        {
            Segment s = head;
            head = null;
            if (s == null) return;
            if (s.Refs == 0) { Release(s); return; }
            if (ramSegments < maxRamSegments || spillBroken || s.Data.Length != SegSize) return;
            try
            {
                if (spill == null)
                {
                    // Next to the config, not in %TEMP%, so cleanup tools leave a running stream alone.
                    string dir = Path.Combine(Config.Home, "buffer");
                    Directory.CreateDirectory(dir);
                    spill = new FileStream(Path.Combine(dir, "vantixdelay-" + Guid.NewGuid().ToString("N") + ".buf"),
                        FileMode.CreateNew, FileAccess.ReadWrite, FileShare.None, 4096, FileOptions.DeleteOnClose | FileOptions.RandomAccess);
                }
                long slot = freeSlots.Count > 0 ? freeSlots.Pop() : slotCount++;
                spill.Position = slot * SegSize;
                spill.Write(s.Data, 0, s.Used);
                spill.Flush();
                s.Slot = slot;
                Recycle(s);
            }
            catch (IOException) { spillBroken = true; } // disk full: keep going from RAM
            catch (UnauthorizedAccessException) { spillBroken = true; }
        }

        void Recycle(Segment s)
        {
            if (s.Data.Length == SegSize && pool.Count < 2) pool.Push(s.Data);
            s.Data = null;
            ramSegments--;
        }

        void Release(Segment s)
        {
            if (s.Data != null) Recycle(s);
            else if (s.Slot >= 0) { freeSlots.Push(s.Slot); s.Slot = -1; }
        }

        /// <summary>Returns the array holding this entry's payload. Valid only while the gate is held.</summary>
        public byte[] Payload(Entry e, SegmentCache cache)
        {
            if (e.Seg.Data != null) return e.Seg.Data;
            if (cache.Seg != e.Seg)
            {
                cache.Seg = null;
                if (cache.Data == null) cache.Data = new byte[SegSize];
                spill.Position = e.Seg.Slot * SegSize;
                int n = 0;
                while (n < e.Seg.Used)
                {
                    int r = spill.Read(cache.Data, n, e.Seg.Used - n);
                    if (r <= 0) throw new IOException("Delay buffer file is truncated");
                    n += r;
                }
                cache.Seg = e.Seg;
            }
            return cache.Data;
        }

        /// <summary>Average time between messages of one type shortly before index i, in milliseconds.</summary>
        public double Spacing(byte type, long i, double normal)
        {
            long newest = 0, oldest = 0;
            int n = 0;
            for (long k = Math.Min(i, Next - 1), end = Math.Max(First, i - 200); k >= end && n < 31; k--)
            {
                Entry e = this[k];
                if (e.Type != type || e.Track != 0) continue;
                if (n++ == 0) newest = e.Ts;
                oldest = e.Ts;
            }
            double d = n > 1 ? (newest - oldest) / (n - 1.0) : 0;
            return d >= 2 && d <= 200 ? d : normal;
        }

        /// <summary>First keyframe at or after index <paramref name="from"/> that arrived no earlier than minAt, or -1.</summary>
        public long FindKey(long from, long minAt)
        {
            for (long i = Math.Max(from, First); i < Next; i++)
            {
                Entry e = this[i];
                if (e.Key && e.At >= minAt) return i;
            }
            return -1;
        }

        /// <summary>Newest keyframe that arrived at or before maxAt, or -1.</summary>
        public long LastKey(long maxAt)
        {
            for (long i = Next - 1; i >= First; i--)
            {
                Entry e = this[i];
                if (e.Key && e.At <= maxAt) return i;
            }
            return -1;
        }

        /// <summary>Drops everything older than floor, but keeps the keyframe needed to decode from floor onwards.</summary>
        public void Trim(long floor)
        {
            long keep = LastKey(floor);
            if (keep < 0) keep = First;
            // Streams with no usable keyframes must still not grow forever.
            while (keep < Next && this[keep].At < floor - 60000) keep++;
            for (; First < keep; First++)
            {
                Segment s = this[First].Seg;
                ring[First & (ring.Length - 1)] = new Entry();
                if (--s.Refs == 0 && s != head) Release(s);
            }
        }

        public void Dispose()
        {
            if (spill != null) spill.Dispose();
            spill = null;
            ring = new Entry[1024];
            First = Next = 0;
            head = null;
            pool.Clear();
            ramSegments = 0;
        }
    }
}
