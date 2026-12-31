# VantixDelay

Add, change or remove stream delay while you are live, without restarting OBS. VantixDelay is a small Windows app with a full command line.

![VantixDelay dashboard](docs/dashboard.png)

- **Instant:** a delay is on, or off, at the next keyframe. The stream never disconnects.
- **ARM and GO:** prepare a delay without viewers noticing, then apply it with one press. The buffer fills in the background, so GO never waits once it says *Ready*.
- **Several platforms at once:** Twitch, YouTube, Kick, TikTok or any RTMP/RTMPS server. Keep some always live if you like.
- **OBS overlay:** one small pill that shows `LIVE` or your delay, and widens for a moment when it changes. 6 styles and 12 colours, updated in OBS right away.
- **Twitch VOD track:** passes on the second sound track from OBS 30.2 or later, so music can stay in the live stream and out of the VOD. See **Setup** in the app.
- **OBS dock**, Stream Deck commands and global hotkeys.
- **Says what is wrong:** it warns when OBS sends keyframes too rarely, or a higher bitrate than Kick accepts.
- **English, French and Polish.** It can start with Windows and wait in the notification area.
- **Private:** it only listens on your own PC. There is no account and no telemetry (only the update check contacts GitHub), and saved stream keys are encrypted for your Windows user.

## Install

Open PowerShell and run:

```powershell
irm https://vantixfps.pl/delay | iex
```

Then open the app:

```powershell
vdelay start
```

The short address redirects PowerShell to [install.ps1](install.ps1) in this repository. This installs VantixDelay for your user in `%LOCALAPPDATA%\Programs\VantixDelay`, checks the download, adds `vdelay` to your PATH and creates a Start menu shortcut. It needs 64-bit Windows 10 or 11, and no administrator rights. VantixDelay then keeps itself up to date.

Prefer to do it by hand? Download the zip from [Releases](https://github.com/kl0xzewiakk/VantixDelay/releases) and extract it to a permanent folder. The app is not code-signed, so Windows may show a SmartScreen warning the first time.

## Updates

VantixDelay checks GitHub for a new release when it opens and every 6 hours. It verifies the download, installs it and reopens itself. It never does this while you are streaming, while the delayed end of a stream is still playing, within a minute after a stream, or while a delay is set for your next stream. It also waits while you are using the window.

To look for an update right now, press **Settings > Check for updates**.

Turn automatic updates off under **Settings > Update automatically** or with `vdelay config autoUpdate false`. Version 1.0.0 has no updater, so run the install command once to get past it. `vdelay run` (no window) does not update itself.

### It was called LightDelay before

Older copies update to VantixDelay by themselves. Settings and stream keys stay, in the folders they were in. `ldelay`, `LightDelay.exe` and the stream key `lightdelay-local-key` in OBS keep working too.

## Resource use

Measured with version 1.2.15, with the window open and a 6 Mbps, 60 fps stream, on a 12-thread PC with 16 GB of RAM:

| | CPU | Memory (working set) |
|---|---|---|
| Idle | 0.03% | 26 MB (0.16%) |
| Live, 60 s buffer filling | 0.04% | 34 MB (0.21%) |
| 30 s delay | 0.00% | 36 MB (0.22%) |

Sending video always takes a little CPU, so it is close to zero while streaming, not exactly zero. The buffer uses about 8 MB of RAM; longer delays continue in a file in `%APPDATA%\VantixDelay` that is deleted when the stream ends. Run `node tests/measure.js` to measure your own PC.

## Set up OBS

1. **Settings > Stream:** choose *Custom*, and set the server to `rtmp://127.0.0.1:1935/live` and the stream key to `vantixdelay-local-key`. Both have a copy button under **Setup** in VantixDelay.
2. **Your Twitch key:** paste it in VantixDelay under **Setup**. (Putting it straight in the Stream Key box in OBS also works.)
3. **Settings > Output:** set *Output Mode* to *Advanced*, and on the *Streaming* tab set the keyframe interval to 2 s. Advanced has its own settings, so choose your encoder and bitrate there again. Simple mode has no such setting, and with a custom server OBS then uses about 4 s at 60 fps. Twitch can show that as unstable, and a delay takes longer to switch. VantixDelay warns you when keyframes are too far apart.
4. For other platforms, open **Multi-stream** in VantixDelay and paste their server URL and key.
5. Optional: add `http://127.0.0.1:7788/overlay` as a 1920x1080 Browser Source, and `http://127.0.0.1:7788/` as a Custom Browser Dock. To place the overlay before you go live, turn on **Overlay > Show in OBS without a stream**.

When a delay turns on, viewers see the last seconds again. When it turns off, they skip ahead to live. If you set a delay before going live, your channel starts that much later, so nothing is shown early.

## Command line

`vdelay.exe` controls the running app. The install command makes it available in every terminal.

```
vdelay start                 open the app (or: vdelay run, without a window)
vdelay set 30                30 seconds of delay
vdelay lag 5                 viewers are 5 seconds behind anyway; delays then mean the total they see
vdelay arm 30                prepare 30 seconds without applying it
vdelay go                    apply the prepared delay (vdelay disarm forgets it)
vdelay toggle                switch between live and the last delay
vdelay live                  back to live
vdelay status --json         state for scripts
vdelay watch                 print every change
vdelay mode instant|overlay
vdelay dest add kick --url rtmps://... --key-prompt
vdelay --help                everything else
```

## Stream Deck

Open **Stream Deck** in VantixDelay and press **Download plugin**. Open the saved `VantixDelay.streamDeckPlugin` file and Stream Deck installs six buttons: *Delay on/off* (shows your current delay), *Set delay*, *Arm delay*, *GO*, *Add seconds* and *Back to live*. It needs Stream Deck 6.4 or newer.

Without the plugin, use `VantixDelay.exe toggle` in a *System > Open* action: the same commands as above, with no console window.

## Build and test

```
powershell -ExecutionPolicy Bypass -File build.ps1
node tests/e2e.js
node tests/streamdeck.js
cargo test --release
```

The app is written in Rust. The build needs Rust from [rustup.rs](https://rustup.rs); releases use the `x86_64-pc-windows-gnu` toolchain, which needs no Visual Studio. The tests need Node.js.

### Publish an update

Change `version` in [Cargo.toml](Cargo.toml) and [Cargo.lock](Cargo.lock) and push to `main`. When the tests pass, GitHub publishes the release and everyone's app updates itself. Pushes that keep the same version only run the tests.

## Limits

- Tested against simulated OBS and platform servers. Try a test stream before you rely on it.
- One video track per stream. Twitch Enhanced Broadcasting is not supported.

VantixDelay is an independent project, inspired by InstantDelay. It is not affiliated with InstantDelay, Twitch, YouTube, Kick, TikTok or OBS.

Designed by [www.vantixfps.pl](https://www.vantixfps.pl).

[MIT licence](LICENSE). The overlay uses the [Inter](https://github.com/rsms/inter) font under the [SIL Open Font License](assets/inter-LICENSE.txt).
