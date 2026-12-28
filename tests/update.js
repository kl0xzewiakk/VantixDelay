// Tests automatic updates with the real window, a fake GitHub and a fake stream. Cases run in parallel; about 30 s.
'use strict';
const http = require('http'), fs = require('fs'), path = require('path'), crypto = require('crypto'), assert = require('assert');
const { execFile, execFileSync, spawn } = require('child_process'), { obs, platform, profile } = require('./fakes');
// Two runs at once need their own VANTIXDELAY_SLOT and VANTIXDELAY_NEXT folder.
const root = path.join(__dirname, '..'), SLOT = +process.env.VANTIXDELAY_SLOT || 0, work = path.join(root, '.test-work', 'update' + (SLOT || '')), sleep = ms => new Promise(r => setTimeout(r, ms)), NEW = '99.0.0';
const dist = process.env.VANTIXDELAY_DIST || path.join(root, 'dist');
const ps = (...a) => execFileSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', ...a], { stdio: 'pipe' });
fs.rmSync(work, { recursive: true, force: true }); fs.mkdirSync(work, { recursive: true });

// The "next release" is a folder with both programs in version 99.0.0, or it is built here from the same source.
let next = process.env.VANTIXDELAY_NEXT;
if (!next) {
  const tree = path.join(work, 'next'); next = path.join(tree, 'dist'); for (const d of ['src', 'web', 'assets', 'build.ps1', 'build.rs', 'Cargo.toml', 'Cargo.lock']) fs.cpSync(path.join(root, d), path.join(tree, d), { recursive: true });
  for (const f of ['Cargo.toml', 'Cargo.lock']) { const p = path.join(tree, f); fs.writeFileSync(p, fs.readFileSync(p, 'utf8').replace(/(name = "vantixdelay"\s(?:#.*\s)*version = )"[\d.]+"/, `$1"${NEW}"`)); }
  ps('-File', path.join(tree, 'build.ps1'));
}
const zipOf = (dir, name) => { const z = path.join(work, name); ps('-Command', `$ErrorActionPreference = 'Stop'; Compress-Archive '${dir}\\*.exe' '${z}'`); return fs.readFileSync(z); };
const good = zipOf(next, 'good.zip'), stale = zipOf(dist, 'stale.zip');

async function app(i, { zip = good, digest, old, config = [] } = {}) {
  const dir = path.join(work, 'app' + i), n = SLOT * 10 + i, port = 17800 + n, rtmp = 19360 + n, plat = 19460 + n, gh = 17900 + n; fs.cpSync(dist, dir, { recursive: true });
  const x = { rtmp, downloads: 0, plat: platform(plat), dir };
  http.createServer((q, r) => { if (q.url === '/z') { x.downloads++; return r.end(zip); } r.end(JSON.stringify({ tag_name: 'v' + NEW, assets: [{ name: `VantixDelay-${NEW}-win64.zip`, digest: 'sha256:' + (digest || crypto.createHash('sha256').update(zip).digest('hex')), browser_download_url: `http://127.0.0.1:${gh}/z` }] })); }).listen(gh, '127.0.0.1');
  if (old) for (const [a, b] of [['VantixDelay.exe', 'LightDelay.exe'], ['vdelay.exe', 'ldelay.exe']]) fs.renameSync(path.join(dir, a), path.join(dir, b));
  profile(path.join(work, 'home' + i), rtmp, port);
  const env = { ...process.env, VANTIXDELAY_HOME: path.join(work, 'home' + i), VANTIXDELAY_UPDATE_URL: `http://127.0.0.1:${gh}/latest` };
  x.cli = (...a) => new Promise(r => { const c = spawn(path.join(dir, old ? 'ldelay.exe' : 'vdelay.exe'), a, { env }); let o = ''; c.stdout.on('data', d => o += d); c.on('close', () => r(o.trim())); });
  x.status = async () => { try { return JSON.parse(await x.cli('status', '--json')); } catch { return {}; } };
  x.until = async (v, s) => { for (const end = Date.now() + s * 1000; Date.now() < end; await sleep(300)) if ((await x.status()).version === v) return; assert.fail(`still ${(await x.status()).version}, wanted ${v}`); };
  for (const a of [['dest', 'edit', 'twitch', '--url', `rtmp://127.0.0.1:${plat}/app`], ...config]) await x.cli(...a.map(String));
  spawn(path.join(dir, old ? 'LightDelay.exe' : 'VantixDelay.exe'), ['--tray'], { env });
  x.ready = async () => { for (let n = 0; n < 40; n++, await sleep(150)) { const s = await x.status(); if (s.version) return s.version; } assert.fail('did not start'); };
  return x;
}
const cases = {
  'installs a new version when idle and keeps settings': async x => { await x.ready(); await x.until(NEW, 20); assert.equal(await x.cli('--version'), NEW); assert.equal(JSON.parse(await x.cli('config', '--json')).rtmpPort, x.rtmp); assert((await x.status()).destinations[0].url.includes('127.0.0.1')); },
  'never updates during a stream or its delayed end': async x => {
    const old = await x.ready(), o = await obs({ port: x.rtmp }); await sleep(7000); assert.equal((await x.status()).version, old, 'updated while live');
    await x.cli('set', '4'); await sleep(2000); o.stop(); await sleep(1500); let s = await x.status(); assert.equal(s.version, old, 'updated during the delayed end'); assert.notEqual(s.state, 'offline');
    await sleep(6000); s = await x.status(); assert.equal(s.state, 'offline'); assert.equal(s.version, old, 'dropped the delay set for the next stream');
    assert.equal(x.plat.connects, 1); assert.equal(x.plat.ended, 1); await x.cli('live'); await x.until(NEW, 15);
  },
  'rejects a damaged download': async x => { const old = await x.ready(); await sleep(8000); assert.equal((await x.status()).version, old); assert(x.downloads > 0); },
  'rejects a release that contains the wrong version': async x => { const old = await x.ready(); await sleep(8000); assert.equal((await x.status()).version, old); assert(x.downloads > 0); },
  'a copy named LightDelay gets the new names and keeps the old ones working': async x => {
    await x.ready(); await x.until(NEW, 20); const run = n => new Promise(r => execFile(path.join(x.dir, n), ['--version'], (e, o) => r(o.trim())));
    assert(fs.existsSync(path.join(x.dir, 'VantixDelay.exe'))); for (const n of ['vdelay.exe', 'ldelay.exe']) assert.equal(await run(n), NEW, n);
    assert(fs.readFileSync(path.join(x.dir, 'LightDelay.exe')).equals(fs.readFileSync(path.join(x.dir, 'VantixDelay.exe'))));
  },
  'does nothing when updates are turned off': async x => { const old = await x.ready(); await sleep(8000); assert.equal((await x.status()).version, old); assert.equal(x.downloads, 0); },
};
const opts = [{}, {}, { digest: '0'.repeat(64) }, { zip: stale }, { old: true }, { config: [['config', 'autoUpdate', 'false']] }];
(async () => {
  let failed = 0;
  await Promise.all(Object.entries(cases).map(async ([n, f], i) => { let x; try { x = await app(i, opts[i]); await f(x); console.log('ok   ' + n); } catch (e) { failed++; console.log('FAIL ' + n + '\n     ' + e.message); } if (x) await x.cli('stop'); }));
  await sleep(1000); try { fs.rmSync(work, { recursive: true, force: true }); } catch { }
  console.log(failed ? failed + ' failed' : 'all passed'); process.exit(failed ? 1 : 0);
})();
