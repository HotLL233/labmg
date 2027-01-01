using System.Diagnostics;
using System.Text.Json;

namespace LabOS;

internal static class UpdateDialog {
    public static readonly Version Current = new(typeof(UpdateDialog).Assembly.GetName().Version!.ToString(3));
    static string SourcePath(Runtime runtime) => Path.Combine(runtime.DataDir, "update-source.json");

    public static void Configure(Runtime runtime) {
        using var dialog = new Form { Text = "LabOS 更新源设置", StartPosition = FormStartPosition.CenterScreen, ClientSize = new Size(540, 280),
            Font = new Font("Microsoft YaHei UI", 10), FormBorderStyle = FormBorderStyle.FixedDialog, MaximizeBox = false, MinimizeBox = false };
        UpdateSource source = new("", "");
        if (File.Exists(SourcePath(runtime))) {
            try { source = Runtime.Read<UpdateSource>(SourcePath(runtime)); } catch (JsonException) { }
        }
        var url = new TextBox { Text = source.ManifestUrl, Dock = DockStyle.Top, PlaceholderText = "https://发布地址/目录/update.json" };
        var key = new TextBox { Text = source.PublicKey, Multiline = true, ScrollBars = ScrollBars.Vertical, Dock = DockStyle.Fill };
        var save = new Button { Text = "保存更新源", AutoSize = true };
        var cancel = new Button { Text = "取消", AutoSize = true, DialogResult = DialogResult.Cancel };
        var browse = new Button { Text = "从 PEM 文件读取", AutoSize = true };
        browse.Click += (_, _) => {
            using var pick = new OpenFileDialog { Filter = "RSA 公钥 (*.pem)|*.pem", CheckFileExists = true };
            if (pick.ShowDialog(dialog) != DialogResult.OK) return;
            try {
                if (new FileInfo(pick.FileName).Length > 8192) throw new InvalidDataException("公钥文件过大。");
                key.Text = File.ReadAllText(pick.FileName);
            } catch (Exception e) { MessageBox.Show(dialog, e.Message, "无法读取公钥"); }
        };
        save.Click += (_, _) => {
            try {
                var next = new UpdateSource(url.Text.Trim(), key.Text.Trim());
                using var check = new WindowsUpdate(next);
                Runtime.Write(SourcePath(runtime), next);
                dialog.DialogResult = DialogResult.OK;
            } catch (Exception e) { MessageBox.Show(dialog, e.Message, "更新源未保存"); }
        };
        var layout = new TableLayoutPanel { Dock = DockStyle.Fill, Padding = new Padding(16), RowCount = 5, ColumnCount = 1 };
        for (int row = 0; row < 5; row++) layout.RowStyles.Add(new RowStyle(row == 3 ? SizeType.Percent : SizeType.AutoSize, row == 3 ? 100 : 0));
        var buttons = new FlowLayoutPanel { AutoSize = true, Dock = DockStyle.Fill };
        buttons.Controls.AddRange([save, browse, cancel]);
        layout.Controls.Add(new Label { Text = "HTTPS 清单地址", AutoSize = true }, 0, 0);
        layout.Controls.Add(url, 0, 1);
        layout.Controls.Add(new Label { Text = "发布公钥（由管理员提供）", AutoSize = true }, 0, 2);
        layout.Controls.Add(key, 0, 3);
        layout.Controls.Add(buttons, 0, 4);
        dialog.Controls.Add(layout); dialog.CancelButton = cancel;
        dialog.ShowDialog();
    }

    public static async Task CheckAsync(Runtime runtime, Func<bool> ready, CancellationToken exit) {
        if (!File.Exists(SourcePath(runtime))) {
            MessageBox.Show("请先在托盘菜单“更新源设置”配置清单地址及发布公钥。", "检查更新");
            return;
        }
        using var update = new WindowsUpdate(Runtime.Read<UpdateSource>(SourcePath(runtime)));
        using var cancel = CancellationTokenSource.CreateLinkedTokenSource(exit);
        using var progress = new Form { Text = "LabOS 在线更新", ClientSize = new Size(460, 140),
            StartPosition = FormStartPosition.CenterScreen, Font = new Font("Microsoft YaHei UI", 10),
            FormBorderStyle = FormBorderStyle.FixedDialog, MaximizeBox = false, MinimizeBox = false };
        var text = new Label { Text = $"当前版本 {Current}，正在检查更新…", AutoSize = true };
        var bar = new ProgressBar { Width = 420, Height = 16, Style = ProgressBarStyle.Marquee };
        var abort = new Button { Text = "取消", AutoSize = true };
        abort.Click += (_, _) => cancel.Cancel();
        progress.FormClosing += (_, _) => cancel.Cancel();
        var layout = new FlowLayoutPanel { Dock = DockStyle.Fill, FlowDirection = FlowDirection.TopDown, WrapContents = false, Padding = new Padding(16) };
        layout.Controls.AddRange([text, bar, abort]); progress.Controls.Add(layout);
        progress.Show();
        string? folder = null;
        bool handedOff = false;
        try {
            var release = await update.CheckAsync(Current, cancel.Token);
            cancel.Token.ThrowIfCancellationRequested();
            if (release is null) { MessageBox.Show(progress, $"当前版本 {Current} 已是更新源的最新版本。", "检查更新"); return; }
            var package = release.Packages.Single(p => p.Kind == "full");
            var small = release.Packages.SingleOrDefault(p => p.Kind == "small" && p.FromVersion == Current.ToString());
            var choice = small is null
                ? MessageBox.Show(progress, $"发现版本 {release.Version}。下载完整包（{MiB(package.Size)}）？下载期间服务继续运行。", "检查更新", MessageBoxButtons.OKCancel)
                : MessageBox.Show(progress, $"发现版本 {release.Version}。下载期间服务继续运行。\n\n是：小升级包（{MiB(small.Size)}）\n否：完整安装包（{MiB(package.Size)}）\n取消：不下载", "选择安装包", MessageBoxButtons.YesNoCancel);
            if (choice == DialogResult.Cancel) return;
            if (choice == DialogResult.Yes) package = small!;
            cancel.Token.ThrowIfCancellationRequested();
            string updates = Path.Combine(runtime.DataDir, "updates");
            Directory.CreateDirectory(updates);
            if ((File.GetAttributes(updates) & FileAttributes.ReparsePoint) != 0) throw new IOException("更新目录不能是链接。");
            Runtime.SecureDirectory(updates);
            folder = Path.Combine(updates, "pending-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(folder);
            string installer = Path.Combine(folder, "update.exe");
            text.Text = $"正在下载 {release.Version}（{MiB(package.Size)}）";
            bar.Style = ProgressBarStyle.Continuous;
            await update.DownloadAsync(release, package, installer, new Progress<int>(percent => { if (!bar.IsDisposed) bar.Value = percent; }), cancel.Token);
            cancel.Token.ThrowIfCancellationRequested();
            text.Text = "安装包已校验";
            if (MessageBox.Show(progress, "现在安装？LabOS 将短暂停机，请先通知使用人员保存工作。", "确认更新", MessageBoxButtons.OKCancel, MessageBoxIcon.Warning, MessageBoxDefaultButton.Button2) != DialogResult.OK) return;
            if (!ready()) throw new InvalidOperationException("请等待 LabOS 服务正常运行后再安装更新。");
            if (release.ExpiresAt <= DateTimeOffset.UtcNow) throw new InvalidDataException("更新清单已过期，请重新检查。");
            var runner = Path.Combine(folder, "LabOSUpgradePreflight.exe");
            File.Copy(Path.Combine(runtime.AppDir, "LabOSUpgradePreflight.exe"), runner);
            var info = new ProcessStartInfo(runner) { UseShellExecute = false, CreateNoWindow = true, WorkingDirectory = folder };
            foreach (string argument in new[] { "apply-update", runtime.AppDir, runtime.DataDir, Current.ToString(), release.Version,
                package.Sha256, package.Size.ToString(System.Globalization.CultureInfo.InvariantCulture), runtime.Running ? Environment.ProcessId.ToString() : "0" }) info.ArgumentList.Add(argument);
            using var process = Process.Start(info) ?? throw new IOException("无法启动独立更新助手。");
            handedOff = true;
            progress.Close();
            await process.WaitForExitAsync(exit);
        } catch (OperationCanceledException) when (cancel.IsCancellationRequested) { }
        catch (OperationCanceledException) { throw new IOException("检查或下载安装包超时，服务未停止。"); }
        finally {
            if (!handedOff && folder != null) {
                try { File.Delete(Path.Combine(folder, "update.exe")); File.Delete(Path.Combine(folder, "LabOSUpgradePreflight.exe")); Directory.Delete(folder); }
                catch (IOException) { } catch (UnauthorizedAccessException) { }
            }
        }
    }

    static string MiB(long bytes) => $"{bytes / (1024.0 * 1024):F1} MiB";
}
