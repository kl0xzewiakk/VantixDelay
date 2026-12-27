# Installs or updates LightDelay for the current user. No administrator rights needed.
#   irm https://vantixfps.pl/delay | iex
# Optional: set $env:LIGHTDELAY_DIR first to choose the folder.
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $dir = $env:LIGHTDELAY_DIR
    if (-not $dir) { $dir = Join-Path $env:LOCALAPPDATA 'Programs\LightDelay' }
    $cli = Join-Path $dir 'ldelay.exe'

    # Updating: never interrupt a stream.
    if (Test-Path $cli) {
        # Windows PowerShell 5.1 turns redirected error output into an exception under Stop.
        $ErrorActionPreference = 'Continue'
        $state = & $cli status --json 2>$null
        $running = $LASTEXITCODE -eq 0
        $ErrorActionPreference = 'Stop'
        if ($running) {
            if (($state | ConvertFrom-Json).state -ne 'offline') { throw 'LightDelay is streaming. Stop the stream in OBS, then run this again.' }
            & $cli stop | Out-Null
            Start-Sleep -Seconds 1
        }
    }

    Write-Host 'Downloading LightDelay...'
    $headers = @{ 'User-Agent' = 'LightDelay-installer' }
    # Only for the automatic tests: GitHub's shared machines run out of anonymous requests.
    if ($env:LIGHTDELAY_CI_TOKEN) { $headers.Authorization = "Bearer $env:LIGHTDELAY_CI_TOKEN" }
    $release = Invoke-RestMethod 'https://api.github.com/repos/kl0xzewiakk/LightDelay/releases/latest' -Headers $headers
    $asset = $release.assets | Where-Object { $_.name -like 'LightDelay-*-win64.zip' } | Select-Object -First 1
    if (-not $asset) { throw 'The latest release has no Windows download.' }
    New-Item -ItemType Directory -Force $dir | Out-Null
    $zip = Join-Path $dir 'download.zip'
    try {
        Invoke-WebRequest $asset.browser_download_url -OutFile $zip -UseBasicParsing
        if ($asset.digest -notlike 'sha256:*') { throw 'GitHub did not provide a checksum for the download.' }
        if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $asset.digest.Substring(7)) { throw 'The download is damaged. Run the command again.' }
        Expand-Archive $zip -DestinationPath $dir -Force
    }
    finally { Remove-Item $zip -Force -ErrorAction SilentlyContinue }

    if (-not $env:LIGHTDELAY_PORTABLE) {
        # Edit the raw registry value so entries such as %USERPROFILE% stay as they are.
        $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
        $path = [string]$key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
        if (($path -split ';') -notcontains $dir) {
            $key.SetValue('Path', (($path.TrimEnd(';') + ';' + $dir).TrimStart(';')), 'ExpandString')
            # Setting any variable through .NET tells Windows that the environment changed.
            [Environment]::SetEnvironmentVariable('LIGHTDELAY_REFRESH', $null, 'User')
        }
        $key.Close()
        $link = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path ([Environment]::GetFolderPath('Programs')) 'LightDelay.lnk'))
        $link.TargetPath = Join-Path $dir 'LightDelay.exe'
        $link.WorkingDirectory = $dir
        $link.Save()
    }
    if (($env:Path -split ';') -notcontains $dir) { $env:Path += ";$dir" }

    Write-Host "LightDelay $(& $cli --version) is installed in $dir"
    Write-Host 'Open it with:  ldelay start'
}
