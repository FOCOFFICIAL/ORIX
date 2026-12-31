using System;
using System.IO;
using System.Linq;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;

class Resources{
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string cls,string name);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h,uint msg,IntPtr w,IntPtr l);
    [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr h,out int pid);
    static void Main(string[] args){
        if(FindWindow("ORIX.Preview.11",null)!=IntPtr.Zero)throw new Exception("Close earlier preview first");
        var sys=Process.GetProcessesByName("TextInputHost").First(p=>p.SessionId==Process.GetCurrentProcess().SessionId);
        var exe=sys.MainModule.FileName;
        var dir=Path.GetDirectoryName(exe);
        var components=sys.Modules.Cast<ProcessModule>().Where(m=>Path.GetDirectoryName(m.FileName).Equals(dir,StringComparison.OrdinalIgnoreCase)).Select(m=>new FileInfo(m.FileName)).ToArray();
        using(var output=File.CreateText("bench/v11/size.csv")){
            output.WriteLine("file,bytes");
            foreach(var component in components)output.WriteLine("{0},{1}",component.Name,component.Length);
            output.WriteLine("Loaded package modules total,{0}",components.Sum(c=>c.Length));
            output.WriteLine("System package total,{0}",Directory.EnumerateFiles(dir,"*",SearchOption.AllDirectories).Sum(p=>new FileInfo(p).Length));
            output.WriteLine("ORIX.exe,{0}",new FileInfo(args[0]).Length);
        }
        Console.WriteLine("round,preview_listener_ms,orix_ws,orix_private,system_host_ws,system_host_private");
        for(int i=0;i<10;i++){
            var info=new ProcessStartInfo(args[0],"--preview"){UseShellExecute=false,WindowStyle=ProcessWindowStyle.Hidden};
            var sw=Stopwatch.StartNew();
            using(var process=Process.Start(info)){
                IntPtr h;
                while((h=FindWindow("ORIX.Preview.11","ORIX Ready"))==IntPtr.Zero){
                    if(sw.ElapsedMilliseconds>15000||process.HasExited)throw new Exception("Startup failed");
                    Thread.SpinWait(500);
                }
                sw.Stop();
                int p;GetWindowThreadProcessId(h,out p);
                if(p!=process.Id)throw new Exception("Unexpected preview");
                Thread.Sleep(1000);
                process.Refresh();sys.Refresh();
                Console.WriteLine("{0},{1:F3},{2},{3},{4},{5}",i,sw.Elapsed.TotalMilliseconds,process.WorkingSet64,process.PrivateMemorySize64,sys.WorkingSet64,sys.PrivateMemorySize64);
                PostMessage(h,16,IntPtr.Zero,IntPtr.Zero);
                if(!process.WaitForExit(5000))throw new Exception("Exit failed");
                Thread.Sleep(180);
            }
        }
    }
}
