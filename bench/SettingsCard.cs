using System;
using System.Diagnostics;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

internal static class SettingsCard {
    [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string className,string title);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr hwnd,uint message,IntPtr w,IntPtr l);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd,out int pid);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd,out Rectangle rect);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr hwnd,IntPtr after,int x,int y,int width,int height,uint flags);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x,int y);
    [DllImport("user32.dll")] static extern void mouse_event(int flags,int x,int y,int data,int extra);
    delegate bool WindowCallback(IntPtr hwnd,IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(WindowCallback callback,IntPtr data);

    static Form form;
    static IntPtr host, panel;
    static Rectangle area;

    static void Wait(int ms){
        var clock=Stopwatch.StartNew();
        do{Application.DoEvents();Thread.Sleep(2);}while(clock.ElapsedMilliseconds<ms);
    }
    static void Locate(){
        int pid;
        GetWindowThreadProcessId(host,out pid);
        panel=IntPtr.Zero;
        EnumWindows(delegate(IntPtr hwnd,IntPtr data){
            int owner;
            GetWindowThreadProcessId(hwnd,out owner);
            if(owner!=pid||!IsWindowVisible(hwnd))return true;
            Rectangle rect;
            GetWindowRect(hwnd,out rect);
            rect.Width-=rect.X;rect.Height-=rect.Y;
            if(rect.Width<270||rect.Height<160||rect.Width>1200)return true;
            panel=hwnd;area=rect;
            return false;
        },IntPtr.Zero);
        if(panel==IntPtr.Zero||GetForegroundWindow()!=form.Handle)throw new Exception("Test panel unavailable or focus changed");
    }
    static void Shot(string name){
        Locate();
        using(var bitmap=new Bitmap(area.Width,area.Height)){
            using(var g=Graphics.FromImage(bitmap))g.CopyFromScreen(area.Location,Point.Empty,area.Size);
            bitmap.Save("work/settings-121-"+name+".png");
        }
    }
    static void MoveByMouse(int x,int y,int dx,int dy){
        var screen=Screen.PrimaryScreen.Bounds;
        SetCursorPos(x,y);
        Wait(80);
        mouse_event(2,0,0,0,0);Wait(70);
        for(int i=1;i<=15;i++){
            mouse_event(0x8001,(x+dx*i/15)*65536/screen.Width,(y+dy*i/15)*65536/screen.Height,0,0);
            Wait(28);
        }
        mouse_event(4,0,0,0,0);Wait(300);
    }
    static void Click(int x,int y){
        SetCursorPos(x,y);Wait(70);mouse_event(2,0,0,0,0);Wait(35);mouse_event(4,0,0,0,0);Wait(300);
    }
    static void Open(){
        PostMessage(host,0x8007,IntPtr.Zero,IntPtr.Zero);
        Wait(500);Locate();
    }
    [STAThread] static void Main(string[] args){
        SetProcessDPIAware();
        var original=Cursor.Position;
        host=FindWindow("ORIX.Preview.11","ORIX Ready");
        if(host==IntPtr.Zero)throw new Exception("Run ORIX with --preview first");
        form=new Form{FormBorderStyle=FormBorderStyle.None,BackColor=Color.FromArgb(224,231,241),
            StartPosition=FormStartPosition.Manual,Bounds=new Rectangle(90,70,1710,1260)};
        form.Show();form.Activate();Wait(300);
        try{
            SetCursorPos(500,340);Wait(70);Open();Shot("before");
            var start=area;
            MoveByMouse(area.X+150,area.Y+33,155,103);Shot("moved");
            if(area.X-start.X<120||area.Y-start.Y<75)throw new Exception("Title drag failed");
            var moved=area;
            Click(area.Right-43,area.Top+32);
            SetCursorPos(430,280);Open();
            if(area.Location!=moved.Location)throw new Exception("Position was lost on reopen");
            Click(area.Right-90,area.Top+477);Wait(6500);Shot("update");
            SetWindowPos(panel,IntPtr.Zero,0,0,area.Width,329,0x16);
            Wait(400);Shot("short");
            SetCursorPos(area.X+200,area.Y+180);Wait(60);
            for(int i=0;i<12;i++){mouse_event(0x800,0,0,-120,0);Wait(40);}
            Shot("wheel");
            for(int i=0;i<12;i++){mouse_event(0x800,0,0,120,0);Wait(40);}
            MoveByMouse(area.Right-31,area.Top+120,0,160);Shot("scrollbar");
            Console.WriteLine("Title drag and position restore passed; wheel, scrollbar and updater screenshots captured.");
        }finally{
            SetCursorPos(original.X,original.Y);form.Close();PostMessage(host,16,IntPtr.Zero,IntPtr.Zero);
        }
    }
}
