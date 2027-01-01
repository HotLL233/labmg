# Requires PowerShell 7. Keep the signing private key outside the repo and web root.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$FullInstaller,
    [string]$SmallInstaller,
    [Parameter(Mandatory)][string]$PrivateKey,
    [ValidateRange(1, 90)][int]$ExpiresInDays = 30
)
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSVersion.Major -lt 7) { throw '请使用 PowerShell 7。' }
$full = Get-Item -LiteralPath $FullInstaller
if ($full.Name -cnotmatch '^LabOS-WZ-Setup-(\d+\.\d+\.\d+)-windows-x64\.exe$') { throw '完整安装包文件名无效。' }
$version = [version]$Matches[1]
function Get-Package($File, [string]$Kind, [string]$Description, $FromVersion) {
    $info = $File.VersionInfo
    if (([string]$info.ProductName).TrimEnd() -cne 'LabOS-WZ' -or ([string]$info.FileDescription).TrimEnd() -cne $Description -or
        [version]::new($info.FileMajorPart, $info.FileMinorPart, $info.FileBuildPart) -ne $version -or $info.FilePrivatePart -ne 0 -or
        $File.Length -lt 1 -or $File.Length -gt 1GB) { throw "安装包元数据不匹配：$($File.Name)" }
    [ordered]@{ kind = $Kind; fromVersion = $FromVersion; file = $File.Name; size = $File.Length; sha256 = (Get-FileHash -LiteralPath $File.FullName).Hash }
}
$packages = @(Get-Package $full 'full' 'LabOS-WZ windows-x64 full' $null)
if ($SmallInstaller) {
    $small = Get-Item -LiteralPath $SmallInstaller
    if ($small.Name -cne "LabOS-WZ-Update-$version-windows-x64.exe" -or $small.Directory.FullName -ne $full.Directory.FullName -or
        ([string]$small.VersionInfo.FileDescription).TrimEnd() -cnotmatch '^LabOS-WZ windows-x64 small from (\d+\.\d+\.\d+)$') { throw '小包必须与完整包同目录、同一目标版本，并带有来源版本。' }
    $from = $Matches[1]
    if ([version]$from -ge $version) { throw '仅同版修复的小包不能用于在线更新。' }
    $packages += Get-Package $small 'small' "LabOS-WZ windows-x64 small from $from" $from
}
$keyFile = (Resolve-Path -LiteralPath $PrivateKey).Path
if ($keyFile.StartsWith($full.Directory.FullName.TrimEnd('\') + '\', [StringComparison]::OrdinalIgnoreCase)) { throw '签名私钥不能放在发布目录。' }
# PowerShell cannot pass ReadOnlySpan<char> directly.
if (-not ('LabOSSigningKey' -as [type])) {
    Add-Type -TypeDefinition @"
using System.Security.Cryptography;
public static class LabOSSigningKey {
    public static void Import(RSA rsa, string pem) => rsa.ImportFromPem(pem);
}
"@
}
$rsa = [Security.Cryptography.RSA]::Create()
try {
    [LabOSSigningKey]::Import($rsa, [IO.File]::ReadAllText($keyFile))
    if ($rsa.KeySize -lt 2048) { throw 'RSA 签名密钥至少需要 2048 位。' }
    $manifest = [ordered]@{ schema = 1; product = 'LabOS-WZ'; arch = 'windows-x64'; version = $version.ToString(); expiresAt = [DateTimeOffset]::UtcNow.AddDays($ExpiresInDays).ToString('O'); packages = $packages }
    $payload = [Text.Encoding]::UTF8.GetBytes(($manifest | ConvertTo-Json -Depth 4 -Compress))
    $signature = $rsa.SignData($payload, [Security.Cryptography.HashAlgorithmName]::SHA256, [Security.Cryptography.RSASignaturePadding]::Pss)
    $envelope = @{ payload = [Convert]::ToBase64String($payload); signature = [Convert]::ToBase64String($signature) } | ConvertTo-Json -Compress
    $output = Join-Path $full.Directory.FullName 'update.json'
    $temp = "$output.$([guid]::NewGuid().ToString('N')).tmp"
    Set-Content -LiteralPath $temp -Value $envelope -Encoding utf8NoBOM
    [IO.File]::Move($temp, $output, $true)
    Get-Item -LiteralPath $output
} finally { $rsa.Dispose() }
