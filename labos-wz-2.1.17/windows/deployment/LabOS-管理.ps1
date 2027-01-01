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

    # 先通过启动器 --stop 触发 pg_ctl -m fast stop 正常落盘关库，超时再强制兜底。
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
        Write-Warning "优雅停止失败：$($_.Exception.Message)"
    }
    $remaining = Get-LabOSProcess
    if ($remaining.Count -gt 0) {
        Write-Warning '优雅停止超时，执行强制结束兜底。'
        $remaining | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
        Start-Sleep -Seconds 1
    }
    if ((Get-LabOSProcess).Count -gt 0) {
        throw 'LabOS 停止失败。'
    }
    if ($graceful) {
        Write-Host 'LabOS 已优雅停止。'
    } else {
        Write-Host 'LabOS 已停止（强制兜底）。'
    }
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
