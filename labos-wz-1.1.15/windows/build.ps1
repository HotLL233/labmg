param(
    [string]$InnoCompiler = 'D:\APP\Inno Setup 6\ISCC.exe',
    [string]$JavaHome = $env:JAVA_HOME,
    [string]$Version = '1.1.15',
    [switch]$SkipAppBuild,
    [switch]$StageOnly,
    [string]$WebDist
)
$ErrorActionPreference='Stop'
$root=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not $WebDist) { $WebDist = Join-Path $root 'web\dist' }
$build=Join-Path $PSScriptRoot 'build'
$cache=Join-Path $build 'downloads'
$stage=Join-Path $build 'stage'
New-Item -ItemType Directory -Force $cache | Out-Null
function Reset-BuildFolder([string]$path) {
    $absolute=[IO.Path]::GetFullPath($path)
    $boundary=[IO.Path]::GetFullPath($build).TrimEnd('\')+'\'
    if (-not $absolute.StartsWith($boundary,[StringComparison]::OrdinalIgnoreCase)) { throw "Refusing to remove outside build: $absolute" }
    if(Test-Path -LiteralPath $absolute) { Remove-Item -LiteralPath $absolute -Recurse -Force }
    New-Item -ItemType Directory -Force $absolute | Out-Null
}
function Check-Exit([string]$action) { if($LASTEXITCODE -ne 0) {throw "$action failed: $LASTEXITCODE"} }
$sources=Get-Content -LiteralPath (Join-Path $PSScriptRoot 'runtime-sources.json') -Raw | ConvertFrom-Json
foreach($name in @('java','postgresql','garnet','dotnet10','caddy','vcredist')) {
    $item=$sources.$name;$file=Join-Path $cache $item.file
    if(-not (Test-Path -LiteralPath $file)) { Invoke-WebRequest -Uri $item.url -OutFile ($file+'.part');Move-Item -LiteralPath ($file+'.part') -Destination $file }
    $algorithm=if($item.sha512){'SHA512'}else{'SHA256'}
    $expected=if($item.sha512){$item.sha512}else{$item.sha256}
    if((Get-FileHash -LiteralPath $file -Algorithm $algorithm).Hash -ne $expected) {throw "Checksum mismatch: $name. Do not automatically trust an updated download."}
}
$vcSignature=Get-AuthenticodeSignature (Join-Path $cache $sources.vcredist.file)
if($vcSignature.Status -ne 'Valid' -or $vcSignature.SignerCertificate.Subject -notmatch 'Microsoft Corporation') {throw 'VC++ redistributable signature is not trusted Microsoft code.'}
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid package version' }
if(-not $StageOnly -and (Test-Path -LiteralPath (Join-Path $PSScriptRoot "dist\LabOS-WZ-Setup-$Version-windows-x64.exe"))) { throw 'Installer already exists' }
if(-not $SkipAppBuild) {
    if(-not $JavaHome) {throw 'Set JAVA_HOME to a JDK 21 and put Maven and Node.js on PATH.'}
    $env:JAVA_HOME=$JavaHome;$env:PATH="$JavaHome\bin;$env:PATH"
    & mvn.cmd -B -ntp -f (Join-Path $root 'backend\pom.xml') verify;Check-Exit 'Maven verify'
    Push-Location (Join-Path $root 'web')
    try { & npm.cmd ci;Check-Exit 'npm ci'; & npm.cmd run build;Check-Exit 'Vue build' }finally{Pop-Location}
}
Reset-BuildFolder $stage
& dotnet publish (Join-Path $PSScriptRoot 'Launcher\LabOS.csproj') -c Release -r win-x64 --self-contained true -o $stage "-p:Version=$Version";Check-Exit '.NET publish'
$csc=Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
if (-not (Test-Path -LiteralPath $csc)) { throw 'Windows .NET Framework C# compiler not found' }
& $csc /nologo /optimize+ /target:winexe /reference:System.Web.Extensions.dll /reference:System.Windows.Forms.dll "/out:$stage\LabOSUpgradePreflight.exe" (Join-Path $PSScriptRoot 'Preflight\Program.cs') (Join-Path $PSScriptRoot 'Preflight\OnlineUpdate.cs');Check-Exit 'Upgrade preflight compile'
$framework=([xml](Get-Content -LiteralPath (Join-Path $PSScriptRoot 'Launcher\LabOS.csproj') -Raw)).Project.PropertyGroup.RuntimeFrameworkVersion
$nuget=if($env:NUGET_PACKAGES){$env:NUGET_PACKAGES}else{Join-Path $env:USERPROFILE '.nuget\packages'}

$unpack=Join-Path $build 'unpack';Reset-BuildFolder $unpack
foreach($name in @('java','postgresql','garnet','dotnet10','caddy')) {
    Expand-Archive -LiteralPath (Join-Path $cache $sources.$name.file) -DestinationPath (Join-Path $unpack $name)
}
$runtime=Join-Path $stage 'runtime';New-Item -ItemType Directory -Force $runtime | Out-Null
$jdk=(Get-ChildItem (Join-Path $unpack 'java') -Directory | Select-Object -First 1).FullName
& (Join-Path $jdk 'bin\jlink.exe') --module-path (Join-Path $jdk 'jmods') --add-modules ALL-MODULE-PATH --strip-debug --no-header-files --no-man-pages '--compress=zip-6' --output (Join-Path $runtime 'java');Check-Exit 'Java runtime image'
Copy-Item -LiteralPath (Join-Path $jdk 'NOTICE') -Destination (Join-Path $runtime 'java\NOTICE')
$pg=Join-Path $runtime 'postgresql';New-Item -ItemType Directory -Force $pg | Out-Null
foreach($dir in @('bin','lib','share')) { Copy-Item -LiteralPath (Join-Path $unpack "postgresql\pgsql\$dir") -Destination $pg -Recurse }
Copy-Item -LiteralPath (Join-Path $unpack 'garnet\net10.0') -Destination (Join-Path $runtime 'garnet') -Recurse
Copy-Item -LiteralPath (Join-Path $unpack 'dotnet10') -Destination $runtime -Recurse
Copy-Item -LiteralPath (Join-Path $unpack 'caddy') -Destination $runtime -Recurse
New-Item -ItemType Directory -Force (Join-Path $stage 'app'),(Join-Path $stage 'sql'),(Join-Path $stage 'licenses'),(Join-Path $stage 'prerequisites') | Out-Null
Copy-Item -LiteralPath (Join-Path $root 'backend\ruoyi-admin\target\ruoyi-admin.jar') -Destination (Join-Path $stage 'app\labos.jar')
Copy-Item -LiteralPath $WebDist -Destination (Join-Path $stage 'web') -Recurse
Get-ChildItem -LiteralPath (Join-Path $root 'sql') -Filter '*.sql' | Copy-Item -Destination (Join-Path $stage 'sql')
Copy-Item -LiteralPath (Join-Path $PSScriptRoot '使用说明.txt') -Destination $stage
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'runtime-sources.json') -Destination (Join-Path $stage 'licenses')
Get-ChildItem -LiteralPath (Join-Path $PSScriptRoot 'licenses') -File | Copy-Item -Destination (Join-Path $stage 'licenses')
Copy-Item -LiteralPath (Join-Path $nuget "microsoft.netcore.app.runtime.win-x64\$framework\LICENSE.TXT") -Destination (Join-Path $stage 'licenses\dotnet8-LICENSE.txt')
Copy-Item -LiteralPath (Join-Path $nuget "microsoft.netcore.app.runtime.win-x64\$framework\THIRD-PARTY-NOTICES.TXT") -Destination (Join-Path $stage 'licenses\dotnet8-THIRD-PARTY-NOTICES.txt')
Copy-Item -LiteralPath (Join-Path $nuget "microsoft.windowsdesktop.app.runtime.win-x64\$framework\LICENSE") -Destination (Join-Path $stage 'licenses\WindowsDesktop-LICENSE.txt')

Copy-Item -LiteralPath (Join-Path $root 'web\LICENSE') -Destination (Join-Path $stage 'licenses\Art-Design-Pro-LICENSE.txt')
Copy-Item -LiteralPath (Join-Path $root 'backend\LICENSE') -Destination (Join-Path $stage 'licenses\RuoYi-LICENSE.txt')
Copy-Item -LiteralPath (Join-Path (Split-Path -Parent $WebDist) 'node_modules\qrcode.vue\LICENSE') -Destination (Join-Path $stage 'licenses\qrcode-vue-LICENSE.txt')
foreach($file in @('server_license.txt','commandlinetools_3rd_party_licenses.txt')) {Copy-Item -LiteralPath (Join-Path $unpack "postgresql\pgsql\$file") -Destination (Join-Path $stage 'licenses')}
Copy-Item -LiteralPath (Join-Path $cache $sources.vcredist.file) -Destination (Join-Path $stage 'prerequisites\vc_redist.x64.exe')
Get-ChildItem -LiteralPath $stage -Filter '*.pdb' -File -Recurse | ForEach-Object { Remove-Item -LiteralPath $_.FullName }
# Build provenance, never settings.json/secrets.json/install.json or test database contents.
Get-ChildItem -LiteralPath $stage -File -Recurse | ForEach-Object { [pscustomobject]@{path=$_.FullName.Substring($stage.Length+1);sha256=(Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash} } | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath (Join-Path $stage 'files.sha256.json') -Encoding utf8
Write-Output "STAGE=$stage"
if ($StageOnly) { return }
& $InnoCompiler "/DAppVersion=$Version" "/DStageDir=$stage" (Join-Path $PSScriptRoot 'installer\LabOS.iss');Check-Exit 'Inno Setup'
Get-ChildItem -LiteralPath (Join-Path $PSScriptRoot 'dist') -Filter '*.exe' | Get-FileHash -Algorithm SHA256
