using System;
using System.Diagnostics;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

class PanelTiming {
    [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string cls,string title);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h,uint message,IntPtr w,IntPtr l);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x,int y);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out int pid);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h,out Rectangle rect);
    [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr hwnd);
    [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr hwnd,IntPtr dc);
    [DllImport("gdi32.dll")] static extern int GetPixel(IntPtr dc,int x,int y);
    delegate bool EnumCb(IntPtr h,IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumCb cb,IntPtr l);

    static IntPtr Visible(int pid) {
        IntPtr found=IntPtr.Zero;
        EnumWindows(delegate(IntPtr hwnd,IntPtr data){
            int owner;GetWindowThreadProcessId(hwnd,out owner);
            if(owner!=pid||!IsWindowVisible(hwnd))return true;
            Rectangle r;
            GetWindowRect(hwnd,out r);
            if(r.Width-r.X>=250 && r.Height-r.Y>=300){found=hwnd;return false;}
            return true;
        },IntPtr.Zero);
        return found;
    }
    static void Wait(int ms) {
        var sw=Stopwatch.StartNew();
        do{Application.DoEvents();Thread.Sleep(1);}while(sw.ElapsedMilliseconds<ms);
    }
    static void Toggle(IntPtr host) {PostMessage(host,0x8004,IntPtr.Zero,(IntPtr)0x202);}
    static double Reveal(IntPtr host,int pid) {
        var dc=GetDC(IntPtr.Zero);
        try{
            var watch=Stopwatch.StartNew();
            Toggle(host);
            while(watch.ElapsedMilliseconds<2000){
                var hwnd=Visible(pid);
                if(hwnd!=IntPtr.Zero){
                    Rectangle r;GetWindowRect(hwnd,out r);
                    int sample=GetPixel(dc,r.X+44,r.Y+100);
                    if(sample>=0 && sample!=0x775522)return watch.Elapsed.TotalMilliseconds;
                }
                Thread.Sleep(1);
            }
            throw new Exception("Panel timing timeout");
        }finally{ReleaseDC(IntPtr.Zero,dc);}
    }
    [STAThread] static void Main(string[] args) {
        SetProcessDPIAware();
        var original=Cursor.Position;
        var f=new Form{FormBorderStyle=FormBorderStyle.None,BackColor=Color.FromArgb(34,85,119),
            StartPosition=FormStartPosition.Manual,Bounds=new Rectangle(100,70,1750,1250)};
        f.Show();f.Activate();Wait(200);
        if(GetForegroundWindow()!=f.Handle)throw new Exception("Test fixture focus unavailable");
        try{
            Console.WriteLine("sample,startup_ms,working_bytes,private_bytes,first_panel_ms,warm_panel_ms");
            for(int i=0;i<int.Parse(args[1]);i++){
                SetCursorPos(625,380);Wait(30);
                var sw=Stopwatch.StartNew();
                var info=new ProcessStartInfo(args[0],"--preview"){UseShellExecute=false,WindowStyle=ProcessWindowStyle.Hidden};
                using(var p=Process.Start(info)){
                    IntPtr host;
                    while((host=FindWindow("ORIX.Preview.11","ORIX Ready"))==IntPtr.Zero){
                        if(sw.ElapsedMilliseconds>=12000||p.HasExited)throw new Exception("Startup failed");
                        Thread.Sleep(1);
                    }
                    double start=sw.Elapsed.TotalMilliseconds;
                    Wait(1000);p.Refresh();
                    long working=p.WorkingSet64,priv=p.PrivateMemorySize64;
                    double first=Reveal(host,p.Id);
                    Wait(130);Toggle(host);Wait(190);
                    double warm=Reveal(host,p.Id);
                    Wait(140);PostMessage(host,16,IntPtr.Zero,IntPtr.Zero);
                    if(!p.WaitForExit(5000))throw new Exception("Preview exit failed");
                    Console.WriteLine("{0},{1:F3},{2},{3},{4:F3},{5:F3}",i,start,working,priv,first,warm);
                    Wait(140);
                }
            }
        }finally{SetCursorPos(original.X,original.Y);f.Close();}
    }
}
