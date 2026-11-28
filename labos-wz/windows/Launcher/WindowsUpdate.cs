using System.Net;
using System.Security.Cryptography;
using System.Text.Json;

namespace LabOS;

internal record UpdateSource(string ManifestUrl, string PublicKey);
internal record ReleasePackage(string Kind, string? FromVersion, string File, long Size, string Sha256);
internal record UpdateRelease(int Schema, string Product, string Arch, string Version, DateTimeOffset ExpiresAt, ReleasePackage[] Packages);

internal sealed class WindowsUpdate : IDisposable {
    const int MaxManifestBytes = 64 * 1024;
    const long MaxPackageBytes = 1024L * 1024 * 1024;
    static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web) { MaxDepth = 8 };
    readonly HttpClient http;
    readonly Uri manifestUrl;
    readonly RSA publicKey;

    public WindowsUpdate(UpdateSource source, HttpMessageHandler? handler = null) {
        if (!Uri.TryCreate(source.ManifestUrl, UriKind.Absolute, out var url) || url.Scheme != "https" ||
            url.UserInfo.Length != 0 || url.Fragment.Length != 0 || url.Query.Length != 0 || !url.AbsolutePath.EndsWith("/update.json", StringComparison.Ordinal))
            throw new InvalidDataException("更新源须为 HTTPS 地址，以 /update.json 结尾，不含账号、查询参数或片段。");
        manifestUrl = url;
        publicKey = RSA.Create();
        try {
            var pem = source.PublicKey.AsSpan().Trim();
            if (!PemEncoding.TryFind(pem, out var block) || block.Location.GetOffsetAndLength(pem.Length) != (0, pem.Length) ||
                !pem[block.Label].SequenceEqual("PUBLIC KEY")) throw new CryptographicException();
            publicKey.ImportFromPem(pem);
            if (publicKey.KeySize < 2048) throw new CryptographicException();
        } catch (Exception e) when (e is ArgumentException or CryptographicException) {
            publicKey.Dispose();
            throw new InvalidDataException("请使用发布者的 RSA 公钥（PUBLIC KEY PEM，至少 2048 位）。");
        }
        http = new HttpClient(handler ?? new HttpClientHandler { AllowAutoRedirect = false, UseCookies = false }) { Timeout = Timeout.InfiniteTimeSpan };
    }

    static Version ParseVersion(string? text) {
        if (!Version.TryParse(text, out var value) || value.Build < 0 || value.Revision >= 0 || value.ToString(3) != text)
            throw new InvalidDataException("更新清单中的版本号无效。");
        return value;
    }

    public async Task<UpdateRelease?> CheckAsync(Version installed, CancellationToken cancel) {
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(cancel);
        timeout.CancelAfter(TimeSpan.FromSeconds(30));
        using var response = await GetAsync(manifestUrl, timeout.Token);
        await using var stream = await response.Content.ReadAsStreamAsync(timeout.Token);
        byte[] buffer = new byte[MaxManifestBytes + 1];
        int count = await stream.ReadAtLeastAsync(buffer, buffer.Length, false, timeout.Token);
        if (count > MaxManifestBytes) throw new InvalidDataException("更新清单超出大小限制。");
        using var envelope = JsonDocument.Parse(buffer.AsMemory(0, count), new JsonDocumentOptions { MaxDepth = 4 });
        byte[] payload = envelope.RootElement.GetProperty("payload").GetBytesFromBase64();
        byte[] signature = envelope.RootElement.GetProperty("signature").GetBytesFromBase64();
        if (!publicKey.VerifyData(payload, signature, HashAlgorithmName.SHA256, RSASignaturePadding.Pss))
            throw new InvalidDataException("更新清单签名无效，未下载或安装任何程序。");
        var release = JsonSerializer.Deserialize<UpdateRelease>(payload, Json) ?? throw new InvalidDataException("更新清单为空。");
        if (release.Schema != 1 || release.Product != "LabOS-WZ" || release.Arch != "windows-x64")
            throw new InvalidDataException("更新清单不是当前支持的 Windows x64 物资独立版格式。");
        if (release.ExpiresAt <= DateTimeOffset.UtcNow) throw new InvalidDataException("更新清单已过期，请联系发布管理员。");
        var target = ParseVersion(release.Version);
        if (release.Packages is not { Length: >= 1 and <= 2 } || release.Packages.Count(p => p?.Kind == "full") != 1)
            throw new InvalidDataException("更新清单必须提供一个完整安装包，并可选一个小包。");
        foreach (var package in release.Packages) {
            if (package is null || package.Kind is not ("full" or "small") ||
                package.File != $"LabOS-WZ-{(package.Kind == "small" ? "Update" : "Setup")}-{release.Version}-windows-x64.exe" ||
                package.Size is < 1 or > MaxPackageBytes || package.Sha256 is not { Length: 64 } || !package.Sha256.All(Uri.IsHexDigit) ||
                (package.Kind == "full" ? package.FromVersion is not null : ParseVersion(package.FromVersion) >= target))
                throw new InvalidDataException("安装包的版本、文件名、长度或 SHA-256 无效。");
        }
        if (target < installed) throw new InvalidDataException("更新源版本低于已安装版本，不允许降级。");
        return target == installed ? null : release;
    }

    async Task<HttpResponseMessage> GetAsync(Uri url, CancellationToken cancel) {
        var response = await http.GetAsync(url, HttpCompletionOption.ResponseHeadersRead, cancel);
        if (response.StatusCode == HttpStatusCode.OK) return response;
        var status = (int)response.StatusCode;
        response.Dispose();
        throw new HttpRequestException($"更新源返回 HTTP {status}。请使用不重定向的 HTTPS 文件地址。");
    }

    public async Task DownloadAsync(UpdateRelease release, ReleasePackage package, string output, IProgress<int>? progress, CancellationToken cancel) {
        if (release.ExpiresAt <= DateTimeOffset.UtcNow || !release.Packages.Contains(package)) throw new InvalidDataException("更新清单已失效，请重新检查。");
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(cancel);
        timeout.CancelAfter(TimeSpan.FromMinutes(20));
        using var response = await GetAsync(new Uri(manifestUrl, package.File), timeout.Token);
        if (response.Content.Headers.ContentLength is long contentLength && contentLength != package.Size)
            throw new InvalidDataException("安装包长度与签名清单不一致。");
        await using var stream = await response.Content.ReadAsStreamAsync(timeout.Token);
        await using var dest = new FileStream(output, FileMode.CreateNew, FileAccess.Write, FileShare.None, 128 * 1024, FileOptions.Asynchronous | FileOptions.SequentialScan);
        using var hash = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
        byte[] buffer = new byte[128 * 1024];
        long written = 0;
        int last = -1;
        while (true) {
            int count = await stream.ReadAsync(buffer, timeout.Token);
            if (count == 0) break;
            if ((written += count) > package.Size) throw new InvalidDataException("安装包超出签名长度。");
            hash.AppendData(buffer, 0, count);
            await dest.WriteAsync(buffer.AsMemory(0, count), timeout.Token);
            int percent = (int)(written * 100 / package.Size);
            if (percent != last) { progress?.Report(percent); last = percent; }
        }
        if (written != package.Size || !Convert.ToHexString(hash.GetHashAndReset()).Equals(package.Sha256, StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("安装包长度或 SHA-256 不匹配，已拒绝执行。");
    }

    public void Dispose() { http.Dispose(); publicKey.Dispose(); }
}
