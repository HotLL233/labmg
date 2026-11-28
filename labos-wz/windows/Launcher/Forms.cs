using System.Text;
namespace LabOS;
internal sealed class PasswordDialog : Form {
    readonly TextBox password=new() { UseSystemPasswordChar=true,Width=290 },confirm=new() { UseSystemPasswordChar=true,Width=290 };
    public string Password => password.Text;
    public PasswordDialog() {
        Text="LabOS 物资管理 · 首次初始化";Font=new Font("Microsoft YaHei UI",10);AutoScaleMode=AutoScaleMode.Dpi;StartPosition=FormStartPosition.CenterScreen;FormBorderStyle=FormBorderStyle.FixedDialog;MaximizeBox=false;MinimizeBox=false;ClientSize=new Size(460,270);
        var layout=new TableLayoutPanel { Dock=DockStyle.Fill,Padding=new Padding(22),ColumnCount=2,RowCount=4 };
        layout.Controls.Add(new Label { Text="设置管理员 admin 的初始密码。密码不写入安装包或日志，请妥善保管。",AutoSize=true,MaximumSize=new Size(410,0) },0,0);layout.SetColumnSpan(layout.GetControlFromPosition(0,0)!,2);
        layout.Controls.Add(new Label {Text="密码",AutoSize=true},0,1);layout.Controls.Add(password,1,1);layout.Controls.Add(new Label{Text="确认密码",AutoSize=true},0,2);layout.Controls.Add(confirm,1,2);
        var save=new Button {Text="初始化并启动",AutoSize=true};save.Click+=(_,_)=> {
            if(Password.Length<12||Password.Length>64||Encoding.UTF8.GetByteCount(Password)>72||Password!=confirm.Text) {MessageBox.Show("两次密码须一致，长度12–64字符，UTF-8最多72字节。");return;} DialogResult=DialogResult.OK;Close();
        };
        layout.Controls.Add(save,1,3);Controls.Add(layout);AcceptButton=save;
    }
}
internal sealed class SettingsDialog : Form {
    public SettingsDialog(Runtime runtime) {
        Text="LabOS 物资管理设置";Font=new Font("Microsoft YaHei UI",10);AutoScaleMode=AutoScaleMode.Dpi;StartPosition=FormStartPosition.CenterScreen;MinimumSize=new Size(620,620);Size=new Size(680,690);
        var layout=new TableLayoutPanel {Dock=DockStyle.Fill,Padding=new Padding(22),ColumnCount=2,AutoScroll=true};layout.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,145));layout.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
        var captions = new Dictionary<Control,Label>();
        void Add(string label,Control control) {
            int row=layout.RowCount++;
            var caption = new Label{Text=label,AutoSize=true,Margin=new Padding(0,10,8,10)};
            layout.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            layout.Controls.Add(caption,0,row);captions.Add(control,caption);
            control.Margin=new Padding(0,6,0,6);control.Dock=DockStyle.Top;layout.Controls.Add(control,1,row);
        }
        void ShowFields(bool visible, params Control[] controls) {
            foreach (var control in controls) control.Visible=captions[control].Visible=visible;
        }
        Add("安装目录",new TextBox{Text=runtime.AppDir,ReadOnly=true});Add("数据目录",new TextBox{Text=runtime.DataDir,ReadOnly=true});
        Add("目录说明",new Label{Text="数据目录在安装时选择。迁移数据请先退出程序并完整备份，不能仅修改路径。",AutoSize=true,MaximumSize=new Size(420,0)});
        NumericUpDown Number(int value,int min,int max)=>new(){Minimum=min,Maximum=max,Value=value};
        var web=Number(runtime.Config.WebPort,1024,65535);var db=Number(runtime.Config.DbPort,1024,65535);var cache=Number(runtime.Config.CachePort,1024,65535);var api=Number(runtime.Config.ApiPort,1024,65535);var heap=Number(runtime.Config.HeapMb,384,2048);heap.Increment=128;
        Add("网页访问端口",web);Add("数据库端口",db);Add("会话缓存端口",cache);Add("后端端口",api);Add("Java内存上限 MB",heap);
        const int localHttp=0, lanHttp=1, externalHttps=2, builtInHttps=3;
        var mode=new ComboBox{DropDownStyle=ComboBoxStyle.DropDownList};
        mode.Items.AddRange(new object[]{"仅本机 HTTP","局域网 HTTP","Lucky / 外部 HTTPS（推荐用于手机扫码）","LabOS 内置 HTTPS"});
        Uri.TryCreate(runtime.Config.ProxyPublicUrl,UriKind.Absolute,out var proxy);
        mode.SelectedIndex=proxy!=null ? externalHttps : runtime.Config.HttpsEnabled ? builtInHttps : runtime.Config.AllowLan ? lanHttp : localHttp;
        Add("访问方式",mode);
        var proxyHost=new TextBox{Text=proxy?.Host ?? "",PlaceholderText="例如 lab.example.com"};
        var proxyPort=Number(proxy?.Port ?? 443,1,65535);
        Add("外部 HTTPS 域名",proxyHost);Add("外部 HTTPS 端口",proxyPort);
        var proxyHelp=new Label{AutoSize=true,MaximumSize=new Size(420,0)};Add("Lucky 转发目标",proxyHelp);
        var httpsPort=Number(Math.Clamp(runtime.Config.HttpsPort,1,65535),1,65535);Add("内置 HTTPS 端口",httpsPort);
        var host=new TextBox{Text=runtime.Config.HttpsHost,PlaceholderText="例如 lab.example.com 或局域网 IP"};Add("证书域名或 IP",host);
        var lan=new CheckBox{Text="允许局域网访问内置 HTTPS",Checked=!runtime.Config.HttpsEnabled||runtime.Config.AllowLan,AutoSize=true};Add("HTTPS 监听范围",lan);
        var cert=new TextBox{Text=runtime.Config.HttpsCertificate,PlaceholderText="证书链 PEM 文件完整路径"};
        var key=new TextBox{Text=runtime.Config.HttpsPrivateKey,PlaceholderText="未加密私钥 PEM 文件完整路径"};
        Control FilePicker(TextBox box) {
            var panel=new TableLayoutPanel{ColumnCount=2,AutoSize=true,Dock=DockStyle.Top};panel.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));panel.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));box.Dock=DockStyle.Fill;
            var browse=new Button{Text="选择…",AutoSize=true};browse.Click+=(_,_)=>{using var dialog=new OpenFileDialog{Filter="PEM 文件 (*.pem;*.crt;*.key)|*.pem;*.crt;*.key|所有文件 (*.*)|*.*",CheckFileExists=true};if(dialog.ShowDialog(this)==DialogResult.OK) box.Text=dialog.FileName;};panel.Controls.Add(box,0,0);panel.Controls.Add(browse,1,0);return panel;
        }
        var internalCa=new CheckBox{Text="内置本地 CA（手机须安装根证书）",Checked=runtime.Config.HttpsUseInternalCa || (string.IsNullOrWhiteSpace(cert.Text)&&string.IsNullOrWhiteSpace(key.Text)),AutoSize=true};
        Add("证书方式",internalCa);
        var certPicker=FilePicker(cert);var keyPicker=FilePicker(key);
        Add("证书文件",certPicker);Add("私钥文件",keyPicker);
        var export=new Button{Text="导出手机信任证书",AutoSize=true};
        export.Click+=(_,_)=>{
            try {
                byte[] publicCertificate;
                if(internalCa.Checked){
                    if(!runtime.Config.HttpsEnabled||!runtime.Config.HttpsUseInternalCa||!File.Exists(runtime.InternalRootCertificate))throw new InvalidOperationException("请先保存自动签发设置并成功启动 HTTPS，再导出手机信任证书。");
                    using var root=System.Security.Cryptography.X509Certificates.X509Certificate2.CreateFromPem(File.ReadAllText(runtime.InternalRootCertificate));
                    publicCertificate=root.Export(System.Security.Cryptography.X509Certificates.X509ContentType.Cert);
                }else publicCertificate=LocalTls.PhoneCertificate(runtime.DataDir,cert.Text.Trim());
                using var dialog=new SaveFileDialog{Filter="根证书 (*.cer)|*.cer",DefaultExt="cer",AddExtension=true,FileName="LabOS-手机信任证书.cer"};
                if(dialog.ShowDialog(this)==DialogResult.OK){
                    if(!string.Equals(Path.GetExtension(dialog.FileName),".cer",StringComparison.OrdinalIgnoreCase))throw new InvalidOperationException("请选择 .cer 文件名。");
                    File.WriteAllBytes(dialog.FileName,publicCertificate);
                    MessageBox.Show(this,"只需把导出的 .cer 文件发送到手机，不要发送任何私钥。仅在受信任的设备上安装根证书。","根证书已导出");
                }
            } catch(Exception e){MessageBox.Show(this,e.Message,"未导出根证书");}
        };
        Add("局域网证书",export);

        var mobileAddress=new TextBox{ReadOnly=true};Add("手机及扫码网址",mobileAddress);
        void UpdateAccess() {
            bool external=mode.SelectedIndex==externalHttps, builtIn=mode.SelectedIndex==builtInHttps;
            ShowFields(external,proxyHost,proxyPort,proxyHelp);
            ShowFields(builtIn,host,httpsPort,lan,internalCa,export);
            ShowFields(builtIn&&!internalCa.Checked,certPicker,keyPicker);
            proxyHelp.Text=$"http://127.0.0.1:{(int)web.Value}。在 Lucky 设置相同的对外端口，使用可信证书并保留原始 Host。";
            string address=(external ? proxyHost.Text : host.Text).Trim();
            mobileAddress.Text=(external || builtIn && lan.Checked) && address.Length>0
                ? Settings.HttpsUrl(address,(int)(external ? proxyPort.Value : httpsPort.Value)) : "";
        }
        mode.SelectedIndexChanged+=(_,_)=>UpdateAccess();
        proxyHost.TextChanged+=(_,_)=>UpdateAccess();proxyPort.ValueChanged+=(_,_)=>UpdateAccess();
        host.TextChanged+=(_,_)=>UpdateAccess();httpsPort.ValueChanged+=(_,_)=>UpdateAccess();
        lan.CheckedChanged+=(_,_)=>UpdateAccess();internalCa.CheckedChanged+=(_,_)=>UpdateAccess();web.ValueChanged+=(_,_)=>UpdateAccess();
        UpdateAccess();
        var startup=new CheckBox{Text="登录 Windows 后自动启动（当前用户）",Checked=Runtime.AutoStart,AutoSize=true};Add("自动启动",startup);
        var browser=new CheckBox{Text="手动启动时自动打开网页",Checked=runtime.Config.OpenBrowser,AutoSize=true};Add("浏览器",browser);
        var buttons=new FlowLayoutPanel{AutoSize=true};var save=new Button{Text="保存并重启",AutoSize=true};var cancel=new Button{Text="取消",AutoSize=true,DialogResult=DialogResult.Cancel};buttons.Controls.AddRange(new Control[]{save,cancel});Add("",buttons);
        save.Click+=(_,_)=> {
            try {
                bool external=mode.SelectedIndex==externalHttps, builtIn=mode.SelectedIndex==builtInHttps;
                string publicUrl="";
                if (external) {
                    string domain=proxyHost.Text.Trim();
                    if (Uri.CheckHostName(domain)!=UriHostNameType.Dns) throw new InvalidOperationException("请填写外部 HTTPS 域名，端口在下一项设置。");
                    publicUrl=Settings.HttpsUrl(domain,(int)proxyPort.Value);
                }
                var config=new Settings {
                    WebPort=(int)web.Value,DbPort=(int)db.Value,CachePort=(int)cache.Value,ApiPort=(int)api.Value,HeapMb=(int)heap.Value,
                    AllowLan=mode.SelectedIndex==lanHttp || builtIn&&lan.Checked,ProxyPublicUrl=publicUrl,
                    HttpsEnabled=builtIn,HttpsUseInternalCa=internalCa.Checked,HttpsPort=(int)httpsPort.Value,
                    HttpsHost=host.Text.Trim(),HttpsCertificate=cert.Text.Trim(),HttpsPrivateKey=key.Text.Trim(),OpenBrowser=browser.Checked
                };
                config.Validate();
                bool alreadyListening=runtime.Running&&runtime.Config.HttpsEnabled&&runtime.Config.HttpsPort==config.HttpsPort;
                if (config.HttpsEnabled&&!alreadyListening) Runtime.CheckPort(config.HttpsPort,"内置 HTTPS");
                Runtime.AutoStart=startup.Checked;Runtime.Write(Path.Combine(runtime.DataDir,"settings.json"),config);runtime.Config=config;
                DialogResult=DialogResult.OK;Close();
            } catch(Exception e) {MessageBox.Show(e.Message,"设置未保存");}
        };
        Controls.Add(layout);AcceptButton=save;CancelButton=cancel;
    }
}
internal static class SelfTest {
    public static int Run() {
        void Assert(bool value,string message) {if(!value)throw new InvalidOperationException(message);}
        bool Reject(Action action) {try{action();return false;}catch(InvalidOperationException){return true;}}
        Assert(Reject(()=>new Settings{WebPort=55432}.Validate()),"duplicate ports");
        Assert(Reject(()=>new Settings{HeapMb=128}.Validate()),"heap limit");
        var tls = new Settings{HttpsEnabled=true,AllowLan=true,HttpsPort=443,HttpsHost="lab.example.test"};
        tls.Validate(checkCertificate:false);
        Assert(tls.PublicUrl()=="https://lab.example.test","standard port URL");
        tls.HttpsPort=9443;tls.Validate(checkCertificate:false);
        Assert(tls.PublicUrl()=="https://lab.example.test:9443","custom port URL");
        tls.HttpsPort=tls.WebPort;Assert(Reject(()=>tls.Validate(checkCertificate:false)),"HTTPS port collision");
        Assert(Reject(()=>Runtime.ValidateDataPath(@"C:\app\data",@"C:\app")),"nested path");
        Assert(Reject(()=>Runtime.ValidateDataPath(@"C:\",@"D:\app")),"root directory");
        Assert(Reject(()=>Runtime.ValidateDataPath(@"\\server\data",@"D:\app")),"network path");
        Assert(Runtime.ValidateDataPath(@"D:\实验室 数据",@"C:\LabOS")==@"D:\实验室 数据","Chinese and spaces");
        using(var key=Microsoft.Win32.Registry.CurrentUser.CreateSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run")) {
            object? previous=key.GetValue("LabOS-WZ");
            try { Runtime.AutoStart=false;Assert(!Runtime.AutoStart,"autostart off");Runtime.AutoStart=true;Assert(Runtime.AutoStart && (key.GetValue("LabOS-WZ") as string)!.Contains("--background"),"autostart on"); }
            finally { if(previous==null) key.DeleteValue("LabOS-WZ",false);else key.SetValue("LabOS-WZ",previous); }
        }
        string temp=Path.Combine(Path.GetTempPath(),"labos-self-test-"+Guid.NewGuid());Directory.CreateDirectory(temp);
        try { using(var alias=new NativePath(temp,true)) { Assert(Directory.Exists(alias.Path),"DOS alias resolves");File.WriteAllText(Path.Combine(alias.Path,"alias-test"),"ok");Assert(File.Exists(Path.Combine(temp,"alias-test")),"DOS alias writes to real directory");
                using var appAlias=new NativePath(AppContext.BaseDirectory.TrimEnd('\\'),true);
                string passwordFile=Path.Combine(alias.Path,"init-password");File.WriteAllText(passwordFile,Secrets.NewSecret());
                var info=new System.Diagnostics.ProcessStartInfo(Path.Combine(appAlias.Path,"runtime","postgresql","bin","initdb.exe")) { UseShellExecute=false,CreateNoWindow=true,RedirectStandardOutput=true,RedirectStandardError=true,WorkingDirectory=alias.Path };
                foreach(var arg in new[]{"-D",Path.Combine(alias.Path,"test-pg"),"-U","test_owner","--encoding=UTF8","--locale=C","--auth=scram-sha-256","--pwfile="+passwordFile})info.ArgumentList.Add(arg);
                using var process=System.Diagnostics.Process.Start(info)!;var output=process.StandardOutput.ReadToEndAsync();var error=process.StandardError.ReadToEndAsync();process.WaitForExit();
                Assert(process.ExitCode==0,"PostgreSQL initializes through native DOS aliases: "+error.GetAwaiter().GetResult());
                Assert(File.Exists(Path.Combine(temp,"test-pg","PG_VERSION")),"PostgreSQL alias points to actual data"); } Runtime.SecureDirectory(temp);Runtime.Write(Path.Combine(temp,"config.json"),new Settings{HeapMb=512});Assert(Runtime.Read<Settings>(Path.Combine(temp,"config.json")).HeapMb==512,"roundtrip"); }
        finally {Directory.Delete(temp,true);}
        return 0;
    }
}
