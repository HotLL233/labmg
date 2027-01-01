using System.Diagnostics;
using System.IO.Pipes;
using System.Net;
using System.Net.Sockets;
using System.Security.AccessControl;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using System.Security.Principal;
using System.Text;
using System.Text.Json;
using Microsoft.Win32;

namespace LabOS;

internal sealed class Settings {
    public int WebPort { get; set; } = 8188;
    public int DbPort { get; set; } = 55433;
    public int CachePort { get; set; } = 56380;
    public int ApiPort { get; set; } = 18180;
    public int HeapMb { get; set; } = 768;
    public bool AllowLan { get; set; }
    public string ProxyPublicUrl { get; set; } = "";
    public bool HttpsEnabled { get; set; }
    public int HttpsPort { get; set; } = 8543;
    public string HttpsHost { get; set; } = "";
    public bool HttpsUseInternalCa { get; set; }
    public string HttpsCertificate { get; set; } = "";
    public string HttpsPrivateKey { get; set; } = "";
    public bool OpenBrowser { get; set; } = true;
    public static string HttpsUrl(string host, int port) => $"https://{host}" + (port == 443 ? "" : $":{port}");
    public string PublicUrl() => !string.IsNullOrWhiteSpace(ProxyPublicUrl) ? ProxyPublicUrl
        : HttpsEnabled && AllowLan ? HttpsUrl(HttpsHost, HttpsPort) : "";
    public static void ValidateHttpsHost(string host) {
        if (string.IsNullOrWhiteSpace(host) || Uri.CheckHostName(host) == UriHostNameType.Unknown || host.Contains(':') || host.Equals("localhost",StringComparison.OrdinalIgnoreCase) || host == "0.0.0.0" || host.StartsWith("127.")) throw new InvalidOperationException("请填写手机可访问的域名或 IPv4 地址，不含协议、端口和路径。");
    }
    public void Validate(bool checkCertificate = true) {
        var ports = new[] { WebPort, DbPort, CachePort, ApiPort };
        if (ports.Any(p => p < 1024 || p > 65535) || ports.Distinct().Count() != 4) throw new InvalidOperationException("四个端口必须各不相同，范围 1024–65535。");
        if (!string.IsNullOrWhiteSpace(ProxyPublicUrl)) {
            if (HttpsEnabled || AllowLan) throw new InvalidOperationException("使用外部 HTTPS 时，请关闭 LabOS 内置 HTTPS 和直接局域网访问。");
            if (!Uri.TryCreate(ProxyPublicUrl.Trim(),UriKind.Absolute,out var url) || url.Scheme!="https" || url.HostNameType!=UriHostNameType.Dns || url.IsLoopback || !url.Host.Contains('.') || url.Host.EndsWith('.') || url.Port<1 ||
                !System.Text.RegularExpressions.Regex.IsMatch(ProxyPublicUrl.Trim(),@"\Ahttps://[a-z0-9-]+(?:\.[a-z0-9-]+)+(?::[0-9]+)?/?\z",System.Text.RegularExpressions.RegexOptions.IgnoreCase|System.Text.RegularExpressions.RegexOptions.CultureInvariant))
                throw new InvalidOperationException("请输入 HTTPS 域名根地址（例如 https://lab.example.com:8443），不含账号、路径或查询参数。");
            if (ports.Contains(url.Port)) throw new InvalidOperationException("外部 HTTPS 端口不能与 LabOS 本机服务端口相同。");
            ProxyPublicUrl=url.GetLeftPart(UriPartial.Authority);
        }
        if (HttpsEnabled) {
            if (HttpsPort is < 1 or > 65535) throw new InvalidOperationException("内置 HTTPS 端口须为 1–65535。");
            if (ports.Contains(HttpsPort)) throw new InvalidOperationException($"内置 HTTPS 端口 {HttpsPort} 与 LabOS 的其他服务端口重复。");
            ValidateHttpsHost(HttpsHost);
            if (HttpsUseInternalCa && !AllowLan) throw new InvalidOperationException("自动签发用于局域网 HTTPS，请启用局域网访问。");
            if (HttpsUseInternalCa && (!IPAddress.TryParse(HttpsHost,out var ip) || ip.AddressFamily!=AddressFamily.InterNetwork || ip.ToString()!=HttpsHost || IPAddress.IsLoopback(ip))) throw new InvalidOperationException("自动签发模式请填写电脑的实际局域网 IPv4 地址。");
            if (checkCertificate && !HttpsUseInternalCa) {
            foreach (string path in new[] { HttpsCertificate, HttpsPrivateKey })
                if (string.IsNullOrWhiteSpace(path) || !Path.IsPathFullyQualified(path) || path.StartsWith(@"\\") || path.Any(c => char.IsControl(c) || c == '"' || c == '{' || c == '}') || !File.Exists(path)) throw new InvalidOperationException("证书和私钥须为本地磁盘上存在的 PEM 文件，路径不能包含引号或花括号。");
            try {
                using var cert = X509Certificate2.CreateFromPemFile(HttpsCertificate, HttpsPrivateKey);
                if (!cert.HasPrivateKey || DateTime.UtcNow < cert.NotBefore.ToUniversalTime() || DateTime.UtcNow > cert.NotAfter.ToUniversalTime()) throw new InvalidOperationException("HTTPS 证书无效或不在有效期内。");
                if (!cert.MatchesHostname(HttpsHost, allowWildcards: true, allowCommonName: false)) throw new InvalidOperationException("证书的主题备用名称（SAN）不包含手机访问地址。");
            } catch (InvalidOperationException) { throw; } catch (Exception e) { throw new InvalidOperationException("无法读取证书和未加密的 PEM 私钥，或两者不匹配：" + e.Message); }
            }
        }
        if (HeapMb < 384 || HeapMb > 2048) throw new InvalidOperationException("Java 内存上限必须在 384–2048 MB 之间。");
    }
}
internal sealed class Secrets {
    public string OwnerPassword { get; set; } = NewSecret();
    public string DbPassword { get; set; } = NewSecret();
    public string CachePassword { get; set; } = NewSecret();
    public string Token { get; set; } = NewSecret();
    public static string NewSecret() => Convert.ToHexString(RandomNumberGenerator.GetBytes(32));
}
internal sealed class Runtime : IDisposable {
    public static readonly JsonSerializerOptions Json = new() { WriteIndented = true, PropertyNameCaseInsensitive = true };
    public readonly string AppDir = AppContext.BaseDirectory.TrimEnd(Path.DirectorySeparatorChar);
    public readonly string DataDir;
    public readonly string PipeName;
    public Settings Config;
    readonly Secrets secrets;
    readonly List<Process> processes = new();
    readonly Dictionary<string, BufferedLogWriter> logWriters = new(StringComparer.OrdinalIgnoreCase);
    readonly object logLock = new();
    static readonly HashSet<string> LegacyUnwrappedMigrations = new(StringComparer.OrdinalIgnoreCase) {
        "089-notification-outbox.sql",
        "090-collaborative-open.sql",
        "091-issue-batch-and-return-split.sql"
    };
    sealed class BufferedLogWriter : IDisposable {
        const long MaxBytes = 10 * 1024 * 1024;
        const int BufferBytes = 16 * 1024;
        readonly string path;
        readonly object gate = new();
        readonly System.Threading.Timer flushTimer;
        StreamWriter? writer;
        long currentBytes;
        bool dirty;
        bool disposed;
        public BufferedLogWriter(string path) {
            this.path = path;
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            OpenLocked();
            flushTimer = new System.Threading.Timer(_ => Flush(), null, TimeSpan.FromMilliseconds(500), TimeSpan.FromMilliseconds(500));
        }
        void OpenLocked() {
            var info = new FileInfo(path);
            currentBytes = info.Exists ? info.Length : 0;
            var stream = new FileStream(path, FileMode.Append, FileAccess.Write, FileShare.ReadWrite, BufferBytes);
            writer = new StreamWriter(stream, new UTF8Encoding(false), BufferBytes) { AutoFlush = false };
            dirty = false;
        }
        public void WriteLine(string line) {
            lock (gate) {
                if (disposed) return;
                try {
                    if (currentBytes >= MaxBytes) {
                        writer?.Flush();
                        writer?.Dispose();
                        writer = null;
                        try { File.Move(path, path + ".previous", true); } catch { /* Best effort rotation; reopen same path below. */ }
                        OpenLocked();
                    }
                    writer!.WriteLine(line);
                    currentBytes += Encoding.UTF8.GetByteCount(line) + Environment.NewLine.Length;
                    dirty = true;
                } catch (IOException) {
                    try { writer?.Dispose(); } catch { }
                    writer = null;
                    try { OpenLocked(); } catch { }
                } catch (UnauthorizedAccessException) { }
            }
        }
        public void Flush() {
            lock (gate) {
                if (disposed || !dirty || writer == null) return;
                try {
                    writer.Flush();
                    dirty = false;
                } catch (IOException) {
                    try { writer?.Dispose(); } catch { }
                    writer = null;
                } catch (UnauthorizedAccessException) { }
            }
        }
        public void Dispose() {
            flushTimer.Dispose();
            lock (gate) {
                if (disposed) return;
                disposed = true;
                try { writer?.Flush(); } catch { }
                try { writer?.Dispose(); } catch { }
                writer = null;
            }
        }
    }
    static int ComputeSharedBuffersMb() {
        long totalMb = GC.GetGCMemoryInfo().TotalAvailableMemoryBytes / (1024 * 1024);
        if (totalMb >= 8192) {
            return 1024;
        }
        if (totalMb > 0) {
            int quarter = (int)(totalMb / 4);
            return Math.Clamp((quarter / 16) * 16, 256, 512);
        }
        return 512;
    }
    FileStream? dataLock;
    Job? job;
    NativePath? nativeApp,nativeData;
    string Pg(string file) => Path.Combine(nativeApp!.Path,"runtime","postgresql","bin",file);
    string PgData => Path.Combine(nativeData!.Path,"pgdata");
    public bool Running { get; private set; }
    public string Status { get; private set; } = "未启动";
    public event Action<string>? Changed;
    public string InternalRootCertificate => D("runtime","web-data","caddy","pki","authorities","local","root.crt");
    public string Url => $"http://127.0.0.1:{Config.WebPort}";
    string P(params string[] parts) => Path.Combine(new[] { AppDir }.Concat(parts).ToArray());
    string D(params string[] parts) => Path.Combine(new[] { DataDir }.Concat(parts).ToArray());
    public Runtime() {
        string install = P("install.json");
        if (!File.Exists(install)) throw new InvalidOperationException("找不到安装配置 install.json，请使用安装程序安装。");
        using var doc = JsonDocument.Parse(File.ReadAllText(install));
        DataDir = ValidateDataPath(doc.RootElement.GetProperty("dataDirectory").GetString()!, AppDir);
        Directory.CreateDirectory(DataDir);
        PipeName = "LabOS-WZ-" + Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(DataDir.ToUpperInvariant())))[..24];
        if ((Directory.Exists(D("pgdata")) || File.Exists(D("initialized")) || File.Exists(D("secrets.json"))) && !File.Exists(D("labos-wz.instance")))
            throw new InvalidOperationException("数据目录已有其他 LabOS 数据，请使用物资独立版专用目录。");
        Config = File.Exists(D("settings.json")) ? Read<Settings>(D("settings.json")) : new();
        // A certificate may expire or be moved while the service is running.
        // Keep stop/status/settings usable; enforce certificate validity before starting.
        Config.Validate(checkCertificate: false);
        // Do not create/alter secrets in a second instance or in --stop/--status mode.
        secrets = File.Exists(D("secrets.json")) ? Read<Secrets>(D("secrets.json")) : new();
    }
    public static T Read<T>(string path) => JsonSerializer.Deserialize<T>(File.ReadAllText(path), Json) ?? throw new InvalidOperationException("配置文件无效："+Path.GetFileName(path));
    public static void Write<T>(string path, T value) {
        string temp = path+".tmp";
        File.WriteAllText(temp,JsonSerializer.Serialize(value,Json),new UTF8Encoding(false));
        File.Move(temp,path,true);
    }
    public static string ValidateDataPath(string data, string app) {
        if (string.IsNullOrWhiteSpace(data) || !Path.IsPathFullyQualified(data) || data.StartsWith(@"\\") || data.Any(c => char.IsControl(c) || c=='"')) throw new InvalidOperationException("数据目录必须是本地磁盘上的完整路径。");
        data = Path.GetFullPath(data).TrimEnd('\\','/'); app = Path.GetFullPath(app).TrimEnd('\\','/');
        if (data.Equals(Path.GetPathRoot(data)?.TrimEnd('\\'),StringComparison.OrdinalIgnoreCase) || ContainsPath(data,app) || ContainsPath(app,data)) throw new InvalidOperationException("安装目录与数据目录不能相同或互相包含，也不能直接使用磁盘根目录。");
        return data;
    }
    static bool ContainsPath(string parent,string child) => parent.Equals(child,StringComparison.OrdinalIgnoreCase) || child.StartsWith(parent+"\\",StringComparison.OrdinalIgnoreCase);
    public static void SecureDirectory(string path) {
        var sid = WindowsIdentity.GetCurrent().User ?? throw new InvalidOperationException("不能确定当前 Windows 用户。");
        var acl = new DirectorySecurity();
        acl.SetAccessRuleProtection(true,false);
        foreach (var id in new[] { sid, new SecurityIdentifier(WellKnownSidType.LocalSystemSid,null), new SecurityIdentifier(WellKnownSidType.BuiltinAdministratorsSid,null) })
            acl.AddAccessRule(new FileSystemAccessRule(id,FileSystemRights.FullControl,InheritanceFlags.ContainerInherit|InheritanceFlags.ObjectInherit,PropagationFlags.None,AccessControlType.Allow));
        new DirectoryInfo(path).SetAccessControl(acl);
    }
    void SetStatus(string value) {
        Status=value;
        Log(value);
        Write(D("status.json"),new { status=value,running=Running,pid=Environment.ProcessId,url=Url,publicUrl=Config.PublicUrl(),time=DateTimeOffset.Now });
        Changed?.Invoke(value);
    }
    public void Log(string message) {
        Directory.CreateDirectory(D("logs"));
        lock(logLock) { File.AppendAllText(D("logs","launcher.log"),DateTimeOffset.Now.ToString("s")+" "+message+Environment.NewLine); }
    }
    public void ReportFailure(string message) { Running=false;SetStatus("启动失败："+message); }
    public bool NeedsAdminPassword => !File.Exists(D("initialized"));
    public void Acquire() {
        SecureDirectory(DataDir);
        try { dataLock = new FileStream(D("runtime.lock"),FileMode.OpenOrCreate,FileAccess.ReadWrite,FileShare.None); }
        catch(IOException) { throw new InvalidOperationException("该数据目录正在被另一个 LabOS 实例使用。"); }
        File.WriteAllText(D("labos-wz.instance"),"LabOS-WZ");
        foreach(var dir in new[]{"logs","uploads","backups","runtime"}) Directory.CreateDirectory(D(dir));
        foreach(var f in Directory.GetFiles(D("logs"),"*.log")) if(new FileInfo(f).Length>10*1024*1024) File.Move(f,f+".previous",true);
        Write(D("secrets.json"),secrets); Write(D("settings.json"),Config);
        job = new Job();
        nativeApp=new NativePath(AppDir);nativeData=new NativePath(DataDir);
    }
    public async Task StartAsync(string? adminPassword) {
        if (Running) return;
        SetStatus("正在检查启动配置…");
        Config.Validate();
        if (NeedsAdminPassword && (adminPassword==null || adminPassword.Length<12 || adminPassword.Length>64 || Encoding.UTF8.GetByteCount(adminPassword)>72)) throw new InvalidOperationException("首次启动请设置 12–64 字符的管理员密码（UTF-8 不超过 72 字节）。");
        foreach (var port in new[] { Config.WebPort, Config.DbPort, Config.ApiPort })
            CheckPort(port, "服务");
        if (Config.HttpsEnabled) CheckPort(Config.HttpsPort, "内置 HTTPS");
        try {
            SetStatus("正在启动 PostgreSQL…");
            string pg = Path.Combine(nativeApp!.Path,"runtime","postgresql","bin");
            if(!File.Exists(D("pgdata","PG_VERSION"))) {
                if(Directory.Exists(D("pgdata")) && Directory.EnumerateFileSystemEntries(D("pgdata")).Any()) throw new InvalidOperationException("数据库初始化未完成，已保留原目录。请查看日志，勿直接删除已有数据。");
                string pw = Path.Combine(nativeData!.Path,"runtime","initdb-password");
                try {
                    File.WriteAllText(pw,secrets.OwnerPassword,new UTF8Encoding(false));
                    await RunAsync(Path.Combine(pg,"initdb.exe"),new[]{"-D",PgData,"-U","labos_owner","--pwfile="+pw,"--encoding=UTF8","--locale=C","--auth-host=scram-sha-256","--auth-local=scram-sha-256"});
                } finally { if(File.Exists(pw)) File.Delete(pw); }
            }
            string version=File.ReadAllText(D("pgdata","PG_VERSION")).Trim();
            if(version!="18") throw new InvalidOperationException("此版本仅支持 PostgreSQL 18 数据目录，禁止自动跨大版本升级。");
            string sharedBuffers = $"{ComputeSharedBuffersMb()}MB";
            Start(Path.Combine(pg,"postgres.exe"),new[]{
                "-D",PgData,"-p",Config.DbPort.ToString(),"-h","127.0.0.1",
                "-c","shared_buffers="+sharedBuffers,
                "-c","effective_cache_size=2GB",
                "-c","work_mem=16MB",
                "-c","maintenance_work_mem=128MB",
                "-c","random_page_cost=1.1",
                "-c","wal_buffers=16MB",
                "-c","wal_compression=lz4",
                "-c","jit=off",
                "-c","max_connections=50",
                "-c","autovacuum_vacuum_scale_factor=0.05",
                "-c","autovacuum_analyze_scale_factor=0.02",
                "-c","timezone=Asia/Shanghai"
            },"postgresql");
            await WaitUntil(async()=> {
                try { await Sql("postgres","SELECT 1");return true; } catch { return false; }
            },TimeSpan.FromSeconds(60));
            await Migrate();
            SetStatus("正在启动 LabOS-WZ Rust 后端…");
            var env = new Dictionary<string,string> {
                ["LABOS_DB_URL"]=$"jdbc:postgresql://127.0.0.1:{Config.DbPort}/labos",
                ["LABOS_DB_USER"]="labos_app",["LABOS_DB_PASSWORD"]=secrets.DbPassword,
                ["LABOS_BACKUP_DB_USER"]="labos_owner",["LABOS_BACKUP_DB_PASSWORD"]=secrets.OwnerPassword,
                ["LABOS_TOKEN_SECRET"]=secrets.Token,["LABOS_ADMIN_PASSWORD"]=adminPassword??"",["LABOS_PORT"]=Config.ApiPort.ToString(),
                ["LABOS_DATA_DIR"]=DataDir,["LABOS_UPLOAD_PATH"]=D("uploads"),["LABOS_BACKUP_PATH"]=D("backups"),["LABOS_LOG_PATH"]=D("logs"),
                ["LABOS_PG_BIN"]=pg,
                ["LABOS_PUBLIC_BASE_URL"]=Config.PublicUrl()
            };
            Start(P("app","labos-wz-server.exe"),Array.Empty<string>(),"backend",env);
            using var http = new HttpClient { Timeout=TimeSpan.FromSeconds(3) };
            await WaitUntil(async()=> {
                try { var response=await http.GetAsync($"http://127.0.0.1:{Config.ApiPort}/captchaImage"); return response.IsSuccessStatusCode; } catch { return false; }
            },TimeSpan.FromMinutes(4));
            File.WriteAllText(D("initialized"),"LabOS initialized " +DateTimeOffset.Now.ToString("O"));
            string web=P("web").Replace('\\','/');
            string listen=Config.AllowLan && !Config.HttpsEnabled ? "0.0.0.0" : "127.0.0.1";
            string keepAlive = "  transport http {\n   versions 1.1\n   keepalive 90s\n   keepalive_idle_conns 64\n   keepalive_idle_conns_per_host 64\n  }\n";
            string upstream;
            string map="";
            if (!string.IsNullOrWhiteSpace(Config.ProxyPublicUrl)) {
                // Only the configured public host was terminated at the same-host HTTPS proxy. Never forward client-supplied scheme headers.
                var authority = new Uri(Config.ProxyPublicUrl);
                string host = authority.Host.Replace(".", "[.]");
                string port = authority.IsDefaultPort ? "(:443)?" : ":"+authority.Port;
                map=" map {http.request.hostport} {labos_proto} {\n  ~(?i)^"+host+port+"$ https\n  default {http.request.scheme}\n }\n";
                upstream="reverse_proxy 127.0.0.1:"+Config.ApiPort+" {\n  header_up X-Forwarded-Proto {labos_proto}\n"+keepAlive+" }";
            } else {
                upstream="reverse_proxy 127.0.0.1:"+Config.ApiPort+" {\n"+keepAlive+" }";
            }
            string handlers=map+" encode zstd gzip\n handle_path /wz/prod-api/* {\n  handle /lab/* {\n   rewrite * /api{uri}\n   "+upstream+"\n  }\n  handle {\n   "+upstream+"\n  }\n }\n handle_path /wz/* {\n root * \""+web+"\"\n @wzAssets path /assets/* /static/*\n header @wzAssets Cache-Control \"public, max-age=31536000, immutable\"\n @wzHtml not path /assets/* /static/*\n header @wzHtml Cache-Control \"no-cache\"\n try_files {path} /index.html\n file_server {\n  precompressed zstd gzip\n }\n }\n handle /api/lab/* {\n "+upstream+"\n }\n handle_path /api/* {\n "+upstream+"\n }\n handle {\n root * \""+web+"\"\n @assets path /assets/* /static/*\n header @assets Cache-Control \"public, max-age=31536000, immutable\"\n @html not path /assets/* /static/*\n header @html Cache-Control \"no-cache\"\n try_files {path} /index.html\n file_server {\n  precompressed zstd gzip\n }\n }\n";
            bool internalCa=Config.HttpsEnabled && Config.HttpsUseInternalCa;
            string globals=internalCa ? " skip_install_trust\n default_sni "+Config.HttpsHost+"\n" : "";
            string caddy="{\n admin off\n auto_https off\n persist_config off\n"+globals+"}\n:"+Config.WebPort+" {\n bind "+listen+"\n"+handlers+"}\n";
            if (Config.HttpsEnabled) {
                string address=internalCa ? "https://"+Config.HttpsHost : "https://";
                string binding=Config.AllowLan ? (internalCa?Config.HttpsHost:"0.0.0.0") : "127.0.0.1";
                string cert=Config.HttpsCertificate.Replace('\\','/'), key=Config.HttpsPrivateKey.Replace('\\','/');
                string tls=internalCa ? "internal" : "\""+cert+"\" \""+key+"\"";
                caddy+=address+":"+Config.HttpsPort+" {\n bind "+binding+"\n tls "+tls+"\n"+handlers+"}\n";
            }
            File.WriteAllText(D("runtime","Caddyfile"),caddy,new UTF8Encoding(false));
            Start(P("runtime","caddy","caddy.exe"),new[]{"run","--config",D("runtime","Caddyfile"),"--adapter","caddyfile"},"web",new(){["XDG_DATA_HOME"]=D("runtime","web-data"),["XDG_CONFIG_HOME"]=D("runtime","web-config")});
            await WaitUntil(async()=> { try { var r=await http.GetAsync(Url);return r.IsSuccessStatusCode; } catch {return false;} },TimeSpan.FromSeconds(30));
            if (Config.HttpsEnabled) {
                string address = internalCa ? Config.HttpsHost : "127.0.0.1";
                await WaitUntil(async () => {
                    using var client = new TcpClient();
                    try { await client.ConnectAsync(address, Config.HttpsPort); return true; }
                    catch (SocketException) { return false; }
                },TimeSpan.FromSeconds(10));
            }
            Running=true; SetStatus("运行中");
        } catch {
            await StopAsync(); throw;
        }
    }
    public static void CheckPort(int port, string service) {
        var listener = new TcpListener(IPAddress.Any, port) { ExclusiveAddressUse = true };
        try { listener.Start(); }
        catch (SocketException) { throw new InvalidOperationException($"{service}端口 {port} 已被占用或由 Windows 保留，请选择另一个端口。"); }
        finally { listener.Stop(); }
    }
    async Task Migrate() {
        string appExists = await Sql("postgres","SELECT 1 FROM pg_roles WHERE rolname='labos_app'");
        if(appExists.Trim()!="1") await Sql("postgres","CREATE ROLE labos_app LOGIN PASSWORD '"+secrets.DbPassword+"';");
        string exists=await Sql("postgres","SELECT 1 FROM pg_database WHERE datname='labos'");
        if(exists.Trim()!="1") await Sql("postgres","CREATE DATABASE labos ENCODING 'UTF8' TEMPLATE template0;");
        await Sql("labos","CREATE TABLE IF NOT EXISTS labos_schema_migrations(version text PRIMARY KEY,sha256 text NOT NULL,applied_at timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP);");
        var applied=(await Sql("labos","SELECT version || '|' || sha256 FROM labos_schema_migrations;")).Split('\n',StringSplitOptions.RemoveEmptyEntries)
            .Select(line=>line.TrimEnd('\r').Split('|',2)).ToDictionary(pair=>pair[0],pair=>pair[1]);
        foreach(string file in Directory.GetFiles(P("sql"),"*.sql").OrderBy(Path.GetFileName)) {
            string name=Path.GetFileName(file), hash=Convert.ToHexString(SHA256.HashData(File.ReadAllBytes(file)));
            if(!System.Text.RegularExpressions.Regex.IsMatch(name,@"^\d{3}-[a-z-]+\.sql$")) throw new InvalidOperationException("无效迁移文件名");
            if(applied.TryGetValue(name,out string? old)) { if(old!=hash) throw new InvalidOperationException("已执行的数据库脚本被修改："+name+"。请提供新的升级脚本，不覆盖历史。"); continue; }
            string sql=File.ReadAllText(file).Trim().TrimStart('\uFEFF');
            const string beginPattern=@"(?im)^[ \t]*BEGIN;[ \t]*\r?$";
            const string commitPattern=@"(?im)^[ \t]*COMMIT;[ \t]*\r?$";
            bool hasBegin=System.Text.RegularExpressions.Regex.IsMatch(sql,beginPattern);
            bool endsCommit=sql.EndsWith("COMMIT;",StringComparison.OrdinalIgnoreCase);
            if(!hasBegin||!endsCommit) {
                if(!LegacyUnwrappedMigrations.Contains(name)) throw new InvalidOperationException("迁移脚本必须具有事务边界。");
                int legacyBegins=System.Text.RegularExpressions.Regex.Matches(sql,beginPattern).Count,legacyCommits=System.Text.RegularExpressions.Regex.Matches(sql,commitPattern).Count;
                if(legacyBegins!=legacyCommits) throw new InvalidOperationException("迁移脚本事务边界不配对："+name);
                Log("警告：历史迁移脚本缺少显式事务边界，将自动包裹执行："+name);
                if(legacyBegins>0) {
                    sql=System.Text.RegularExpressions.Regex.Replace(sql,beginPattern,"");
                    sql=System.Text.RegularExpressions.Regex.Replace(sql,commitPattern,"");
                }
            } else {
                // Some published migrations contain multiple transaction blocks; keep the entire file and its marker atomic.
                int begins=System.Text.RegularExpressions.Regex.Matches(sql,beginPattern).Count,commits=System.Text.RegularExpressions.Regex.Matches(sql,commitPattern).Count;
                if(begins<1||begins!=commits) throw new InvalidOperationException("迁移脚本事务边界不配对："+name);
                sql=System.Text.RegularExpressions.Regex.Replace(sql,beginPattern,"");sql=System.Text.RegularExpressions.Regex.Replace(sql,commitPattern,"");
            }
            sql="BEGIN;\n"+sql+"\nINSERT INTO labos_schema_migrations(version,sha256) VALUES('"+name+"','"+hash+"');\nCOMMIT;";
            await Sql("labos",sql);
        }
        await Sql("labos","GRANT CONNECT ON DATABASE labos TO labos_app; GRANT USAGE ON SCHEMA public TO labos_app; GRANT SELECT,INSERT,UPDATE,DELETE ON ALL TABLES IN SCHEMA public TO labos_app; REVOKE ALL ON labos_schema_migrations FROM labos_app; GRANT USAGE,SELECT ON ALL SEQUENCES IN SCHEMA public TO labos_app; GRANT TRUNCATE ON sys_oper_log,sys_logininfor,lab_purchase_catalog TO labos_app;");
    }
    async Task<string> Sql(string database,string sql) => await RunAsync(Pg("psql.exe"),new[]{"-X","-q","-A","-t","-v","ON_ERROR_STOP=1","-h","127.0.0.1","-p",Config.DbPort.ToString(),"-U","labos_owner","-d",database},new(){["PGPASSWORD"]=secrets.OwnerPassword,["PGCLIENTENCODING"]="UTF8"},sql);
    ProcessStartInfo Info(string exe,IEnumerable<string> args,Dictionary<string,string>? env=null) {
        var info=new ProcessStartInfo(exe) { UseShellExecute=false,CreateNoWindow=true,WorkingDirectory=DataDir,RedirectStandardOutput=true,RedirectStandardError=true,StandardOutputEncoding=Encoding.UTF8,StandardErrorEncoding=Encoding.UTF8 };
        foreach(string arg in args) info.ArgumentList.Add(arg);
        // Do not leak test/bootstrap secrets to unrelated child runtimes.
        info.Environment.Remove("LABOS_SETUP_ADMIN_PASSWORD");
        if(env!=null) foreach(var item in env) info.Environment[item.Key]=item.Value;
        return info;
    }
    BufferedLogWriter GetLogWriter(string log) {
        lock (logLock) {
            if (!logWriters.TryGetValue(log, out var writer)) {
                writer = new BufferedLogWriter(D("logs", log + ".log"));
                logWriters[log] = writer;
            }
            return writer;
        }
    }
    void DisposeLogWriters() {
        List<BufferedLogWriter> snapshot;
        lock (logLock) {
            snapshot = logWriters.Values.ToList();
            logWriters.Clear();
        }
        foreach (var writer in snapshot) writer.Dispose();
    }
    Process Start(string exe,IEnumerable<string> args,string log,Dictionary<string,string>? env=null) {
        var process=new Process { StartInfo=Info(exe,args,env), EnableRaisingEvents=true };
        var writer=GetLogWriter(log);
        void WriteLog(object sender,DataReceivedEventArgs e) { if(e.Data!=null) writer.WriteLine(e.Data); else writer.Flush(); }
        process.OutputDataReceived+=WriteLog; process.ErrorDataReceived+=WriteLog;
        process.Exited+=(_,_)=>writer.Flush();
        if(!process.Start()) throw new InvalidOperationException("无法启动 "+Path.GetFileName(exe));
        job!.Add(process); processes.Add(process);
        process.BeginOutputReadLine();process.BeginErrorReadLine();
        return process;
    }
    async Task<string> RunAsync(string exe,IEnumerable<string> args,Dictionary<string,string>? env=null,string? input=null) {
        var info=Info(exe,args,env); info.RedirectStandardInput=input!=null; if(input!=null) info.StandardInputEncoding=new UTF8Encoding(false);
        using var process=Process.Start(info)??throw new InvalidOperationException("无法运行 "+Path.GetFileName(exe));
        job?.Add(process);
        Task<string> output=process.StandardOutput.ReadToEndAsync(),error=process.StandardError.ReadToEndAsync();
        if(input!=null) { try { await process.StandardInput.WriteAsync(input); } catch(IOException) { /* Read the actual child error below, not only a broken-pipe symptom. */ } finally { process.StandardInput.Close(); } }
        using var timeout=new CancellationTokenSource(TimeSpan.FromMinutes(3));
        try { await process.WaitForExitAsync(timeout.Token); } catch(OperationCanceledException) { process.Kill(true);throw new InvalidOperationException(Path.GetFileName(exe)+" 执行超时。"); }
        string result=await output,err=await error;
        if(process.ExitCode!=0) {
            // SQL commands may contain passwords: never include command/stdin in logs.
            Log(Path.GetFileName(exe)+" exit="+process.ExitCode+" "+err.Replace(secrets.DbPassword,"[redacted]").Replace(secrets.OwnerPassword,"[redacted]"));
            throw new InvalidOperationException(Path.GetFileName(exe)+" 执行失败，详情见 launcher.log。");
        }
        return result;
    }
    static async Task<bool> CanConnect(int port) { try { using var c=new TcpClient();await c.ConnectAsync(IPAddress.Loopback,port);return true; }catch{return false;} }
    async Task WaitUntil(Func<Task<bool>> ready,TimeSpan timeout) {
        var watch=Stopwatch.StartNew();
        while(watch.Elapsed<timeout) {
            if(processes.Any(p=>p.HasExited)) throw new InvalidOperationException("子进程提前退出，请查看数据目录 logs 下的日志。");
            if(await ready()) return;
            await Task.Delay(700);
        }
        throw new InvalidOperationException("启动超时，请查看日志和端口设置。");
    }
    public async Task StopAsync() {
        Running=false;
        if(processes.Count==0) { SetStatus("已停止");return; }
        SetStatus("正在停止服务…");
        // Stop requests and Java before PostgreSQL; kill only handles created by this launcher.
        foreach(var process in processes.AsEnumerable().Reverse()) {
            if(process.HasExited) continue;
            if(Path.GetFileName(process.StartInfo.FileName).Equals("postgres.exe",StringComparison.OrdinalIgnoreCase)) {
                try { await RunAsync(Pg("pg_ctl.exe"),new[]{"-D",PgData,"-m","fast","-w","-t","45","stop"}); } catch(Exception e) { Log(e.Message); }
            }
            if(!process.HasExited) { process.Kill(true); await process.WaitForExitAsync(); }
        }
        foreach(var p in processes) p.Dispose(); processes.Clear(); DisposeLogWriters(); SetStatus("已停止");
    }
    public void CheckProcesses() { if(Running && processes.Any(p=>p.HasExited)) { Running=false; SetStatus("服务异常退出，请停止后重新启动并查看日志"); } }
    public static bool AutoStart {
        get { using var key=Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run"); return key?.GetValue("LabOS-WZ")!=null; }
        set { using var key=Registry.CurrentUser.CreateSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run");if(value) key.SetValue("LabOS-WZ","\""+Environment.ProcessPath+"\" --background");else key.DeleteValue("LabOS-WZ",false); }
    }
    public async Task<string?> Send(string command) {
        try {
            using var pipe=new NamedPipeClientStream(".",PipeName,PipeDirection.InOut,PipeOptions.Asynchronous);
            using var timeout=new CancellationTokenSource(TimeSpan.FromSeconds(5));
            await pipe.ConnectAsync(timeout.Token);
            using var writer=new StreamWriter(pipe,new UTF8Encoding(false),leaveOpen:true){AutoFlush=true};using var reader=new StreamReader(pipe,Encoding.UTF8,leaveOpen:true);
            await writer.WriteLineAsync(command);return await reader.ReadLineAsync(timeout.Token);
        } catch(IOException) {return null;}catch(OperationCanceledException){return null;}
    }
    public void Dispose() { DisposeLogWriters(); job?.Dispose();nativeData?.Dispose();nativeApp?.Dispose();dataLock?.Dispose(); }
}
