# Starts tests/fake-release.js for the installer test and waits until it answers. Stops with this shell's job.
Start-Process node "`"$PSScriptRoot\fake-release.js`"", 'test.zip', '17999' -WindowStyle Hidden
foreach ($i in 1..40) {
    try { Invoke-RestMethod http://127.0.0.1:17999/latest -TimeoutSec 2 | Out-Null; return } catch { Start-Sleep -Milliseconds 250 }
}
throw 'The fake release did not start'
