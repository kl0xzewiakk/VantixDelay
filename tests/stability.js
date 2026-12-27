// What a platform receives around every delay change, from a stream shaped like a real one:
// 60 fps, 6000 kbps, a keyframe every 2 s, AAC audio and uneven arrival. Takes about 45 s.
'use strict';
const fs = require('fs'), path = require('path'), { spawn } = require('child_process'), fakes = require('./fakes');
const exe = path.join(process.env.VANTIXDELAY_DIST || path.join(__dirname, '..', 'dist'), 'vdelay.exe'), sleep = ms => new Promise(r => setTimeout(r, ms));
const work = path.join(__dirname, '..', '.test-work'); fs.mkdirSync(work, { recursive: true });
const base = +process.argv[2] || 0, rough = +process.argv[3] || 60; // ports to add, and the worst arrival delay in ms

async function run(id, jitter, bframes, steps) {
  const RTMP = 19500 + base + id, HTTP = 17900 + base + id, PORT = 19600 + base + id, home = fs.mkdtempSync(path.join(work, 'stab-'));
  fakes.profile(home, RTMP, HTTP);
  const cfg = path.join(home, 'config.json'), c = JSON.parse(fs.readFileSync(cfg)); c.destinations[0].url = `rtmp://127.0.0.1:${PORT}/app`; Object.assign(c.destinations[2], { url: `rtmp://127.0.0.1:${PORT + 100}/app`, enabled: true }); fs.writeFileSync(cfg, JSON.stringify(c));
  const p = fakes.platform(PORT), other = fakes.platform(PORT + 100), d = spawn(exe, ['run'], { env: { ...process.env, VANTIXDELAY_HOME: home } });
  await new Promise((r, j) => { d.stdout.on('data', x => /ready/.test(x) && r()); d.on('exit', j); });

  const o = await fakes.obs({ port: RTMP, fps: 60, gop: 120, kbps: 6000, jitter, bframes, aac: true, vod: true });
  await sleep(11000); const cuts = [];
  for (const s of steps) { cuts.push(s); await fetch(`http://127.0.0.1:${HTTP}/api/delay`, { method: 'POST', body: JSON.stringify({ seconds: s }) }); await sleep(5200 + Math.random() * 1500); }
  o.stop(); d.kill(); await sleep(300); fs.rmSync(home, { recursive: true, force: true });
  const v = p.frames.filter(f => f.at > p.frames[0].at + 3000), a = p.audio.filter(f => f.at > v[0].at), r = { jitter, bframes, steps: cuts.join('>'), connects: p.connects, cuts: 0, videoSame: 0, videoGap: 0, shownSame: 0, shownGap: 0, audioSame: 0, audioGap: 0, silence: 0, burst: 0, avOff: 0, shortGop: 0 };
  let lastKey = null;
  for (let i = 1; i < v.length; i++) {
    const dt = v[i].ts - v[i - 1].ts; if (dt < 8) r.videoSame++; r.videoGap = Math.max(r.videoGap, dt); r.silence = Math.max(r.silence, v[i].at - v[i - 1].at);
    if (v[i].n !== v[i - 1].n + 1) r.cuts++;
    if (v[i].key) { if (lastKey !== null && v[i].ts - lastKey < 1000) r.shortGop++; lastKey = v[i].ts; }
  }
  // The same in the order viewers see it. The tail is left out: its frames are still being reordered.
  const sh = v.slice(0, -6).map(f => f.shown).sort((x, y) => x - y); for (let i = 1; i < sh.length; i++) { const dt = sh[i] - sh[i - 1]; if (dt < 8) r.shownSame++; r.shownGap = Math.max(r.shownGap, dt); }
  // No B-frame may arrive without the P-frame it is built on.
  if (bframes) { v.forEach((f, i) => { const g = f.n % 120; if (g % 3 === 2 && g < 118 && i && v[i - 1].n !== f.n - 1) r.broken = (r.broken || 0) + 1; }); }
  for (let i = 1; i < a.length; i++) { const dt = a[i].ts - a[i - 1].ts; if (dt < 14) r.audioSame++; r.audioGap = Math.max(r.audioGap, dt); }
  // Sound against picture: both carry their capture time in the payload.
  const off = (f, cap) => f.ts - cap; let j = 0;
  for (const x of a) { while (j < v.length - 1 && v[j + 1].at <= x.at && v[j + 1].ts <= x.ts) j++; if (v[j].ts <= x.ts && x.ts - v[j].ts < 40 && Math.abs(x.n * 1024 / 48 - v[j].n * 1000 / 60) < 60) r.avOff = Math.max(r.avOff, Math.abs(off(x, x.n * 1024 / 48) - off(v[j], v[j].n * 1000 / 60))); }
  // Most data in any 500 ms, against the average.
  let k = 0, sum = 0, max = 0, all = 0; for (const f of v) { sum += f.len; all += f.len; while (v[k].at < f.at - 500) sum -= v[k++].len; max = Math.max(max, sum); }
  // The VOD track must follow the sound viewers hear, packet by packet, and go to Twitch only.
  const heard = new Map(p.audio.map(x => [x.n + ':' + x.ts, 1])), t0 = a[0].ts, vt = p.vod.filter(x => x.ts > t0); r.vodOff = vt.filter(x => !heard.has(x.n + ':' + x.ts)).length + Math.abs(vt.length - a.filter(x => x.ts > t0).length); r.vod = vt.length; r.vodHeaders = p.vodHeaders; r.vodElsewhere = other.vod.length + other.vodHeaders + (other.audio.length ? 0 : 1);
  r.burst = +(max / (all / (v[v.length - 1].at - v[0].at) * 500)).toFixed(2); r.avOff = Math.round(r.avOff); r.stall = o.stall;
  return r;
}
const p1 = x => x.vodHeaders !== 1;
Promise.all([run(0, 0, false, [3, 0, 4, 0, 5]), run(1, 0, true, [4, 6, 2, 0, 4]), run(2, rough, true, [3, 0, 4, 0, 5]), run(3, rough, false, [4, 6, 2, 0, 4])]).then(r => {
  console.table(r);
  const bad = r.filter(x => x.connects !== 1 || x.cuts !== 5 || x.videoSame || x.shownSame || x.audioSame || x.broken || x.vodOff > 2 || x.vod < 500 || x.vodElsewhere || p1(x) || x.videoGap > 70 || x.shownGap > 70 || x.audioGap > 45 || x.avOff > 40);
  console.log(bad.length ? 'FAIL' : 'all passed'); process.exit(bad.length ? 1 : 0);
});
