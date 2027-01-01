using System.ComponentModel;
using System.Diagnostics;
using System.IO.Pipes;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

namespace LabOS;

internal sealed class Job : IDisposable {
    readonly SafeFileHandle handle;
    public Job() {
        handle=CreateJobObject(IntPtr.Zero,null);
        if(handle.IsInvalid) throw new Win32Exception();
        var info=new ExtendedLimit { Basic=new BasicLimit { LimitFlags=0x2000 } }; // KILL_ON_JOB_CLOSE
        int size=Marshal.SizeOf<ExtendedLimit>();IntPtr p=Marshal.AllocHGlobal(size);
        try { Marshal.StructureToPtr(info,p,false);if(!SetInformationJobObject(handle,9,p,(uint)size)) throw new Win32Exception(); }finally{Marshal.FreeHGlobal(p);}
    }
    public void Add(Process process) {
        if (process.HasExited) return;
        if (!AssignProcessToJobObject(handle, process.Handle)) {
            if (process.HasExited) return;
            try { process.Kill(true); } catch { }
            throw new Win32Exception();
        }
    }
    public void Dispose() => handle.Dispose();
    [StructLayout(LayoutKind.Sequential)] struct BasicLimit { public long PerProcessUserTimeLimit,PerJobUserTimeLimit;public uint LimitFlags;public UIntPtr MinimumWorkingSetSize,MaximumWorkingSetSize;public uint ActiveProcessLimit;public UIntPtr Affinity;public uint PriorityClass,SchedulingClass; }
    [StructLayout(LayoutKind.Sequential)] struct IoCounters { public ulong ReadOperationCount,WriteOperationCount,OtherOperationCount,ReadTransferCount,WriteTransferCount,OtherTransferCount; }
    [StructLayout(LayoutKind.Sequential)] struct ExtendedLimit { public BasicLimit Basic;public IoCounters Io;public UIntPtr ProcessMemoryLimit,JobMemoryLimit,PeakProcessMemoryUsed,PeakJobMemoryUsed; }
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern SafeFileHandle CreateJobObject(IntPtr attrs,string? name);
    [DllImport("kernel32.dll",SetLastError=true)] static extern bool SetInformationJobObject(SafeFileHandle job,int type,IntPtr data,uint length);
    [DllImport("kernel32.dll",SetLastError=true)] static extern bool AssignProcessToJobObject(SafeFileHandle job,IntPtr process);
}

internal sealed class TrayApp : ApplicationContext {
    readonly Runtime runtime;
    readonly NotifyIcon tray;
    readonly ToolStripMenuItem state=new("未启动") { Enabled=false };
    readonly CancellationTokenSource cancel=new();
    readonly Control dispatcher=new();
    readonly System.Windows.Forms.Timer timer=new() { Interval=5000 };
    bool busy,exiting,checkingUpdate,inSettings;
    readonly bool headless;
    public TrayApp(Runtime runtime,bool background,bool headless,bool settingsFirst) {
        this.runtime=runtime;this.headless=headless;
        dispatcher.CreateControl();
        var menu=new ContextMenuStrip();menu.Items.Add(state);
        menu.Items.Add("打开管理页面",null,(_,_)=>OpenWeb());
        menu.Items.Add("启动服务",null,async(_,_)=>await Start());
        menu.Items.Add("停止服务",null,async(_,_)=>await Stop());
        menu.Items.Add(new ToolStripSeparator());menu.Items.Add("设置…",null,(_,_)=>ShowSettings());
        menu.Items.Add("检查更新…",null,async(_,_)=>await CheckUpdates());
        menu.Items.Add("更新源设置…",null,(_,_)=>ConfigureUpdates());
        menu.Items.Add("打开数据目录",null,(_,_)=>OpenPath(runtime.DataDir));
        menu.Items.Add("查看日志",null,(_,_)=>OpenPath(Path.Combine(runtime.DataDir,"logs")));
        menu.Items.Add(new ToolStripSeparator());menu.Items.Add("退出物资管理",null,async(_,_)=>await Quit());
        tray=new NotifyIcon { Icon=Icon.ExtractAssociatedIcon(Environment.ProcessPath!)??SystemIcons.Application,Text="LabOS 物资管理",ContextMenuStrip=menu,Visible=!headless };
        tray.DoubleClick+=(_,_)=>OpenWeb();
        runtime.Changed+=s=>OnUi(()=> { state.Text=s;tray.Text="LabOS-WZ · "+(s.Length>45?s[..45]:s); });
        timer.Tick+=(_,_)=> { if(!busy) runtime.CheckProcesses(); };timer.Start();
        _=Listen();
        dispatcher.BeginInvoke(async()=> { if(settingsFirst){ShowSettings();return;} bool ok=await Start();if(ok && !background && !headless && runtime.Config.OpenBrowser) OpenWeb(); });
    }
    void OnUi(Action action) { if(!dispatcher.IsDisposed) dispatcher.BeginInvoke(action); }
    async Task Listen() {
        while(!cancel.IsCancellationRequested) {
            try {
                using var pipe=new NamedPipeServerStream(runtime.PipeName,PipeDirection.InOut,1,PipeTransmissionMode.Byte,PipeOptions.Asynchronous|PipeOptions.CurrentUserOnly);
                await pipe.WaitForConnectionAsync(cancel.Token);
                using var reader=new StreamReader(pipe,Encoding.UTF8,leaveOpen:true);using var writer=new StreamWriter(pipe,new UTF8Encoding(false),leaveOpen:true){AutoFlush=true};
                string? cmd=await reader.ReadLineAsync(cancel.Token);
                bool blocked=busy || (inSettings && cmd!="status");
                await writer.WriteLineAsync(blocked?"busy":runtime.Status);
                if(cmd=="status") continue;
                if(!blocked) OnUi(()=> { if(cmd=="stop") _=Quit();else if(cmd=="settings") ShowSettings();else OpenWeb(); });
            } catch(OperationCanceledException) { break; } catch(IOException) { } catch(Exception e) {runtime.Log(e.Message);}
        }
    }
    async Task<bool> Start() {
        if(busy || runtime.Running) return runtime.Running;
        string? password=Environment.GetEnvironmentVariable("LABOS_SETUP_ADMIN_PASSWORD");Environment.SetEnvironmentVariable("LABOS_SETUP_ADMIN_PASSWORD",null);
        if(runtime.NeedsAdminPassword && password==null && !headless) {
            using var dialog=new PasswordDialog();if(dialog.ShowDialog()!=DialogResult.OK) return false;password=dialog.Password;
        }
        busy=true;
        try { await runtime.StartAsync(password);return true; }
        catch(Exception e) { runtime.ReportFailure(e.Message);if(!headless) MessageBox.Show(e.Message+"\n\n数据目录："+runtime.DataDir,"LabOS 启动失败",MessageBoxButtons.OK,MessageBoxIcon.Error);return false; }
        finally {busy=false;password=null;}
    }
    async Task Stop() {
        if(busy)return;
        busy=true;try {await runtime.StopAsync();}catch(Exception e){runtime.Log(e.Message);if(!headless)MessageBox.Show(e.Message,"停止失败");}finally{busy=false;}
    }
    void OpenWeb() { if(runtime.Running) OpenPath(runtime.Url);else if(!headless) MessageBox.Show("服务尚未启动。请在托盘菜单选择“启动服务”。", "LabOS"); }
    static void OpenPath(string path) => Process.Start(new ProcessStartInfo(path) { UseShellExecute=true });
    void ShowSettings() {
        if(busy || inSettings) { MessageBox.Show("正在启动或停止，请稍后再设置。","LabOS");return; }
        inSettings=true;
        try {
            using var dialog=new SettingsDialog(runtime);
            if(dialog.ShowDialog()==DialogResult.OK) _=Restart();
        } finally {
            inSettings=false;
        }
    }
    async Task CheckUpdates() {
        if (checkingUpdate) return;
        checkingUpdate = true;
        try { await UpdateDialog.CheckAsync(runtime, () => !busy && !exiting && runtime.Running, cancel.Token); }
        catch (Exception e) { runtime.Log("检查更新失败：" + e.Message); if (!exiting) MessageBox.Show(e.Message, "更新未完成", MessageBoxButtons.OK, MessageBoxIcon.Error); }
        finally { checkingUpdate = false; }
    }
    void ConfigureUpdates() {
        if (checkingUpdate) return;
        checkingUpdate = true;
        try { UpdateDialog.Configure(runtime); }
        catch (Exception e) { MessageBox.Show(e.Message, "无法打开更新源设置"); }
        finally { checkingUpdate = false; }
    }
    async Task Restart() { await Stop();await Start(); }
    async Task Quit() {
        if(busy || exiting)return;
        exiting=true;await Stop();cancel.Cancel();timer.Stop();tray.Visible=false;tray.Dispose();runtime.Dispose();dispatcher.Dispose();ExitThread();
    }
}

internal static class Program {
    [STAThread]
    static int Main(string[] args) {
        ApplicationConfiguration.Initialize();
        Runtime? runtime=null;
        try {
            if(args.Contains("--tls-self-test")) return LocalTls.SelfTest();
            if(args.Contains("--self-test")) return SelfTest.Run();
            runtime=new Runtime();
            if(args.Length==2 && args[0]=="--render-settings") { using var form=new SettingsDialog(runtime);form.ShowInTaskbar=false;form.StartPosition=FormStartPosition.Manual;form.Location=new Point(-30000,-30000);form.Show();Application.DoEvents();form.PerformLayout();using var image=new Bitmap(form.Width,form.Height);form.DrawToBitmap(image,new Rectangle(Point.Empty,form.Size));image.Save(args[1]);return 0; }
            if(args.Contains("--stop")||args.Contains("--status")) {
                string? reply=runtime.Send(args.Contains("--stop")?"stop":"status").GetAwaiter().GetResult();
                if(reply=="busy")return 2;
                if(args.Contains("--status"))return reply=="运行中"?0:1;
                // Wait for the owning process to close its data lock before upgrade/uninstall.
                for(int i=0;i<120;i++) {
                    try { using var test=new FileStream(Path.Combine(runtime.DataDir,"runtime.lock"),FileMode.OpenOrCreate,FileAccess.ReadWrite,FileShare.None);return 0; }catch(IOException){Thread.Sleep(500);}
                }
                return 2;
            }
            using var mutex=new Mutex(true,"Local\\"+runtime.PipeName,out bool owner);
            if(!owner) {runtime.Send(args.Contains("--settings")?"settings":(args.Contains("--background")||args.Contains("--headless")?"status":"open")).GetAwaiter().GetResult();return 0;}
            runtime.Acquire();
            Application.Run(new TrayApp(runtime,args.Contains("--background"),args.Contains("--headless"),args.Contains("--settings")));
            mutex.ReleaseMutex();return 0;
        } catch(Exception e) {
            if(args.Contains("--headless")||args.Contains("--tls-self-test")) {try{runtime?.Log("致命错误："+e.Message);}catch{}} else MessageBox.Show(e.Message,"LabOS",MessageBoxButtons.OK,MessageBoxIcon.Error);
            runtime?.Dispose();return 1;
        }
    }
}
