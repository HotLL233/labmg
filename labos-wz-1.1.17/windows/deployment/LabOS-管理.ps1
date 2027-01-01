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
    if ((Get-LabOSProcess).Count -gt 0) {
        Write-Host 'LabOS 已经在运行。'
        return
    }

    Start-Process -FilePath $appPath -ArgumentList '--background' -WorkingDirectory $appRoot
    Start-Sleep -Seconds 2
    if ((Get-LabOSProcess).Count -eq 0) {
        throw 'LabOS 启动失败。'
    }
    Write-Host 'LabOS 已启动。'
}

function Stop-LabOS {
    $running = Get-LabOSProcess
    if ($running.Count -eq 0) {
        Write-Host 'LabOS 当前未运行。'
        return
    }

    $running | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
    Start-Sleep -Seconds 1
    if ((Get-LabOSProcess).Count -gt 0) {
        throw 'LabOS 停止失败。'
    }
    Write-Host 'LabOS 已停止。'
}

switch ($Action) {
    'start' { Start-LabOS }
    'stop' { Stop-LabOS }
    'restart' { Stop-LabOS; Start-LabOS }
    'status' {
        if ((Get-LabOSProcess).Count -gt 0) {
            Write-Host 'LabOS 正在运行。'
        } else {
            Write-Host 'LabOS 当前未运行。'
        }
        try {
            $response = Invoke-WebRequest 'http://127.0.0.1:8188/' -UseBasicParsing -TimeoutSec 3
            Write-Host "HTTP 状态 $($response.StatusCode)。"
        } catch {
            Write-Host 'HTTP 服务当前不可访问。'
        }
    }
}
