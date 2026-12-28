# VantixDelay in Rust (in progress)

The engine and the `vdelay` command, rewritten from `src/*.cs`. The window, tray icon, updater and Stream Deck plugin are still C# only, and releases are built from C#.

    cargo build --release
    cargo test --release

To run the shared tests against this version, copy `target/release/vdelay.exe` to a folder and set `VANTIXDELAY_DIST` to it, then run `node tests/e2e.js` and `node tests/stability.js` from the main folder.

The encrypted connection has its own tests: start `node tls-echo.js 19560 <file.pfx>` with a self-signed certificate (password `x`), set `TLS_ECHO=19560` and run `cargo test --release -- --ignored`.
