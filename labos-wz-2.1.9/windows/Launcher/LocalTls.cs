using System.Net;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;

namespace LabOS;

internal static class LocalTls {
    private const string RootFile="authority.pem";
    private const string ServerAuth="1.3.6.1.5.5.7.3.1";
    private static string Vault(string dataDir)=>Path.Combine(dataDir,"https-private");

    public static (string Certificate,string Key) Generate(string dataDir,string host) {
        Settings.ValidateHttpsHost(host);
        var vault=Vault(dataDir);
        var dir=Directory.CreateDirectory(vault);
        if((dir.Attributes&FileAttributes.ReparsePoint)!=0)throw new InvalidOperationException("HTTPS 私有目录不能是链接或重解析点。");
        Runtime.SecureDirectory(vault);
        var now=DateTimeOffset.UtcNow;
        var rootPath=Path.Combine(vault,RootFile);
        if(!File.Exists(rootPath)) {
            using var rootKey=RSA.Create(3072);
            var request=new CertificateRequest("CN=LabOS 局域网根证书 "+Convert.ToHexString(RandomNumberGenerator.GetBytes(4)),rootKey,HashAlgorithmName.SHA256,RSASignaturePadding.Pkcs1);
            request.CertificateExtensions.Add(new X509BasicConstraintsExtension(true,true,0,true));
            request.CertificateExtensions.Add(new X509KeyUsageExtension(X509KeyUsageFlags.KeyCertSign|X509KeyUsageFlags.CrlSign,true));
            request.CertificateExtensions.Add(new X509SubjectKeyIdentifierExtension(request.PublicKey,false));
            using var created=request.CreateSelfSigned(now.AddDays(-1),now.AddYears(10));
            var temporary=Path.Combine(vault,Guid.NewGuid().ToString("N")+".tmp");
            try {
                File.WriteAllText(temporary,created.ExportCertificatePem()+"\n"+rootKey.ExportPkcs8PrivateKeyPem());
                File.Move(temporary,rootPath);
            } finally { File.Delete(temporary); }
        }
        using var root=X509Certificate2.CreateFromPemFile(rootPath,rootPath);
        var expires=new DateTimeOffset(root.NotAfter.ToUniversalTime());
        if(expires<=now.AddDays(1))throw new InvalidOperationException("LabOS 本地根证书即将到期或已到期，请改用 IT 签发的证书，或在管理员指导下更换本地根证书并重新分发。");
        using var key=RSA.Create(2048);
        var leaf=new CertificateRequest("CN=LabOS 局域网服务",key,HashAlgorithmName.SHA256,RSASignaturePadding.Pkcs1);
        var san=new SubjectAlternativeNameBuilder();
        if(IPAddress.TryParse(host,out var ip))san.AddIpAddress(ip);else san.AddDnsName(host);
        leaf.CertificateExtensions.Add(san.Build());
        leaf.CertificateExtensions.Add(new X509BasicConstraintsExtension(false,false,0,true));
        leaf.CertificateExtensions.Add(new X509KeyUsageExtension(X509KeyUsageFlags.DigitalSignature|X509KeyUsageFlags.KeyEncipherment,true));
        leaf.CertificateExtensions.Add(new X509EnhancedKeyUsageExtension(new OidCollection{new Oid(ServerAuth)},false));
        var serial=RandomNumberGenerator.GetBytes(16);serial[0]=(byte)((serial[0]&0x7f)|1);
        using var signed=leaf.Create(root,now.AddMinutes(-5),now.AddDays(365)<expires?now.AddDays(365):expires,serial);
        // A fresh pair leaves any currently running HTTPS configuration untouched until Save.
        var pair=Directory.CreateDirectory(Path.Combine(vault,Guid.NewGuid().ToString("N"))).FullName;
        var certPath=Path.Combine(pair,"server.pem");var keyPath=Path.Combine(pair,"server-key.pem");
        File.WriteAllText(certPath,signed.ExportCertificatePem());
        File.WriteAllText(keyPath,key.ExportPkcs8PrivateKeyPem());
        return (certPath,keyPath);
    }

    public static byte[] PhoneCertificate(string dataDir,string certificate) {
        var rootPath=Path.Combine(Vault(dataDir),RootFile);
        if(!File.Exists(rootPath)||!File.Exists(certificate))throw new InvalidOperationException("请先生成 LabOS 局域网证书。");
        using var root=X509Certificate2.CreateFromPem(File.ReadAllText(rootPath));
        using var leaf=X509Certificate2.CreateFromPem(File.ReadAllText(certificate));
        using var chain=new X509Chain();
        chain.ChainPolicy.TrustMode=X509ChainTrustMode.CustomRootTrust;
        chain.ChainPolicy.CustomTrustStore.Add(root);
        chain.ChainPolicy.RevocationMode=X509RevocationMode.NoCheck;
        chain.ChainPolicy.DisableCertificateDownloads=true;
        chain.ChainPolicy.ApplicationPolicy.Add(new Oid(ServerAuth));
        if(!chain.Build(leaf)||chain.ChainElements.Count!=2||chain.ChainElements[^1].Certificate.Thumbprint!=root.Thumbprint)
            throw new InvalidOperationException("当前服务器证书不是此 LabOS 根证书签发的；请由实际签发机构提供手机信任配置。");
        return root.Export(X509ContentType.Cert);
    }

    public static int SelfTest() {
        string temp=Directory.CreateTempSubdirectory("labos-tls-test-").FullName;
        foreach(var host in new[]{"172.28.10.177","lab.example.test"}) {
            var pair=Generate(temp,host);
            new Settings {HttpsEnabled=true,HttpsHost=host,HttpsCertificate=pair.Certificate,HttpsPrivateKey=pair.Key}.Validate();
            var root=PhoneCertificate(temp,pair.Certificate);
            using var publicRoot=new X509Certificate2(root);
            if(publicRoot.HasPrivateKey)throw new InvalidOperationException("手机证书不得包含私钥");
            var next=Generate(temp,host);
            if(next==pair||!PhoneCertificate(temp,next.Certificate).SequenceEqual(root))throw new InvalidOperationException("重新签发必须保留旧文件并复用根证书");
            new Settings {HttpsEnabled=true,HttpsHost=host,HttpsCertificate=pair.Certificate,HttpsPrivateKey=pair.Key}.Validate();
        }
        return 0;
    }
}
