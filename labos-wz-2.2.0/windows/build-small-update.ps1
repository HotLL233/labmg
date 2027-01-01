param(
    [Parameter(Mandatory=$true)][string]$ReleaseStage,
    [string]$BaseReleaseStage,
    [string]$OutputDirectory = (Join-Path $PSScriptRoot 'dist'),
    [string]$InnoCompiler = 'D:\APP\Inno Setup 6\ISCC.exe'
)
$ErrorActionPreference = 'Stop'
$source = (Resolve-Path -LiteralPath $ReleaseStage).Path
$version = (Get-Item -LiteralPath (Join-Path $source 'LabOS.dll')).VersionInfo.ProductVersion
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw '无效的完整发布暂存目录' }
$output = Join-Path (Resolve-Path -LiteralPath $OutputDirectory).Path "LabOS-WZ-Update-$version-windows-x64.exe"
if (Test-Path -LiteralPath $output) { throw "小升级包已存在，不会覆盖：$output" }
$stage = Join-Path $PSScriptRoot ('build\small-update-' + $version + '-' + [guid]::NewGuid().ToString('N').Substring(0,8))
$manifest = @(Get-Content -LiteralPath (Join-Path $source 'files.sha256.json') -Raw | ConvertFrom-Json)
$replace = '^(app|sql|web)\\|^(LabOS\.(exe|dll|deps\.json|runtimeconfig\.json)|LabOSUpgradePreflight\.exe|使用说明\.txt)$'
$fromVersion = $version
$prior = @{}
if ($BaseReleaseStage) {
    $base = (Resolve-Path -LiteralPath $BaseReleaseStage).Path
    $fromVersion = (Get-Item -LiteralPath (Join-Path $base 'LabOS.dll')).VersionInfo.ProductVersion
    if ($fromVersion -notmatch '^\d+\.\d+\.\d+$' -or ([version]$fromVersion -ge [version]$version)) { throw '原版本必须早于目标版本' }
    Get-Content -LiteralPath (Join-Path $base 'files.sha256.json') -Raw | ConvertFrom-Json | ForEach-Object { $prior[$_.path] = $_.sha256 }
}
$payload = @($manifest | Where-Object { $_.path -match $replace -and (!$BaseReleaseStage -or $prior[$_.path] -ne $_.sha256 -or $_.path -eq 'LabOSUpgradePreflight.exe') })
$files = @{}; foreach ($entry in $payload) { $files[$entry.path] = $true }
$reuse = @($manifest | Where-Object { !$files.ContainsKey($_.path) })
if ($BaseReleaseStage) {
    foreach ($entry in $reuse) {
        if ($prior[$entry.path] -ne $entry.sha256) { throw "运行环境差异无法复用：$($entry.path)。请发布完整安装包。" }
    }
}
foreach ($path in @('LabOS.dll','LabOS.exe','runtime\java\bin\java.exe','app\labos-wz-server.exe','web\index.html')) {
    if ($path -notin $manifest.path) { throw "完整发布清单缺少：$path" }
}
New-Item -ItemType Directory -Path $stage | Out-Null
foreach ($entry in $payload) {
    $inputFile = [IO.Path]::GetFullPath((Join-Path $source $entry.path))
    $destination = [IO.Path]::GetFullPath((Join-Path $stage $entry.path))
    if (-not $inputFile.StartsWith($source+'\',[StringComparison]::OrdinalIgnoreCase) -or
        -not $destination.StartsWith($stage+'\',[StringComparison]::OrdinalIgnoreCase) -or
        (Get-FileHash -LiteralPath $inputFile).Hash -ne $entry.sha256) { throw "完整发布文件校验失败：$($entry.path)" }
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $destination) | Out-Null
    Copy-Item -LiteralPath $inputFile -Destination $destination
}
ConvertTo-Json -InputObject $manifest -Depth 3 | Set-Content -LiteralPath (Join-Path $stage 'files.sha256.json') -Encoding utf8
ConvertTo-Json -InputObject $reuse -Depth 3 | Set-Content -LiteralPath (Join-Path $stage 'reuse.sha256.json') -Encoding utf8
& $InnoCompiler /Qp "/O$([IO.Path]::GetDirectoryName($output))" /DSmallUpdate "/DAppVersion=$version" "/DFromVersion=$fromVersion" "/DStageDir=$stage" (Join-Path $PSScriptRoot 'installer\LabOS.iss')
if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $output -PathType Leaf)) { throw '小升级包构建失败' }
$digest = (Get-FileHash -LiteralPath $output).Hash
"$digest  $([IO.Path]::GetFileName($output))" | Set-Content -LiteralPath ([IO.Path]::ChangeExtension($output,'sha256')) -Encoding ascii
Get-Item -LiteralPath $output | Select-Object FullName,Length
