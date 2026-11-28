using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
namespace LabOS;

// PostgreSQL's Windows CRT still interprets some paths through the ANSI code page.
// Prefer an existing NTFS short name. On volumes with 8.3 disabled, use a temporary,
// per-logon DOS alias; neither moves data nor changes physical partitions.
internal sealed class NativePath : IDisposable {
    public readonly string Path;
    readonly string? device,target;
    public NativePath(string original,bool forceAlias=false) {
        if(!forceAlias && original.All(c=>c<=127)) {Path=original;return;}
        var shortName=new StringBuilder(32768);
        if(!forceAlias && GetShortPathName(original,shortName,(uint)shortName.Capacity)>0 && shortName.ToString().All(c=>c<=127)) {Path=shortName.ToString();return;}
        target=@"\??\"+original;
        // Both editions choose from the same per-user drive namespace.
        using var allocation = new Mutex(false, @"Local\LabOS-Postgres-DosAlias");
        try {
            if (!allocation.WaitOne(TimeSpan.FromSeconds(10))) throw new InvalidOperationException("等待分配 PostgreSQL 临时盘符超时，请重试。");
        } catch (AbandonedMutexException) { /* The current thread now owns the mutex. */ }
        try {
            for(char letter='D';letter<='Z';letter++) {
                string candidate=letter+":";
                var existing=new StringBuilder(32768);
                if(QueryDosDevice(candidate,existing,existing.Capacity)!=0) continue;
                if(!DefineDosDevice(0x1|0x8,candidate,target)) throw new Win32Exception();
                device=candidate;Path=candidate+@"\";return;
            }
        } finally {
            allocation.ReleaseMutex();
        }
        throw new InvalidOperationException("中文路径所在磁盘未启用 NTFS 短文件名，且无空闲临时盘符。请改用英文目录或释放一个临时盘符。");
    }
    public void Dispose() { if(device!=null) DefineDosDevice(0x1|0x2|0x4|0x8,device,target); }
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern uint GetShortPathName(string path,StringBuilder shortPath,uint length);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern int QueryDosDevice(string name,StringBuilder target,int length);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern bool DefineDosDevice(uint flags,string name,string? target);
}
