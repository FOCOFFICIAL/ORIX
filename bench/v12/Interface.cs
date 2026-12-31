using System;
using System.Drawing;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

class InterfaceCheck {
    [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string cls,string title);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h,uint msg,IntPtr w,IntPtr l);
    [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr h,out int pid);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h,out Rectangle r);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x,int y);
    [DllImport("user32.dll")] static extern void mouse_event(int flags,int x,int y,int data,int extra);
    [DllImport("user32.dll")] static extern void keybd_event(byte key,byte scan,uint flags,UIntPtr extra);
    delegate bool EnumCb(IntPtr h,IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumCb cb,IntPtr l);
    static IntPtr host;
    static Rectangle area;
    static int pid;
    static Form form;
    static void Wait(int ms){
        var watch=Stopwatch.StartNew();
        do{Application.DoEvents();Thread.Sleep(2);}while(watch.ElapsedMilliseconds<ms);
    }
    static bool Find(){
        bool found=false;
        EnumWindows(delegate(IntPtr h,IntPtr dummy){
            int p;GetWindowThreadProcessId(h,out p);
            if(p!=pid||!IsWindowVisible(h))return true;
            Rectangle r;GetWindowRect(h,out r);r.Width-=r.X;r.Height-=r.Y;
            if(r.Width>=250 && r.Height>=300 && r.Width<1200 && r.Height<1500){area=r;found=true;return false;}
            return true;
        },IntPtr.Zero);
        return found;
    }
    static void Shot(string name){
        if(!Find()||GetForegroundWindow()!=form.Handle)throw new Exception("test window or focus unavailable");
        using(var bmp=new Bitmap(area.Width,area.Height)){
            using(var g=Graphics.FromImage(bmp))g.CopyFromScreen(area.Location,Point.Empty,area.Size);
            bmp.Save("work/v12-"+name+".png");
        }
    }
    static void Click(double x,double y,bool right=false){
        if(!Find()||GetForegroundWindow()!=form.Handle)throw new Exception("unexpected focus");
        SetCursorPos(area.X+(int)(area.Width*x),area.Y+(int)(area.Height*y));
        Wait(60);mouse_event(right?8:2,0,0,0,0);Wait(30);mouse_event(right?16:4,0,0,0,0);Wait(230);
    }
    static void Settings(){PostMessage(host,0x8007,IntPtr.Zero,IntPtr.Zero);Wait(460);}
    static void Toggle(){PostMessage(host,0x8004,IntPtr.Zero,(IntPtr)0x202);Wait(450);}
    static void Scroll(int ticks){
        if(!Find())throw new Exception("clipboard missing");
        SetCursorPos(area.X+area.Width/2,area.Y+area.Height/3);
        for(int i=0;i<ticks;i++){mouse_event(0x800,0,0,-120,0);Wait(42);}
        Wait(300);
    }
    static void Key(byte code,uint flags){keybd_event(code,0,flags,UIntPtr.Zero);}
    [STAThread] static void Main(string[] args){
        SetProcessDPIAware();
        var orig=Cursor.Position;
        host=FindWindow("ORIX.Preview.11","ORIX Ready");
        if(host==IntPtr.Zero)throw new Exception("preview not running");
        GetWindowThreadProcessId(host,out pid);
        form=new Form{FormBorderStyle=FormBorderStyle.None,BackColor=Color.FromArgb(222,233,246),
            StartPosition=FormStartPosition.Manual,Bounds=new Rectangle(100,80,1900,1380)};
        form.Show();form.Activate();Wait(250);
        try{
            SetCursorPos(520,380);Wait(50);Settings();Shot("settings");
            Click(.88,.177); // switch Windows replacement off
            Click(.81,.282);  // start recording a shortcut
            Key(17,0);Key(18,0);Wait(40);Key(74,0);Key(74,2);Key(18,2);Key(17,2);Wait(300);
            Click(.88,.388);  // startup on in preview only
            Click(.704,.494);  // dark
            Click(.88,.706);  // paste switch in preview
            Click(.85,.843);  // update placeholder
            Shot("settings-dark");
            Click(.933,.063);
            SetCursorPos(530,425);Toggle();Shot("clipboard-dark");
            Scroll(55);Shot("scroll");
            Scroll(110);Shot("end");
            Console.WriteLine("Preview input and scroll completed at {0}x{1} with original focus",area.Width,area.Height);
            Toggle();Toggle();Shot("latest");
            Click(.25,.17,true);Shot("menu");
            Click(.19,.17);Shot("pinned");
            Click(.25,.17,true);Click(.54,.17);Shot("deleted");
            var origin=area;
            var screen=Screen.PrimaryScreen.Bounds;
            int x=area.X+100,y=area.Y+29;
            SetCursorPos(x,y);Wait(100);mouse_event(2,0,0,0,0);Wait(70);
            for(int i=1;i<=15;i++){
                mouse_event(0x8001,(x+i*8)*65536/screen.Width,(y+i*5)*65536/screen.Height,0,0);
                Wait(20);
            }
            mouse_event(4,0,0,0,0);Wait(300);Shot("moved");
            if(area.X-origin.X<90 || area.Y-origin.Y<50)throw new Exception("drag failed");
            var moved=area;
            Toggle();Toggle();
            if(!Find() || area!=moved)throw new Exception("reopen moved away from restored location");
            Console.WriteLine("Header drag and remembered location passed");
        }finally{
            SetCursorPos(orig.X,orig.Y);form.Close();PostMessage(host,16,IntPtr.Zero,IntPtr.Zero);
        }
    }
}
