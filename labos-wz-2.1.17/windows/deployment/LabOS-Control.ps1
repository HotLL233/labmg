param(
    [ValidateSet('start', 'stop', 'restart', 'status')]
    [string]$Action = 'status'
)

$ErrorActionPreference = 'Stop'
$appRoot = 'D:\APP\labos-wz-a'
$appPath = Join-Path $appRoot 'LabOS.exe'

function Get-LabOSProcess {
    @(Get-CimInstance Win32_Process -Filter "Name='LabOS.exe'" |
        Where-Object { $_.ExecutablePath -eq $appPath })
}

function Start-LabOS {
    if ((Get-LabOSProcess).Count -gt 0) { Write-Host 'LabOS is already running.'; return }
    Start-ScheduledTask -TaskName 'LabOS-WZ-A'
    for ($attempt = 0; $attempt -lt 15; $attempt++) {
        Start-Sleep -Seconds 1
        try {
            $response = Invoke-WebRequest 'http://127.0.0.1:8188/' -UseBasicParsing -TimeoutSec 2
            if ($response.StatusCode -eq 200) {
                Write-Host 'LabOS started.'
                return
            }
        } catch {
        }
    }
    if ((Get-LabOSProcess).Count -eq 0) { throw 'LabOS failed to start.' }
    throw 'LabOS process started, but HTTP service did not become ready.'
}

function Stop-LabOS {
    $running = Get-LabOSProcess
    if ($running.Count -eq 0) { Write-Host 'LabOS is not running.'; return }
    # Request graceful shutdown via Launcher named pipe so PostgreSQL exits via pg_ctl -m fast stop.
    $graceful = $false
    try {
        $stopProc = Start-Process -FilePath $appPath -ArgumentList '--stop' -WorkingDirectory $appRoot -PassThru
        if ($stopProc.WaitForExit(60000) -and $stopProc.ExitCode -eq 0) {
            $deadline = (Get-Date).AddSeconds(10)
            while ((Get-Date) -lt $deadline -and (Get-LabOSProcess).Count -gt 0) {
                Start-Sleep -Milliseconds 300
            }
            $graceful = (Get-LabOSProcess).Count -eq 0
        } elseif (-not $stopProc.HasExited) {
            Stop-Process -Id $stopProc.Id -Force -ErrorAction SilentlyContinue
        }
    } catch {
        Write-Warning "Graceful stop failed: $($_.Exception.Message)"
    }
    $remaining = Get-LabOSProcess
    if ($remaining.Count -gt 0) {
        Write-Warning 'Graceful stop timed out; forcing termination.'
        $remaining | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
        Start-Sleep -Seconds 1
    }
    if ((Get-LabOSProcess).Count -gt 0) { throw 'LabOS failed to stop.' }
    if ($graceful) { Write-Host 'LabOS stopped gracefully.' } else { Write-Host 'LabOS stopped (forced fallback).' }
}

switch ($Action) {
    'start' { Start-LabOS }
    'stop' { Stop-LabOS }
    'restart' { Stop-LabOS; Start-LabOS }
    'status' {
        if ((Get-LabOSProcess).Count -gt 0) { Write-Host 'LabOS is running.' } else { Write-Host 'LabOS is not running.' }
        try { $response = Invoke-WebRequest 'http://127.0.0.1:8188/' -UseBasicParsing -TimeoutSec 3; Write-Host "HTTP $($response.StatusCode)." } catch { Write-Host 'HTTP service is unavailable.' }
    }
}
