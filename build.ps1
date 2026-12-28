# Builds VantixDelay with Rust: programs that need nothing else installed, without the paths of this PC in them.
param([string]$Out = (Join-Path $PSScriptRoot 'dist'))
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$cargo=cargo$([char]0x1f)--remap-path-prefix=$PSScriptRoot=vantixdelay$([char]0x1f)-Ctarget-feature=+crt-static"
$exe = if (Get-Command cargo -ErrorAction SilentlyContinue) { 'cargo' } else { "$cargo\bin\cargo.exe" }
& $exe build --release --locked --manifest-path "$PSScriptRoot\Cargo.toml" --target-dir "$PSScriptRoot\target"
if ($LASTEXITCODE) { throw 'The build failed' }
New-Item -ItemType Directory -Force $Out | Out-Null
Copy-Item "$PSScriptRoot\target\release\VantixDelay.exe", "$PSScriptRoot\target\release\vdelay.exe" $Out
Get-ChildItem "$Out\*.exe" | Select-Object Name, Length
