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
    $running | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
    Start-Sleep -Seconds 1
    if ((Get-LabOSProcess).Count -gt 0) { throw 'LabOS failed to stop.' }
    Write-Host 'LabOS stopped.'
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
