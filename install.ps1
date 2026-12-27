# Installs or updates VantixDelay for the current user. No administrator rights needed.
#   irm https://vantixfps.pl/delay | iex
# Optional: set $env:VANTIXDELAY_DIR first to choose the folder.
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $dir = $env:VANTIXDELAY_DIR
    if (-not $dir) {
        $dir = Join-Path $env:LOCALAPPDATA 'Programs\VantixDelay'
        # The app was called LightDelay before. Such a copy stays in its folder, so Stream Deck buttons keep working.
        $before = Join-Path $env:LOCALAPPDATA 'Programs\LightDelay'
        if (-not (Test-Path "$dir\vdelay.exe") -and (Test-Path "$before\ldelay.exe")) { $dir = $before }
    }
    $cli = Join-Path $dir 'vdelay.exe'
    $old = Join-Path $dir 'ldelay.exe'
    $current = $cli, $old | Where-Object { Test-Path $_ } | Select-Object -First 1

    # Updating: never interrupt a stream.
    if ($current) {
        # Windows PowerShell 5.1 turns redirected error output into an exception under Stop.
        $ErrorActionPreference = 'Continue'
        $state = & $current status --json 2>$null
        $running = $LASTEXITCODE -eq 0
        $ErrorActionPreference = 'Stop'
        if ($running) {
            if (($state | ConvertFrom-Json).state -ne 'offline') { throw 'VantixDelay is streaming. Stop the stream in OBS, then run this again.' }
            & $current stop | Out-Null
            Start-Sleep -Seconds 1
        }
    }

    Write-Host 'Downloading VantixDelay...'
    $headers = @{ 'User-Agent' = 'VantixDelay-installer' }
    $api = 'https://api.github.com/repos/kl0xzewiakk/VantixDelay/releases/latest'
    # Only for the automatic tests, and only from this PC.
    if ($env:VANTIXDELAY_UPDATE_URL -like 'http://127.0.0.1:*') { $api = $env:VANTIXDELAY_UPDATE_URL }
    $release = Invoke-RestMethod $api -Headers $headers
    $asset = $release.assets | Where-Object { $_.name -like 'VantixDelay-*-win64.zip' } | Select-Object -First 1
    if (-not $asset) { throw 'The latest release has no Windows download.' }
    New-Item -ItemType Directory -Force $dir | Out-Null
    $zip = Join-Path $dir 'download.zip'
    try {
        Invoke-WebRequest $asset.browser_download_url -OutFile $zip -UseBasicParsing
        if ($asset.digest -notlike 'sha256:*') { throw 'GitHub did not provide a checksum for the download.' }
        if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $asset.digest.Substring(7)) { throw 'The download is damaged. Run the command again.' }
        Expand-Archive $zip -DestinationPath $dir -Force
        if (Test-Path $old) {
            Copy-Item $cli $old -Force
            Copy-Item (Join-Path $dir 'VantixDelay.exe') (Join-Path $dir 'LightDelay.exe') -Force
        }
    }
    finally { Remove-Item $zip -Force -ErrorAction SilentlyContinue }

    if (-not $env:VANTIXDELAY_PORTABLE) {
        # Edit the raw registry value so entries such as %USERPROFILE% stay as they are.
        $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
        $path = [string]$key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
        if (($path -split ';') -notcontains $dir) {
            $key.SetValue('Path', (($path.TrimEnd(';') + ';' + $dir).TrimStart(';')), 'ExpandString')
            # Setting any variable through .NET tells Windows that the environment changed.
            [Environment]::SetEnvironmentVariable('VANTIXDELAY_REFRESH', $null, 'User')
        }
        $key.Close()
        $shell = New-Object -ComObject WScript.Shell
        $menu = [Environment]::GetFolderPath('Programs')
        $oldLink = Join-Path $menu 'LightDelay.lnk'
        if ((Test-Path $oldLink) -and $shell.CreateShortcut($oldLink).TargetPath -eq (Join-Path $dir 'LightDelay.exe')) { Remove-Item $oldLink }
        $link = $shell.CreateShortcut((Join-Path $menu 'VantixDelay.lnk'))
        $link.TargetPath = Join-Path $dir 'VantixDelay.exe'
        $link.WorkingDirectory = $dir
        $link.Save()
    }
    if (($env:Path -split ';') -notcontains $dir) { $env:Path += ";$dir" }

    Write-Host "VantixDelay $(& $cli --version) is installed in $dir"
    Write-Host 'Open it with:  vdelay start'
}
