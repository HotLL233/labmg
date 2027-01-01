param(
    [Parameter(Mandatory=$true)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [string]$RuntimeStage,
    [switch]$StageOnly,
    [string]$InnoCompiler = 'D:\APP\Inno Setup 6\ISCC.exe'
)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$build=Join-Path $PSScriptRoot 'build'
New-Item -ItemType Directory -Force -Path $build | Out-Null
$build=(Resolve-Path -LiteralPath $build).Path
if(-not $RuntimeStage) { $RuntimeStage = Join-Path $build 'stage' }
$seed=(Resolve-Path -LiteralPath $RuntimeStage).Path
$stage=Join-Path $build ('release-stage-'+$Version+'-'+[guid]::NewGuid().ToString('N').Substring(0,8))
$output=Join-Path $PSScriptRoot ('dist\LabOS-WZ-Setup-'+$Version+'-windows-x64.exe')
if(-not $StageOnly -and (Test-Path -LiteralPath $output)) { throw "安装包已存在，不会覆盖：$output" }
if(-not $StageOnly -and -not (Test-Path -LiteralPath $InnoCompiler)) { throw '未找到 Inno Setup 编译器' }
if(-not $stage.StartsWith($build.TrimEnd('\')+'\',[StringComparison]::OrdinalIgnoreCase)) { throw '暂存目录越界' }
$sourceManifest=Get-Content -LiteralPath (Join-Path $seed 'files.sha256.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$expected=@{};foreach($entry in $sourceManifest){$expected[[string]$entry.path]=[string]$entry.sha256}
New-Item -ItemType Directory -Path $stage | Out-Null
foreach($part in @('runtime','licenses','prerequisites')) {
    Copy-Item -LiteralPath (Join-Path $seed $part) -Destination (Join-Path $stage $part) -Recurse
    foreach($file in Get-ChildItem -LiteralPath (Join-Path $stage $part) -File -Recurse -Force){
        $relative=$file.FullName.Substring($stage.Length+1)
        if(-not $expected.ContainsKey($relative) -or (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash -ne $expected[$relative]) {throw "复用运行时文件校验失败：$relative"}
    }
}
foreach($entry in $sourceManifest){
    $relative=[string]$entry.path
    if($relative -match '^(runtime|licenses|prerequisites)[\\/]') {
        $dest=Join-Path $stage $relative
        if(-not (Test-Path -LiteralPath $dest -PathType Leaf)) {throw "复用运行时缺少文件：$relative"}
    }
}
& dotnet publish (Join-Path $PSScriptRoot 'Launcher\LabOS.csproj') -c Release -r win-x64 --self-contained true -o $stage "-p:Version=$Version"
if($LASTEXITCODE -ne 0){throw "启动器构建失败：$LASTEXITCODE"}
$csc=Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
& $csc /nologo /optimize+ /target:winexe /reference:System.Web.Extensions.dll /reference:System.Windows.Forms.dll "/out:$stage\LabOSUpgradePreflight.exe" (Join-Path $PSScriptRoot 'Preflight\Program.cs') (Join-Path $PSScriptRoot 'Preflight\OnlineUpdate.cs')
if($LASTEXITCODE -ne 0){throw "升级预检构建失败：$LASTEXITCODE"}
New-Item -ItemType Directory -Path (Join-Path $stage 'app'),(Join-Path $stage 'sql') | Out-Null
Copy-Item -LiteralPath (Join-Path $root 'web\LICENSE') -Destination (Join-Path $stage 'licenses\Art-Design-Pro-LICENSE.txt')
Copy-Item -LiteralPath (Join-Path $root 'backend-rust\target\release\labos-wz-server.exe') -Destination (Join-Path $stage 'app\labos-wz-server.exe')
Copy-Item -LiteralPath (Join-Path $root 'web\dist') -Destination (Join-Path $stage 'web') -Recurse
Get-ChildItem -LiteralPath (Join-Path $root 'sql') -File -Filter '*.sql' | Copy-Item -Destination (Join-Path $stage 'sql')
Copy-Item -LiteralPath (Join-Path $PSScriptRoot '使用说明.txt') -Destination $stage
$files=Get-ChildItem -LiteralPath $stage -File -Recurse | ForEach-Object {
    [pscustomobject]@{path=$_.FullName.Substring($stage.Length+1);sha256=(Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash}
}
$files | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath (Join-Path $stage 'files.sha256.json') -Encoding utf8
Write-Output "STAGE=$stage"
if($StageOnly){return}
& $InnoCompiler "/DAppVersion=$Version" "/DStageDir=$stage" (Join-Path $PSScriptRoot 'installer\LabOS.iss')
if($LASTEXITCODE -ne 0){throw "安装包构建失败：$LASTEXITCODE"}
if(-not (Test-Path -LiteralPath $output -PathType Leaf)){throw '安装包不存在'}
Write-Output "INSTALLER=$output"
$hash=(Get-FileHash -LiteralPath $output -Algorithm SHA256).Hash
"$hash  $([IO.Path]::GetFileName($output))" | Set-Content -LiteralPath ([IO.Path]::ChangeExtension($output,'sha256')) -Encoding ascii
Write-Output ('SHA256='+$hash)
