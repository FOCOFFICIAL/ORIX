using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;
class Startup{
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string cls,string name);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h,uint msg,IntPtr w,IntPtr l);
    static void Main(string[] args){
        if(FindWindow("ORIX.Listener.1",null)!=IntPtr.Zero)throw new Exception("Close ORIX first");
        Console.WriteLine("run,process_to_listener_ms,idle_working_set_bytes,private_bytes");
        for(int i=0;i<10;i++){
            var info=new ProcessStartInfo(args[0]){UseShellExecute=false,WindowStyle=ProcessWindowStyle.Hidden};
            var sw=Stopwatch.StartNew();
            var process=Process.Start(info);
            IntPtr h;
            while((h=FindWindow("ORIX.Listener.1","ORIX Ready"))==IntPtr.Zero){
                if(sw.ElapsedMilliseconds>10000||process.HasExited)throw new Exception("Startup failed");
                Thread.SpinWait(500);
            }
            sw.Stop();Thread.Sleep(1000);process.Refresh();
            Console.WriteLine("{0},{1:F3},{2},{3}",i,sw.Elapsed.TotalMilliseconds,process.WorkingSet64,process.PrivateMemorySize64);
            PostMessage(h,16,IntPtr.Zero,IntPtr.Zero);
            if(!process.WaitForExit(4000))throw new Exception("Exit failed");
            Thread.Sleep(150);
        }
    }
}
