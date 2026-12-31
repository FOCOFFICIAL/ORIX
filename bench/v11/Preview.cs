using System;
using System.Diagnostics;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;
class Preview{
    [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string cls,string title);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h,uint msg,IntPtr w,IntPtr l);
    [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr h,out int pid);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h,out Rectangle r);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x,int y);
    [DllImport("user32.dll")] static extern void mouse_event(int f,int x,int y,int data,int extra);
    delegate bool EnumCb(IntPtr h,IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumCb cb,IntPtr l);
    static IntPtr host;
    static Rectangle area;
    static int pid;
    static Form form;
    static void Wait(int ms){var s=Stopwatch.StartNew();do{Application.DoEvents();Thread.Sleep(2);}while(s.ElapsedMilliseconds<ms);}
    static bool Find(){
        bool found=false;
        EnumWindows(delegate(IntPtr h,IntPtr dummy){
            int p;GetWindowThreadProcessId(h,out p);
            if(p!=pid || !IsWindowVisible(h))return true;
            Rectangle r;GetWindowRect(h,out r);r.Width-=r.X;r.Height-=r.Y;
            if(r.Width>120&&r.Height>100&&r.Width<1000&&r.Height<1500){area=r;found=true;return false;}
            return true;
        },IntPtr.Zero);
        return found;
    }
    static void Shot(string name){
        if(!Find() || GetForegroundWindow()!=form.Handle)throw new Exception("test window unavailable");
        using(var bmp=new Bitmap(area.Width,area.Height)){
            using(var g=Graphics.FromImage(bmp))g.CopyFromScreen(area.Location,Point.Empty,area.Size);
            bmp.Save("work/v11-"+name+".png");
        }
    }
    static void Toggle(){PostMessage(host,0x8004,IntPtr.Zero,(IntPtr)0x202);Wait(450);}
    static void Click(int x,int y,bool right=false){
        if(!Find()||GetForegroundWindow()!=form.Handle)throw new Exception("unexpected focus");
        SetCursorPos(area.X+x,area.Y+y);Wait(60);mouse_event(right?8:2,0,0,0,0);Wait(35);mouse_event(right?16:4,0,0,0,0);Wait(320);
    }
    [STAThread] static void Main(string[] args){
        SetProcessDPIAware();
        var orig=Cursor.Position;
        form=new Form{FormBorderStyle=FormBorderStyle.None,BackColor=Color.FromArgb(222,233,246),StartPosition=FormStartPosition.Manual,Bounds=new Rectangle(100,80,1900,1380)};
        form.Show();form.Activate();Wait(250);
        host=FindWindow("ORIX.Preview.11","ORIX Ready");
        if(host==IntPtr.Zero)throw new Exception("preview not running");
        GetWindowThreadProcessId(host,out pid);
        try{
            SetCursorPos(620,380);Wait(50);Toggle();Shot("panel");
            Console.WriteLine("panel={0}, ratio={1:F5}",area,(double)area.Width/area.Height);
            var start=area;
            int x=area.X+120,y=area.Y+35;
            SetCursorPos(x,y);Wait(120);mouse_event(2,0,0,0,0);Wait(130);
            for(int i=1;i<=20;i++){var bounds=Screen.PrimaryScreen.Bounds;mouse_event(0x8001,(x+i*11)*65536/bounds.Width,(y+i*5)*65536/bounds.Height,0,0);Wait(16);}
            mouse_event(4,0,0,0,0);Wait(250);Shot("moved");
            Console.WriteLine("move dx={0} dy={1}, input focus retained={2}",area.X-start.X,area.Y-start.Y,GetForegroundWindow()==form.Handle);
            var moved=area;
            Toggle();SetCursorPos(450,310);Toggle();Shot("reopen");
            Console.WriteLine("reopened at moved location={0}",area==moved);
            Click(area.Width-34,area.Height-39);Shot("older");
            Click(34,area.Height-39);Shot("newer");
            Click(110,130,true);Shot("menu");
            Click(84,120);Shot("pin");
            Click(110,130,true);Click(233,120);Shot("deleted");
            SetCursorPos(300,240);Wait(50);mouse_event(2,0,0,0,0);mouse_event(4,0,0,0,0);Wait(250);
            Console.WriteLine("outside closed={0}",!Find());
        }finally{
            SetCursorPos(orig.X,orig.Y);
            form.Close();PostMessage(host,16,IntPtr.Zero,IntPtr.Zero);
        }
    }
}
