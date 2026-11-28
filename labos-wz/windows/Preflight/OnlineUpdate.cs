using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Net;
using System.Security.Cryptography;
using System.Text;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Microsoft.Win32;

internal static class OnlineUpdate {
    const string Key = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\{01A20892-E31C-7F63-B8BC-E8AD0812F61A}_is1";
    static readonly JavaScriptSerializer Json = new JavaScriptSerializer { MaxJsonLength = 32768, RecursionLimit = 12 };

    static string PathValue(string value) {
        if (String.IsNullOrWhiteSpace(value) || value.Length < 4 || value.Substring(1, 2) != @":\" || value.IndexOf('"') >= 0)
            throw new IOException("安装及数据路径必须是本地绝对路径。");
        return Path.GetFullPath(value).TrimEnd('\\');
    }
    static bool SamePath(string a, string b) { return b != null && PathValue(a).Equals(PathValue(b), StringComparison.OrdinalIgnoreCase); }
    static string Quote(string value) { return "\"" + value + "\""; }
    static string Value(string name) {
        using (var key = Registry.CurrentUser.OpenSubKey(Key)) return key == null ? null : key.GetValue(name) as string;
    }
    static Dictionary<string, object> Read(string file) {
        if (new FileInfo(file).Length > 32768) throw new IOException("配置文件大小无效：" + Path.GetFileName(file));
        return Json.Deserialize<Dictionary<string, object>>(File.ReadAllText(file));
    }
    static Version ReleaseVersion(string text) {
        Version version;
        if (!Version.TryParse(text, out version) || version.Build < 0 || version.Revision != -1 || version.ToString() != text)
            throw new IOException("升级版本号无效。");
        return version;
    }
    static void VerifyInstall(string app, string data, string version) {
        if (!SamePath(app, Value("InstallLocation")) || Value("DisplayVersion") != version ||
            !File.Exists(Path.Combine(app, "labos-wz.app")) || !File.Exists(Path.Combine(data, "labos-wz.instance")) ||
            !SamePath(data, Read(Path.Combine(app, "install.json"))["dataDirectory"] as string) ||
            FileVersionInfo.GetVersionInfo(Path.Combine(app, "LabOS.dll")).ProductVersion != version)
            throw new IOException("安装版本、目录或产品标识已变化。不会对其他实例执行更新。");
    }
    static Process Start(string file, string arguments, string workingDirectory) {
        var process = Process.Start(new ProcessStartInfo(file, arguments) { UseShellExecute = false, CreateNoWindow = true, WorkingDirectory = workingDirectory });
        if (process == null) throw new IOException("无法启动 " + Path.GetFileName(file));
        return process;
    }
    static void Restart(string app, string data, string version, bool headless) {
        VerifyInstall(app, data, version);
        using (var service = Start(Path.Combine(app, "LabOS.exe"), headless ? "--headless" : "--background", app)) {
            var timer = Stopwatch.StartNew();
            while (timer.Elapsed < TimeSpan.FromMinutes(6)) {
                if (service.WaitForExit(500)) throw new IOException("更新后的启动器提前退出，请检查 launcher.log。");
                Dictionary<string, object> state;
                try { state = Read(Path.Combine(data, "status.json")); }
                catch (IOException) { continue; }
                if (!Object.Equals(state["pid"], service.Id)) continue;
                string status = state["status"] as string ?? "";
                if (status.StartsWith("启动失败", StringComparison.Ordinal)) throw new IOException(status);
                if (!Object.Equals(state["running"], true)) continue;
                Uri url;
                if (!Uri.TryCreate(state["url"] as string, UriKind.Absolute, out url) || url.Scheme != "http" || url.Host != "127.0.0.1" || url.AbsolutePath != "/")
                    throw new IOException("服务状态未返回预期的本机网页地址。");
                try {
                    var request = (HttpWebRequest)WebRequest.Create(url);
                    request.Proxy = null; request.Method = "HEAD"; request.Timeout = 2000; request.AllowAutoRedirect = false;
                    using (var response = (HttpWebResponse)request.GetResponse()) if (response.StatusCode == HttpStatusCode.OK) return;
                } catch (WebException) { }
            }
            throw new IOException("等待服务恢复超时，请检查托盘和运行日志。");
        }
    }

    public static int Run(string[] args) {
        bool headless = args.Length == 9 && args[8] == "--headless";
        if (args.Length != 8 && !headless) return 3;
        string installer = null, log = null, setupLog = null;
        try {
            string app = PathValue(args[1]), data = PathValue(args[2]), source = args[3], target = args[4];
            if (ReleaseVersion(target) <= ReleaseVersion(source)) throw new IOException("更新只允许安装更高版本。");
            string folder = PathValue(AppDomain.CurrentDomain.BaseDirectory);
            if (!SamePath(Path.GetDirectoryName(folder), Path.Combine(data, "updates")) || !Path.GetFileName(folder).StartsWith("pending-", StringComparison.Ordinal) ||
                (File.GetAttributes(folder) & FileAttributes.ReparsePoint) != 0 || (File.GetAttributes(Path.GetDirectoryName(folder)) & FileAttributes.ReparsePoint) != 0)
                throw new IOException("更新暂存目录无效。");
            VerifyInstall(app, data, source);
            log = Path.Combine(data, "logs", "online-update.log");
            setupLog = Path.Combine(data, "logs", Path.GetFileName(folder) + ".log");
            int pid = Int32.Parse(args[7], System.Globalization.CultureInfo.InvariantCulture);
            long size = Int64.Parse(args[6], System.Globalization.CultureInfo.InvariantCulture);
            using (var old = Process.GetProcessById(pid)) {
                if (!SamePath(old.MainModule.FileName, Path.Combine(app, "LabOS.exe"))) throw new IOException("待更新的启动器已变化，请重新检查更新。");
                installer = Path.Combine(folder, "update.exe");
                if ((File.GetAttributes(installer) & FileAttributes.ReparsePoint) != 0) throw new IOException("更新包不能是链接。");
                int result;
                // Disallow writes/deletion between final hash check and installer exit.
                using (var file = new FileStream(installer, FileMode.Open, FileAccess.Read, FileShare.Read))
                using (var sha = SHA256.Create()) {
                    if (size < 1 || size > 1073741824L || file.Length != size || !BitConverter.ToString(sha.ComputeHash(file)).Replace("-", "").Equals(args[5], StringComparison.OrdinalIgnoreCase))
                        throw new IOException("暂存安装包校验失败，LabOS 未停止。");
                    var metadata = FileVersionInfo.GetVersionInfo(installer);
                    Version version = ReleaseVersion(target);
                    string description = (metadata.FileDescription ?? "").TrimEnd();
                    if ((metadata.ProductName ?? "").TrimEnd() != "LabOS-WZ" || metadata.FileMajorPart != version.Major || metadata.FileMinorPart != version.Minor ||
                        metadata.FileBuildPart != version.Build || metadata.FilePrivatePart != 0 ||
                        (description != "LabOS-WZ windows-x64 full" && description != "LabOS-WZ windows-x64 small from " + source))
                        throw new IOException("安装包自身的产品、平台或适用版本不匹配，LabOS 未停止。");
                    WriteLog(log, "Installing " + source + " -> " + target + "; Inno log: " + setupLog);
                    string options = "/VERYSILENT /SUPPRESSMSGBOXES /NOCANCEL /NORESTART /SP- /RESTARTEXITCODE=3010" +
                        " /ONLINEFROM=" + source + " /DIR=" + Quote(app) + " /DATADIR=" + Quote(data) + " /LOG=" + Quote(setupLog);
                    using (var setup = Start(installer, options, folder)) {
                        setup.WaitForExit();
                        result = setup.ExitCode;
                    }
                }
                if (result != 0) {
                    if (result == 7 && old.WaitForExit(3000)) Restart(app, data, source, headless);
                    throw new IOException(result == 3010 ? "安装已结束但需要重启 Windows。" :
                        "安装未完成（代码 " + result + "）。若使用小包，请重新选择完整包。" + (old.HasExited ? "请核对服务状态。" : "原服务未被关闭。"));
                }
                if (!old.WaitForExit(10000)) throw new IOException("原启动器尚未退出，无法确认更新。");
            }
            Restart(app, data, target, headless);
            WriteLog(log, "PASS installed " + target + "; loopback health OK");
            if (!headless) MessageBox.Show("已升级至 " + target + "，服务已恢复。", "LabOS 在线更新");
            return 0;
        } catch (Exception e) {
            WriteLog(log, "FAIL " + e.Message);
            if (!headless) MessageBox.Show(e.Message + (setupLog == null ? "" : "\n\n安装日志：" + setupLog), "LabOS 更新未完成", MessageBoxButtons.OK, MessageBoxIcon.Error);
            return 2;
        } finally {
            try { if (installer != null) File.Delete(installer); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
    }

    static void WriteLog(string path, string message) {
        if (path == null) return;
        try { File.AppendAllText(path, DateTimeOffset.Now.ToString("s") + " " + message + Environment.NewLine, Encoding.UTF8); }
        catch (IOException) { } catch (UnauthorizedAccessException) { }
    }
}
