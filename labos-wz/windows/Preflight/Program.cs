using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Web.Script.Serialization;

// The default and verify modes are read-only installer preflights.
internal static class Program {
    const int MoreData=234;
    [StructLayout(LayoutKind.Sequential)] struct UniqueProcess { public int Id; public System.Runtime.InteropServices.ComTypes.FILETIME Start; }
    [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)] struct ProcessInfo {
        public UniqueProcess Process;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=256)] public string Name;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=64)] public string Service;
        public int Type; public uint Status,Session;
        [MarshalAs(UnmanagedType.Bool)] public bool Restartable;
    }
    [DllImport("rstrtmgr.dll",CharSet=CharSet.Unicode)] static extern int RmStartSession(out uint handle,int flags,StringBuilder key);
    [DllImport("rstrtmgr.dll",CharSet=CharSet.Unicode)] static extern int RmRegisterResources(uint handle,uint count,[MarshalAs(UnmanagedType.LPArray,ArraySubType=UnmanagedType.LPWStr)] string[] files,uint apps,IntPtr processes,uint services,IntPtr serviceNames);
    [DllImport("rstrtmgr.dll")] static extern int RmGetList(uint handle,out uint needed,ref uint count,[In,Out] ProcessInfo[] info,ref uint reason);
    [DllImport("rstrtmgr.dll")] static extern int RmEndSession(uint handle);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern IntPtr CreateFileW(string path,uint access,uint share,IntPtr security,uint mode,uint flags,IntPtr template);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
    static readonly IntPtr Invalid=new IntPtr(-1);
    static List<string> Targets(string root,string manifest,bool verify) {
        var serializer=new JavaScriptSerializer { MaxJsonLength=20*1024*1024, RecursionLimit=20 };
        object[] rows=serializer.DeserializeObject(File.ReadAllText(manifest,Encoding.UTF8)) as object[];
        if(rows==null||rows.Length==0||rows.Length>50000)throw new IOException("安装文件清单无效");
        var files=new List<string>();string prefix=root.TrimEnd(Path.DirectorySeparatorChar)+Path.DirectorySeparatorChar;
        foreach(object row in rows) {
            var item=row as Dictionary<string,object>;object raw;
            if(item==null||!item.TryGetValue("path",out raw)||!(raw is string))throw new IOException("安装文件清单无效");
            string relative=(string)raw;if(String.IsNullOrWhiteSpace(relative)||Path.IsPathRooted(relative))throw new IOException("安装文件路径无效");
            string target=Path.GetFullPath(Path.Combine(root,relative));if(!target.StartsWith(prefix,StringComparison.OrdinalIgnoreCase))throw new IOException("安装文件路径越界");
            string current=root;string[] parts=relative.Split(new[]{'\\','/'},StringSplitOptions.RemoveEmptyEntries);
            foreach(string part in parts){if(part=="."||part=="..")throw new IOException("安装文件路径无效");current=Path.Combine(current,part);if(!File.Exists(current)&&!Directory.Exists(current))continue;FileAttributes a=File.GetAttributes(current);if((a&FileAttributes.ReparsePoint)!=0)throw new IOException("安装路径包含链接，无法安全检查："+current);}
            if(verify){
                object hash;
                if(!item.TryGetValue("sha256",out hash)||!(hash is string)||!File.Exists(target)) throw new IOException("缺少原安装文件："+relative);
                using(var stream=File.OpenRead(target))using(var sha=SHA256.Create()){
                    var actual=BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", "");
                    if(!actual.Equals((string)hash,StringComparison.OrdinalIgnoreCase))throw new IOException("原安装文件与小包不兼容："+relative);
                }
            } else if(File.Exists(target)){if((File.GetAttributes(target)&FileAttributes.ReadOnly)!=0)throw new IOException("安装目录包含只读目标，无法安全替换："+target);files.Add(target);}
        }
        string ownManifest=Path.Combine(root,"files.sha256.json");if(File.Exists(ownManifest))files.Add(ownManifest);
        return files;
    }
    static int Check(string root,string manifest,bool verify,out string message) {
        message="";if(!Path.IsPathRooted(root)) throw new IOException("安装路径不是绝对路径");
        root=Path.GetFullPath(root);if(!Directory.Exists(root)){if(verify)throw new IOException("原安装目录不存在");return 0;}
        if((File.GetAttributes(root)&FileAttributes.ReparsePoint)!=0)throw new IOException("安装目录是链接，无法安全检查");
        var files=Targets(root,manifest,verify);if(verify||files.Count==0)return 0;
        uint session;int status=RmStartSession(out session,0,new StringBuilder(33));if(status!=0)throw new IOException("无法启动文件占用检查，错误码 "+status);
        try {
            status=RmRegisterResources(session,(uint)files.Count,files.ToArray(),0,IntPtr.Zero,0,IntPtr.Zero);if(status!=0)throw new IOException("无法登记文件占用检查，错误码 "+status);
            bool resolved=false;for(int attempt=0;attempt<4;attempt++) {
                uint needed,count=0,reason=0;status=RmGetList(session,out needed,ref count,null,ref reason);
                if(status==0){resolved=true;break;}if(status!=MoreData)throw new IOException("无法读取占用进程，错误码 "+status);
                var list=new ProcessInfo[needed];count=needed;status=RmGetList(session,out needed,ref count,list,ref reason);
                if(status==MoreData)continue;if(status!=0)throw new IOException("无法读取占用进程，错误码 "+status);
                if(count>0){var text=new StringBuilder("以下进程正在使用安装目录文件，请确认业务后正常停止；安装未覆盖文件：\r\n");for(int i=0;i<count&&i<20;i++)text.AppendFormat("{0} (PID {1}){2}\r\n",list[i].Name,list[i].Process.Id,String.IsNullOrWhiteSpace(list[i].Service)?"":" 服务: "+list[i].Service);message=text.ToString();return 2;}
                resolved=true;break;
            }
            if(!resolved)throw new IOException("文件占用状态持续变化，无法安全检查");
            // DELETE access is only opened and immediately closed; no data or attributes are changed.
            foreach(string file in files){IntPtr h=CreateFileW(file,0x10000,7,IntPtr.Zero,3,0x80,IntPtr.Zero);if(h==Invalid){int error=Marshal.GetLastWin32Error();message="文件被占用或没有替换权限（错误码 "+error+"）：\r\n"+file+"\r\n安装未覆盖文件。";return 2;}CloseHandle(h);}
            return 0;
        } finally {RmEndSession(session);}
    }
    static int Main(string[] args) {
        if(args.Length>0&&args[0]=="apply-update") return OnlineUpdate.Run(args);
        bool verify=args.Length==4&&args[3]=="verify";
        if(args.Length!=3&&!verify)return 3;string message="";int result;
        try{result=Check(args[0],args[1],verify,out message);}catch(Exception e){message="无法安全完成安装前检查："+e.Message;result=3;}
        try{File.WriteAllText(args[2],message,new UTF8Encoding(false));}catch{return 3;}
        return result;
    }
}
