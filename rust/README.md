# VantixDelay in Rust

The whole app rewritten from `src/*.cs`: engine, `vdelay` command, window, tray icon, hotkeys, updates and Stream Deck plugin. Releases are still built from C#. Both versions use the same settings, file names and ports, look the same, and can update to each other. The version number, icon, manifest and web pages come from the C# folders, so there is one copy of each.

    powershell -ExecutionPolicy Bypass -File build.ps1
    cargo test --release

To run the shared tests against this version, set `VANTIXDELAY_DIST` to the full path of `rust/dist` and run the scripts in `tests`. `update.js` builds the next release from C#; to update to Rust instead, set `VANTIXDELAY_NEXT` to a folder with both programs built as version 99.0.0. Two runs at once need `VANTIXDELAY_SLOT=1` for one of them, and their own `VANTIXDELAY_NEXT` folder.

The encrypted connection has its own tests: start `node tls-echo.js 19560 <file.pfx>` with a self-signed certificate (password `x`), set `TLS_ECHO=19560` and run `cargo test --release -- --ignored`.
