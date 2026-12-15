using System.Net;
using System.Net.Security;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using System.Text.Json;
using LabOS;

if (args.Length != 3) throw new ArgumentException("Expected package directory, test signing PEM, and new download directory.");
using var signer = RSA.Create();
signer.ImportFromPem(File.ReadAllText(args[1]));
var json = new JsonSerializerOptions(JsonSerializerDefaults.Web);
byte[] valid = File.ReadAllBytes(Path.Combine(args[0], "update.json"));
byte[] manifest = valid;
using var envelope = JsonDocument.Parse(valid);
byte[] payload = envelope.RootElement.GetProperty("payload").GetBytesFromBase64();
var expected = JsonSerializer.Deserialize<UpdateRelease>(payload, json)!;
var target = Version.Parse(expected.Version);
var small = expected.Packages.Single(p => p.Kind == "small");
var full = expected.Packages.Single(p => p.Kind == "full");
var installed = Version.Parse(small.FromVersion!);
byte[] pristine = File.ReadAllBytes(Path.Combine(args[0], small.File));
byte[] served = pristine;

using var tlsKey = RSA.Create(2048);
var request = new CertificateRequest("CN=localhost", tlsKey, HashAlgorithmName.SHA256, RSASignaturePadding.Pkcs1);
var names = new SubjectAlternativeNameBuilder();
names.AddDnsName("localhost");
request.CertificateExtensions.Add(names.Build());
using var created = request.CreateSelfSigned(DateTimeOffset.UtcNow.AddMinutes(-2), DateTimeOffset.UtcNow.AddHours(1));
// Schannel needs the server private key in the user key set for the handshake.
using var certificate = new X509Certificate2(created.Export(X509ContentType.Pkcs12), (string?)null, X509KeyStorageFlags.UserKeySet);
var builder = WebApplication.CreateSlimBuilder();
builder.Logging.ClearProviders();
builder.WebHost.ConfigureKestrel(server => server.Listen(IPAddress.Loopback, 0, endpoint => endpoint.UseHttps(certificate)));
await using var web = builder.Build();
web.MapGet("/update.json", () => Results.Bytes(manifest, "application/json"));
web.MapGet("/" + small.File, () => Results.Bytes(served, "application/octet-stream"));
web.MapGet("/" + full.File, () => Results.File(Path.Combine(args[0], full.File), "application/octet-stream"));
await web.StartAsync();
var url = new UriBuilder(web.Urls.Single()) { Host = "localhost", Path = "update.json" }.Uri.ToString();
var source = new UpdateSource(url, signer.ExportSubjectPublicKeyInfoPem());
using (var untrusted = new WindowsUpdate(source)) {
    try {
        await untrusted.CheckAsync(installed, CancellationToken.None);
        throw new Exception("Default client accepted a certificate outside Windows trust.");
    } catch (HttpRequestException e) when (e.InnerException is System.Security.Authentication.AuthenticationException) { }
}
// Limit the test certificate's trust to this handler. Do not modify the Windows trust store.
using var client = new WindowsUpdate(source, new SocketsHttpHandler {
    AllowAutoRedirect = false, UseCookies = false,
    SslOptions = new SslClientAuthenticationOptions {
        CertificateChainPolicy = new X509ChainPolicy {
            TrustMode = X509ChainTrustMode.CustomRootTrust, CustomTrustStore = { certificate }
        }
    }
});
Task<UpdateRelease?> Check(Version version) => client.CheckAsync(version, CancellationToken.None);
static async Task Reject(Func<Task> action, string message) {
    try { await action(); }
    catch (InvalidDataException e) when (e.Message.Contains(message, StringComparison.Ordinal)) { return; }
    throw new Exception("Did not reject: " + message);
}
byte[] Wrap(byte[] data, byte[] signature) => JsonSerializer.SerializeToUtf8Bytes(new { payload = data, signature }, json);

byte[] altered = envelope.RootElement.GetProperty("signature").GetBytesFromBase64();
altered[0] ^= 1;
manifest = Wrap(payload, altered);
await Reject(() => Check(installed), "签名无效");
byte[] expired = JsonSerializer.SerializeToUtf8Bytes(expected with { ExpiresAt = DateTimeOffset.UtcNow.AddMinutes(-1) }, json);
manifest = Wrap(expired, signer.SignData(expired, HashAlgorithmName.SHA256, RSASignaturePadding.Pss));
await Reject(() => Check(installed), "已过期");
manifest = valid;
await Reject(() => Check(new Version(target.Major, target.Minor, target.Build + 1)), "不允许降级");
if (await Check(target) is not null) throw new Exception("Same release offered as an update.");
var release = await Check(installed) ?? throw new Exception("Valid release not accepted.");
Directory.CreateDirectory(args[2]);
string download = Path.Combine(args[2], small.File);
string fullDownload = Path.Combine(args[2], full.File);
string rejected = Path.Combine(args[2], "rejected.exe");
Task Download(ReleasePackage package, string path) => client.DownloadAsync(release, package, path, null, CancellationToken.None);
try {
    served = pristine[..^1];
    await Reject(() => Download(small, rejected), "长度");
    served = (byte[])pristine.Clone();
    served[0] ^= 1;
    await Reject(() => Download(small, rejected), "SHA-256 不匹配");
    served = pristine;
    await Download(small, download);
    await Download(full, fullDownload);
    Console.WriteLine("PASS HTTPS trust, signed release with both downloads, rejected bad signature, expiration, downgrade, size and hash");
} finally {
    File.Delete(rejected);
    File.Delete(fullDownload);
}
