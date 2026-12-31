// Tests the Stream Deck plugin file with a stand-in for the Stream Deck software and the real app. About 20 s. Needs Node only.
'use strict';
const fs = require('fs'), path = require('path'), http = require('http'), crypto = require('crypto'), assert = require('assert');
const { spawn, execFileSync } = require('child_process'), { obs, platform, profile } = require('./fakes');
const root = path.join(__dirname, '..'), work = path.join(root, '.test-work', 'streamdeck'), dist = process.env.VANTIXDELAY_DIST || path.join(root, 'dist');
const sleep = ms => new Promise(r => setTimeout(r, ms)), HTTP = 17820, RTMP = 19380, PLAT = 19480, WS = 17821, ID = 'pl.vantixfps.delay.';
fs.rmSync(work, { recursive: true, force: true }); fs.mkdirSync(work, { recursive: true });
const env = { ...process.env, VANTIXDELAY_HOME: path.join(work, 'home') }; profile(env.VANTIXDELAY_HOME, RTMP, HTTP);
const file = path.join(work, 'plugin.zip'), run = (exe, a) => new Promise(r => { const c = spawn(path.join(dist, exe), a, { env }); let o = ''; c.stdout.on('data', d => o += d); c.on('close', () => r(o.trim())); });
const status = async () => JSON.parse(await run('vdelay.exe', ['status', '--json']));

// The Stream Deck side: a minimal WebSocket server.
const seen = [], shown = {}; let sock, inbox = Buffer.alloc(0);
const server = http.createServer().on('upgrade', (q, s) => {
  sock = s; s.on('error', () => { });
  s.write('HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ' + crypto.createHash('sha1').update(q.headers['sec-websocket-key'] + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11').digest('base64') + '\r\n\r\n');
  s.on('data', d => {
    inbox = Buffer.concat([inbox, d]);
    while (inbox.length >= 6) {
      let n = inbox[1] & 127, at = 2; if (n === 126) { n = inbox.readUInt16BE(2); at = 4; }
      if (inbox.length < at + 4 + n) return;
      const mask = inbox.subarray(at, at + 4), b = Buffer.from(inbox.subarray(at + 4, at + 4 + n)).map((x, i) => x ^ mask[i % 4]), op = inbox[0] & 15; inbox = inbox.subarray(at + 4 + n);
      if (op !== 1) continue;
      const m = JSON.parse(b.toString()); seen.push(m); if (m.payload) Object.assign(shown[m.context] ||= {}, m.payload);
    }
  });
});
const send = o => { const b = Buffer.from(JSON.stringify(o)), h = b.length < 126 ? Buffer.from([129, b.length]) : Buffer.from([129, 126, b.length >> 8, b.length & 255]); sock.write(Buffer.concat([h, b])); };
const key = (event, kind, settings = {}) => send({ event, action: ID + kind, context: kind, device: 'd', payload: { settings, coordinates: { column: 0, row: 0 } } });
const until = async (what, f) => { for (let i = 0; i < 60; i++, await sleep(150)) if (await f()) return; assert.fail(what + '; keys show ' + JSON.stringify(shown)); };

(async () => {
  let failed = 0, app, plugin, o; const test = async (n, f) => { try { await f(); console.log('ok   ' + n); } catch (e) { failed++; console.log('FAIL ' + n + '\n     ' + e.message); } };
  const P = platform(PLAT); server.listen(WS, '127.0.0.1');
  await run('vdelay.exe', ['dest', 'edit', 'twitch', '--url', `rtmp://127.0.0.1:${PLAT}/app`]);
  await test('one file holds the whole plugin', async () => {
    await run('VantixDelay.exe', ['--streamdeck-plugin', file]); fs.mkdirSync(path.join(work, 'out')); execFileSync(path.join(process.env.SystemRoot, 'System32', 'tar.exe'), ['-xf', file, '-C', path.join(work, 'out')]);
    const dir = path.join(work, 'out', 'pl.vantixfps.delay.sdPlugin'), m = JSON.parse(fs.readFileSync(path.join(dir, 'manifest.json'), 'utf8')), has = f => assert(fs.existsSync(path.join(dir, f)), f);
    assert.equal(m.Version, await run('vdelay.exe', ['--version']) + '.0'); has(m.CodePath);
    for (const i of [m.Icon, m.CategoryIcon, ...m.Actions.flatMap(a => [a.Icon, ...a.States.map(s => s.Image)])]) { has(i + '.png'); has(i + '@2x.png'); }
    plugin = spawn(path.join(dir, m.CodePath), ['-port', WS, '-pluginUUID', 'PLUGIN', '-registerEvent', 'registerPlugin', '-info', '{"application":{}}'], { env });
    await until('did not register', () => seen.some(x => x.event === 'registerPlugin' && x.uuid === 'PLUGIN'));
  });
  await test('says so while the app is closed', async () => {
    key('willAppear', 'toggle'); key('willAppear', 'set', { seconds: 6 }); key('willAppear', 'add'); key('willAppear', 'live');
    await until('wrong titles', () => shown.toggle?.title === 'OFF' && shown.set?.title === '6s' && shown.add?.title === '+5s' && shown.live?.title === 'LIVE');
    key('keyDown', 'toggle'); await until('no warning on the key', () => seen.some(x => x.event === 'showAlert' && x.context === 'toggle'));
  });
  await test('the keys control a live stream and show the delay', async () => {
    app = spawn(path.join(dist, 'VantixDelay.exe'), ['--tray'], { env }); await until('app not noticed', () => shown.toggle.title === 'LIVE');
    o = await obs({ port: RTMP }); await sleep(1500);
    key('keyDown', 'set', { seconds: 6 }); await until('no countdown', () => /^in \d+s$/.test(shown.toggle.title)); assert.equal((await status()).target, 6);
    await until('delay not shown', () => shown.toggle.title === '6s' && shown.toggle.state === 1 && shown.set.state === 1);
    key('keyDown', 'live'); await until('not live', () => shown.toggle.title === 'LIVE' && shown.toggle.state === 0 && shown.set.state === 0); assert.equal((await status()).current, 0);
    key('keyDown', 'toggle'); await until('toggle', async () => (await status()).target === 6); key('keyDown', 'add'); await until('add', async () => (await status()).target === 11);
    key('willAppear', 'arm', { seconds: 20 }); key('willAppear', 'go'); await until('arm titles', () => shown.arm?.title === 'ARM 20s' && shown.go?.title === 'GO');
    key('keyDown', 'arm', { seconds: 20 }); await until('not armed', () => shown.arm.state === 1 && shown.go.title === 'GO 20s' && shown.go.state === 1); assert.equal((await status()).target, 11, 'arming changed the delay');
    key('keyDown', 'arm', { seconds: 20 }); await until('not cancelled', () => shown.arm.state === 0 && shown.go.title === 'GO');
    key('keyDown', 'arm', { seconds: 20 }); await until('not armed again', () => shown.go.state === 1); key('keyDown', 'go'); await until('go', async () => { const s = await status(); return s.target === 20 && !s.armed; });
    key('didReceiveSettings', 'set', { seconds: 45 }); await until('new setting not shown', () => shown.set.title === '45s'); assert.equal(P.connects, 1);
  });
  await test('notices the app closing, and quits with Stream Deck', async () => {
    o.stop(); await run('vdelay.exe', ['stop']); await until('app closing not noticed', () => shown.toggle.title === 'OFF');
    const end = new Promise(r => plugin.once('exit', r)); sock.destroy(); await Promise.race([end, sleep(5000).then(() => assert.fail('plugin kept running'))]);
  });
  for (const c of [app, plugin]) if (c && c.exitCode === null) c.kill();
  await sleep(500); try { fs.rmSync(work, { recursive: true, force: true }); } catch { }
  console.log(failed ? failed + ' failed' : 'all passed'); process.exit(failed ? 1 : 0);
})();
