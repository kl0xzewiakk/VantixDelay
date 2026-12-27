# Builds LightDelay with the C# compiler that ships with Windows. No SDK needed.
param([string]$Out = (Join-Path $PSScriptRoot 'dist'))
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$csc = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
New-Item -ItemType Directory -Force $out | Out-Null
$core = 'Json','Config','MediaBuffer','Rtmp','Output','Engine','Http','Cli','Version','Updater','AssemblyInfo' | ForEach-Object { "$root\src\$_.cs" }
$common = '/nologo','/optimize+','/debug-','/platform:anycpu','/warn:4','/warnaserror+','/codepage:65001',"/win32icon:$root\assets\lightdelay.ico",
    '/r:System.dll','/r:System.Core.dll','/r:System.Security.dll','/r:System.IO.Compression.dll',
    "/resource:$root\web\dock.html,dock.html","/resource:$root\web\overlay.html,overlay.html","/resource:$root\assets\inter.woff2,inter.woff2"
& $csc $common /target:winexe "/out:$out\LightDelay.exe" "/win32manifest:$root\src\app.manifest" /r:System.Drawing.dll /r:System.Windows.Forms.dll $core "$root\src\Draw.cs" "$root\src\OverlayArt.cs" "$root\src\MainForm.cs"
if ($LASTEXITCODE) { throw 'LightDelay.exe failed to build' }
& $csc $common /target:exe "/out:$out\ldelay.exe" $core "$root\src\CliMain.cs"
if ($LASTEXITCODE) { throw 'ldelay.exe failed to build' }
Get-ChildItem $out\*.exe | Select-Object Name, Length
