// Measures CPU and memory of the real window with a 6 Mbps, 60 fps stream long enough to reach the buffer's RAM cap. About a minute.
'use strict';
const fs = require('fs'), os = require('os'), path = require('path'), { spawn, spawnSync } = require('child_process'), { obs, platform } = require('./fakes');
const work = path.join(__dirname, '..', '.test-work'); fs.mkdirSync(work, { recursive: true });
const dist = path.join(__dirname, '..', 'dist'), home = fs.mkdtempSync(path.join(work, 'measure-')), shots = process.argv[2];
const env = { ...process.env, LIGHTDELAY_HOME: home }, sleep = ms => new Promise(r => setTimeout(r, ms));
const cli = (...a) => spawnSync(path.join(dist, 'ldelay.exe'), a, { env, encoding: 'utf8' });
const ps = c => spawnSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-Command', c], { encoding: 'utf8' }).stdout.trim();
const read = pid => { const [c, p, w] = ps(`$p=Get-Process -Id ${pid}; '{0};{1};{2}' -f $p.TotalProcessorTime.TotalMilliseconds,$p.PrivateMemorySize64,$p.WorkingSet64`).split(';'); return { t: Date.now(), cpu: parseFloat(c.replace(',', '.')), priv: p / 1048576, ws: w / 1048576 }; };
const report = (n, a, b) => { const core = (b.cpu - a.cpu) / (b.t - a.t) * 100; console.log(`${n.padEnd(26)} CPU ${(core / os.cpus().length).toFixed(2)}% of this PC (${core.toFixed(2)}% of one core)   private ${b.priv.toFixed(0)} MB   working set ${b.ws.toFixed(0)} MB = ${(b.ws * 1048576 / os.totalmem() * 100).toFixed(2)}% of RAM`); };
const shot = (pid, n) => shots && ps(`& '${path.join(__dirname, '..', 'tools', 'screenshot.ps1')}' -ProcessId ${pid} -Out '${path.join(shots, n)}'`);
(async () => {
  cli('config', 'rtmpPort', '19349'); cli('config', 'httpPort', '17787'); cli('dest', 'edit', 'twitch', '--url', 'rtmp://127.0.0.1:19399/app');
  platform(19399); const app = spawn(path.join(dist, 'LightDelay.exe'), [], { env });
  await sleep(3000); let a = read(app.pid); await sleep(8000); report('Idle, window open', a, read(app.pid)); shot(app.pid, 'offline.png');
  const o = await obs({ port: 19349, fps: 60, gop: 120, kbps: 6000 });
  await sleep(4000); shot(app.pid, 'live.png'); a = read(app.pid); await sleep(20000); report('Live, window open', a, read(app.pid));
  await sleep(18000); cli('set', '30'); await sleep(3000); shot(app.pid, 'delayed.png'); a = read(app.pid); await sleep(12000); report('30 s delay, window open', a, read(app.pid));
  o.stop(); cli('live'); await sleep(500); cli('stop'); await sleep(700); fs.rmSync(home, { recursive: true, force: true }); process.exit(0);
})();
