// End-to-end tests. Needs Node only and touches nothing outside .test-work in this folder.
// node tests/e2e.js runs all groups in parallel; node tests/e2e.js 2 runs one group.
'use strict';
const net = require('net'), http = require('http'), fs = require('fs'), path = require('path'), assert = require('assert');
const { spawn } = require('child_process');
const fakes = require('./fakes'), platform = fakes.platform, obs = x => fakes.obs({ port: RTMP, vod: true, ...x });
const exe = path.join(process.env.VANTIXDELAY_DIST || path.join(__dirname, '..', 'dist'), 'vdelay.exe');
const GROUPS = 4, group = +process.argv[2] || 0;
const RTMP = 19350 + group, HTTP = 17788 + group, PA = 19400 + group * 10, PB = PA + 1, sleep = ms => new Promise(r => setTimeout(r, ms));
const work = path.join(__dirname, '..', '.test-work'); fs.mkdirSync(work, { recursive: true });
const home = group ? fs.mkdtempSync(path.join(work, 'test-')) : '';
if (group) fakes.profile(home, RTMP, HTTP);
const env = { ...process.env, VANTIXDELAY_HOME: home, VANTIXDELAY_OBS: path.join(home, 'obs') };
// Asynchronous on purpose: blocking here would freeze the fake OBS and punch holes in its stream.
const cli = (args, input) => new Promise(r => { const c = spawn(exe, args, { env }); let out = '', err = ''; c.stdout.on('data', d => out += d); c.stderr.on('data', d => err += d); c.on('close', code => r({ code, out: out.trim(), err: err.trim() })); c.stdin.end(input || ''); });
const status = async () => JSON.parse((await cli(['status', '--json'])).out);

const lag = (o, p) => { const f = p.frames[p.frames.length - 1]; return (f.at - o.sent[f.n]) / 1000; };
const near = (v, want, tol, what) => assert(Math.abs(v - want) <= tol, `${what}: expected about ${want}, got ${v}`);
function continuous(p, what) {
  const f = p.frames; let jumps = 0;
  for (let i = 1; i < f.length; i++) {
    assert(f[i].ts >= f[i - 1].ts, `${what}: timestamp went backwards`); assert(f[i].ts - f[i - 1].ts < 250, `${what}: timestamp gap of ${f[i].ts - f[i - 1].ts} ms`);
    if (f[i].n !== f[i - 1].n + 1) { jumps++; assert(f[i].key, `${what}: jumped to a frame that is not a keyframe`); }
  }
  assert(f.every(x => x.ok), `${what}: corrupted payload`);
  // Media time must track wall time, or viewers would drift further from live with each switch.
  // Skip the catch-up burst from the last keyframe that follows every connect.
  const s = f.find(x => x.at - f[0].at > 300), z = f[f.length - 1];
  near((z.ts - s.ts) / 1000, (z.at - s.at) / 1000, 0.15, `${what}: drift`); return jumps;
}
const post = (p, body, headers = {}) => new Promise((res, rej) => { const r = http.request({ port: HTTP, host: '127.0.0.1', path: p, method: 'POST', headers }, x => { x.resume(); x.on('end', () => res(x.statusCode)); }); r.on('error', rej); r.end(body); });

const tests = [];
const test = (g, name, fn) => { if (g === 0 || g === group) tests.push([name, fn]); };
let daemon;
async function start() { daemon = spawn(exe, ['run'], { env }); await new Promise((r, j) => { daemon.stdout.on('data', d => /ready/.test(d) && r()); daemon.on('exit', c => j(new Error('exited ' + c + ' ' + daemon.stderr.read()))); }); }

let A, B;
test(0, 'CLI edits config while the app is closed', async () => {
  assert.equal((await cli(['status'])).code, 3);
  for (const a of [['buffer', '5'], ['dest', 'remove', 'tiktok'], ['dest', 'remove', 'kick'], ['dest', 'edit', 'twitch', '--url', 'rtmp://127.0.0.1:' + PA + '/app']]) { const r = await cli(a.map(String)); assert.equal(r.code, 0, r.err); }
  assert.equal((await cli(['dest', 'add', 'youtube', '--url', 'rtmp://127.0.0.1:' + PB + '/live2', '--key-stdin', '--delayed', 'no'], 'secret-yt\n')).code, 0);
  assert(!fs.readFileSync(path.join(home, 'config.json'), 'utf8').includes('secret-yt'), 'stream key stored in clear text');
});
test(1, 'the VOD track option is unlocked in OBS without touching the rest', async () => {
  const d = path.join(home, 'obs'), f = path.join(d, 'user.ini'); assert.equal((await cli(['obs-vod'])).code, 1); fs.mkdirSync(d);
  const run = async (before, after) => { fs.writeFileSync(f, before); const r = await cli(['obs-vod']); assert.equal(r.code, 0, r.err); assert.equal(fs.readFileSync(f, 'utf8'), after); };
  await run('\ufeff[General]\r\nName=Zażółć\r\n\r\n[Basic]\r\nA=1\r\n', '\ufeff[General]\r\nEnableCustomServerVodTrack=true\r\nName=Zażółć\r\n\r\n[Basic]\r\nA=1\r\n');
  assert.equal(fs.readFileSync(f + '.vantixdelay-backup', 'utf8'), '\ufeff[General]\r\nName=Zażółć\r\n\r\n[Basic]\r\nA=1\r\n');
  await run('[General]\nEnableCustomServerVodTrack=false\n', '[General]\nEnableCustomServerVodTrack=true\n'); await run('[Basic]\nA=1\n', '[General]\nEnableCustomServerVodTrack=true\n\n[Basic]\nA=1\n');
});
test(1, 'bad input is refused', async () => {
  assert.equal((await cli(['set', '601'])).code, 1); assert.equal((await cli(['set', '-5'])).code, 1); assert.equal((await cli(['set', 'abc'])).code, 1); assert.equal((await cli(['nope'])).code, 2); assert.equal((await cli(['dest', 'edit', 'twitch', '--url', 'http://x/y'])).code, 1);
  assert.equal((await cli(['dest', 'edit', 'twitch', '--url', `rtmp://127.0.0.1:${RTMP}/live`])).code, 1, 'loop to itself'); assert.equal((await cli(['dest', 'enable', 'missing'])).code, 1);
});
const overlay = async () => (await status()).overlay.preview;
test(1, 'the overlay sample shows without a stream', async () => {
  await start(); assert.equal(await overlay(), ''); for (const s of ['live', 'adding', 'delayed']) { assert.equal((await cli(['preview', s])).code, 0); assert.equal(await overlay(), s); } assert.equal((await status()).state, 'offline');
  await cli(['preview', 'off']); assert.equal(await overlay(), ''); assert.equal((await cli(['preview', 'nope'])).code, 1); await cli(['preview', 'delayed']);
});
test(1, 'background opacity is kept within 0 and 100', async () => {
  for (const v of ['-1', '101']) assert.equal((await cli(['config', 'overlayOpacity', v])).code, 1);
  assert.equal((await status()).overlay.opacity, 80); assert.equal((await cli(['config', 'overlayOpacity', '45'])).code, 0); assert.equal((await status()).overlay.opacity, 45);
  assert.equal(JSON.parse(fs.readFileSync(path.join(home, 'config.json'))).overlayOpacity, 45);
});
test(0, 'passes the stream through live to every destination', async () => {
  A = platform(PA); B = platform(PB); if (!daemon) await start(); const o = global.o = await obs(); await sleep(3000);
  assert.deepEqual(A.keys, ['obs-key']); assert.deepEqual(B.keys, ['secret-yt']); near(lag(o, A), 0, 0.15, 'live lag'); assert.deepEqual(A.headers.slice(0, 3).sort(), [18, 8, 9].sort()); assert.equal(A.pong, 9); assert.equal((await status()).state, 'live');
  assert.equal((await obs()).rejected, true, 'second publisher');
});
test(1, 'the overlay sample ends when a stream starts', async () => { assert.equal(await overlay(), ''); assert.equal((await cli(['preview', 'live'])).code, 1); assert.equal(await overlay(), ''); });
test(1, 'instant mode: delay is on within one keyframe', async () => {
  await sleep(4000); await cli(['set', '4']); await sleep(1500);
  near(lag(o, A), 4, 0.15, 'delayed lag'); near(lag(o, B), 0, 0.15, 'always-live destination'); const s = (await status()); assert.equal(s.state, 'delayed'); assert.equal(s.current, 4);
});
test(1, 'back to live within one keyframe', async () => { await cli(['live']); await sleep(1500); near(lag(o, A), 0, 0.15, 'lag'); assert.equal((await status()).state, 'live'); });
test(1, 'repeated switching never drifts, disconnects or breaks decoding', async () => {
  for (let i = 0; i < 4; i++) { await cli(['set', String(2 + i % 2 * 2)]); await sleep(1400); await cli(['toggle']); await sleep(1300); }
  await cli(['set', '3']); await cli(['live']); await cli(['set', '2']); await sleep(1500); near(lag(o, A), 2, 0.15, 'lag'); await cli(['live']); await sleep(1500); assert.equal(A.connects, 1); assert(continuous(A, 'A') >= 10); assert.equal(continuous(B, 'B'), 0);
});
test(1, 'the normal stream lag counts towards the delay', async () => {
  assert.equal((await cli(['lag', '61'])).code, 1); assert.equal((await cli(['lag', '3'])).code, 0); await sleep(300); let s = await status(); assert.equal(s.state, 'live'); assert.equal(s.current, 0);
  await cli(['set', '5']); await sleep(1500); near(lag(o, A), 2, 0.15, 'added part'); near(lag(o, B), 0, 0.15, 'always-live destination'); s = await status(); assert.equal(s.state, 'delayed'); assert.equal(s.current, 5); assert.equal(s.destinations.find(d => d.id === 'twitch').current, 5);
  await cli(['lag', '1']); await sleep(1500); near(lag(o, A), 4, 0.15, 'after changing the lag'); s = await status(); assert.equal(s.current, 5); assert.equal(s.state, 'delayed');
  await cli(['lag', '3']); await cli(['set', '2']); await sleep(1500); near(lag(o, A), 1, 0.15, 'smallest delay'); assert.equal((await status()).current, 4);
  await cli(['sub', '5']); await sleep(1500); near(lag(o, A), 0, 0.15, 'back to live'); assert.equal((await status()).state, 'live');
  await cli(['add', '2']); await sleep(1500); near(lag(o, A), 2, 0.15, 'add from live'); assert.equal((await status()).current, 5); await cli(['live']); await cli(['lag', '0']); await sleep(1500); assert.equal(A.connects, 1); continuous(A, 'A');
});
test(2, 'overlay mode: stays live while it buffers', async () => {
  await cli(['mode', 'overlay']); await sleep(2500); await cli(['set', '12']); await sleep(1000); near(lag(o, A), 0, 0.15, 'still live'); const s = (await status()); assert.equal(s.state, 'buffering'); assert(s.remaining > 2 && s.remaining <= 7, 'remaining ' + s.remaining);
  await sleep(2000); near((await status()).remaining, s.remaining - 2, 1.1, 'countdown');
  await sleep(s.remaining * 1000 - 500); near(lag(o, A), 12, 0.15, 'lag'); assert.equal(A.connects, 1); continuous(A, 'A');
});
test(2, 'changing destinations while live', async () => {
  await cli(['live']); await cli(['mode', 'instant']); await cli(['dest', 'disable', 'youtube']); await sleep(1500); const n = B.frames.length; await sleep(500); assert.equal(B.frames.length, n); assert.equal(A.connects, 1);
  await cli(['dest', 'enable', 'youtube']); await sleep(1500); assert(B.frames.length > n); assert.equal(B.connects, 2);
});
test(3, 'reconnects after the platform drops, at the same delay', async () => {
  await sleep(1500); await cli(['set', '3']); await sleep(1800); for (const s of A.socks) s.destroy(); A.frames = []; await sleep(4500); assert.equal(A.connects, 2); assert.equal(A.vodHeaders, 2, 'VOD track after a reconnect'); assert.equal((await status()).vodTrack, true); near(lag(o, A), 3, 0.15, 'lag'); assert(A.frames[0].key); continuous(A, 'A');
});
test(3, 'a rejected key is reported, others keep going', async () => {
  B.reject = true; for (const s of B.socks) s.destroy(); await sleep(2500); const y = (await status()).destinations.find(d => d.id === 'youtube'); assert.equal(y.state, 'error'); assert.match(y.error, /bad key/); assert(!JSON.stringify((await status())).includes('secret-yt')); B.reject = false; await cli(['dest', 'disable', 'youtube']);
});
test(3, 'stopping OBS plays out the delayed part, then ends', async () => {
  const last = o.n - 1, e = A.ended; o.stop(); await sleep(1500); assert.equal(A.ended, e); await sleep(2500); assert.equal(A.ended, e + 1); assert(A.frames[A.frames.length - 1].n >= last, 'lost the tail'); assert.equal((await status()).state, 'offline');
});
test(4, 'a stream can start already delayed, with 5-hour timestamps', async () => {
  o.stop(); await sleep(700); await cli(['set', '4']); A.frames = []; const c = A.connects, x = await obs({ t0: 18000000 }); await sleep(2000); assert.equal(A.connects, c, 'connected too early'); await sleep(4000); near(lag(x, A), 4, 0.15, 'lag'); assert.equal(A.frames[0].n, 0); continuous(A, 'A'); await cli(['live']); await sleep(1500); x.stop(); await sleep(500);
});
test(3, 'a missing stream key is explained, and the VantixDelay key never leaves this PC', async () => {
  A.keys.length = 0; const c = A.connects, x = await obs({ key: 'lightdelay-local-key' /* the name before 1.2.3 */ }); await sleep(2500); /* the delay is still 3 s, so it connects 1.5 s after the start */ let t = (await status()).destinations.find(d => d.id === 'twitch'); assert.equal(A.connects, c); assert.match(t.error, /No stream key/);
  await cli(['dest', 'edit', 'twitch', '--key-stdin'], 'saved-key\n'); await sleep(1500); t = (await status()).destinations.find(d => d.id === 'twitch'); assert.equal(t.state, 'live'); assert.deepEqual(A.keys, ['saved-key']); await cli(['live']); await sleep(1500); x.stop(); await sleep(500);
});
test(4, 'keyframes that are too far apart are reported', async () => {
  const x = await obs({ gop: 78 }); await sleep(3600); assert.equal((await status()).keyframeGap, 0, 'one long gap is not enough'); await sleep(2400);
  near((await status()).keyframeGap, 2600, 5, 'gap'); assert.match((await cli(['status'])).out, /keyframe every 2\.6s/); x.stop(); await sleep(500); assert.equal((await status()).keyframeGap, 0, 'after the stream');
  const z = await obs({ gop: 60 }); await sleep(6500); assert.equal((await status()).keyframeGap, 0, '2 s is fine'); z.stop(); await sleep(500);
});
test(4, 'a bitrate above the limit of Kick is explained', async () => {
  await cli(['dest', 'add', 'kick', '--url', 'rtmp://127.0.0.1:' + PB + '/app', '--key-stdin'], 'kick-key\n');
  const x = await obs({ kbps: 9500, key: 'obs-key' }); await sleep(9500); let s = await status(); assert.equal(s.bitrateLimit, 8000); assert(s.bitrate > 9000 && s.bitrate < 12000, 'bitrate ' + s.bitrate);
  for (const k of B.socks) k.destroy(); await sleep(500); s = await status(); const e = id => s.destinations.find(d => d.id === id).error;
  assert.match(e('kick'), /^The limit is 8000 kb\/s, OBS sends \d+\. Lower it in OBS\.$/); assert.match(e('youtube'), /dropped the stream/); assert.equal(e('twitch'), '');
  x.stop(); await sleep(500); const z = await obs({ kbps: 5000, key: 'obs-key' }); await sleep(4600); s = await status(); assert.equal(s.bitrateLimit, 0); assert(s.bitrate > 4500, 'bitrate ' + s.bitrate); z.stop(); await sleep(500); await cli(['dest', 'remove', 'kick']);
});
test(4, 'a prepared delay changes nothing until GO, then starts without waiting', async () => {
  await cli(['mode', 'overlay']); const x = await obs({ key: 'obs-key' }); await sleep(2500); assert.equal((await cli(['go'])).code, 1, 'nothing to start'); assert.equal((await cli(['arm', '601'])).code, 1);
  await cli(['arm', '14']); let s = await status(); assert.equal(s.armed, true); assert.equal(s.armedDelay, 14); assert.equal(s.target, 0); assert(s.armedIn > 8 && s.armedIn <= 14, 'ready in ' + s.armedIn);
  await sleep(13500); s = await status(); assert.equal(s.state, 'live'); assert.equal(s.armedIn, 0); near(lag(x, A), 0, 0.15, 'still live');
  assert.equal((await cli(['go'])).code, 0); await sleep(1800); s = await status(); assert.equal(s.state, 'delayed'); assert.equal(s.armed, false); near(lag(x, A), 14, 0.15, 'after go');
  await cli(['arm']); s = await status(); assert.equal(s.armedDelay, 0, 'the way back is prepared next'); assert.equal(s.target, 14); await cli(['disarm']); assert.equal((await status()).armed, false);
  await cli(['arm', '0']); await cli(['toggle']); await sleep(1800); s = await status(); assert.equal(s.state, 'live'); assert.equal(s.armed, false); near(lag(x, A), 0, 0.15, 'back to live');
  x.stop(); await sleep(500); await cli(['mode', 'instant']);
});
test(1, 'damaged settings are replaced by the copy from the last start', async () => {
  const f = path.join(home, 'config.json'), good = fs.readFileSync(f); assert(fs.existsSync(f + '.bak')); fs.writeFileSync(f, Buffer.alloc(300)); const r = await cli(['dest', 'list']); fs.writeFileSync(f, good); assert.equal(r.code, 0, r.err); assert.match(r.out, /youtube/);
  assert.equal((await cli(['config', 'rtmpPort', String(HTTP)])).code, 1, 'one port for both');
});
test(4, 'control API refuses other sites', async () => {
  assert.equal(await post('/api/toggle', '', { Origin: 'https://evil.example' }), 403); assert.equal(await post('/api/toggle', '', { Host: 'evil.example:' + HTTP }), 403); assert.equal(await post('/api/delay', '{"seconds":9999}'), 400); assert.equal(await post('/api/delay', '{bad'), 400); assert.equal((await status()).target, 0);
});
test(4, 'garbage on the RTMP port does not hurt', async () => {
  for (let i = 0; i < 5; i++) { const s = net.connect(RTMP, '127.0.0.1'); s.on('error', () => {}); s.write(Buffer.concat([Buffer.from([3]), Buffer.alloc(3072, 0xff), Buffer.alloc(5000, 0x9b * i & 255)])); await sleep(60); s.destroy(); } assert.equal((await status()).state, 'offline');
});
test(0, 'vdelay stop quits the app', async () => { const x = new Promise(r => daemon.once('exit', r)); assert.equal((await cli(['stop'])).code, 0); await x; assert.equal((await cli(['status'])).code, 3); });

(async () => {
  if (!group) {
    const codes = await Promise.all(Array.from({ length: GROUPS }, (_, i) => new Promise(r => {
      const c = spawn(process.execPath, [__filename, i + 1]); let out = '';
      c.stdout.on('data', d => out += d); c.stderr.on('data', d => out += d); c.on('close', x => { console.log('-- group ' + (i + 1) + '\n' + out.trim()); r(x); });
    })));
    process.exit(codes.some(x => x !== 0) ? 1 : 0);
  }
  let failed = 0;
  for (const [n, f] of tests) { try { await f(); console.log('ok   ' + n); } catch (e) { failed++; console.log('FAIL ' + n + '\n     ' + (e.message || e)); } }
  if (daemon) daemon.kill(); fs.rmSync(home, { recursive: true, force: true });
  if (global.o) console.log('     longest input stall: ' + global.o.stall + ' ms'); console.log(failed ? `${failed} failed` : `all ${tests.length} passed`); process.exit(failed ? 1 : 0);
})();
