using System;
using System.Drawing;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Windows.Forms;
using System.Threading;
using System.IO;
class Measure {
    [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern void keybd_event(byte vk,byte sc,int f,int extra);
    [DllImport("user32.dll")] static extern void mouse_event(int f,int x,int y,int data,int extra);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x,int y);
    [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr h,out int pid);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h,out Rectangle r);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr FindWindow(string cls,string name);
    delegate bool EnumCb(IntPtr h,IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumCb cb,IntPtr l);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h,int a,out int v,int n);
    [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr w);
    [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr h,IntPtr dc);
    [DllImport("gdi32.dll")] static extern int GetPixel(IntPtr dc,int x,int y);
    [DllImport("user32.dll")] static extern uint GetClipboardSequenceNumber();
    static Form f;
    static TextBox edit;
    static string token="ORIX bench 7481";
    static void Wait(int ms){var sw=Stopwatch.StartNew();do{Application.DoEvents();Thread.Sleep(1);}while(sw.ElapsedMilliseconds<ms);}
    static void Key(byte v){keybd_event(v,0,0,0);keybd_event(v,0,2,0);}
    [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
    static void Toggle(){keybd_event(91,91,1,0);keybd_event(86,47,0,0);keybd_event(86,47,2,0);keybd_event(91,91,3,0);}
    static void Click(int x,int y,bool right=false){SetCursorPos(x,y);Wait(50);mouse_event(right?8:2,0,0,0,0);Wait(20);mouse_event(right?16:4,0,0,0,0);}
    static Rectangle area;
    static int pid;
    static bool Find(){
        bool found=false;
        EnumWindows(delegate(IntPtr h,IntPtr dummy){
            int p,c=0;
            GetWindowThreadProcessId(h,out p);
            if(p!=pid||!IsWindowVisible(h))return true;
            Rectangle r;GetWindowRect(h,out r);DwmGetWindowAttribute(h,14,out c,4);
            r.Width-=r.X;r.Height-=r.Y;
            if(c==0&&r.Width>150&&r.Height>120&&r.Width<900&&r.Height<1100){
                area=r;found=true;return false;
            }
            return true;
        },IntPtr.Zero);return found;
    }
    static void Shot(string name){
        if(!Find())return;
        using(var bmp=new Bitmap(area.Width,area.Height)){
            using(var g=Graphics.FromImage(bmp))g.CopyFromScreen(area.Location,Point.Empty,area.Size);
            bmp.Save("work/"+name+".png");
        }
    }
    static void FocusForm(){
        f.Activate();SetForegroundWindow(f.Handle);edit.Focus();edit.Clear();SetCursorPos(580,390);Wait(180);
        if(GetForegroundWindow()!=f.Handle)throw new Exception("Focus unavailable");
    }
    [STAThread] static void Main(string[] args){try{Run(args);}catch(Exception e){Console.WriteLine(e.GetType().Name+" "+e.Message+" "+e.StackTrace);}}
    static void Run(string[] args){
        SetProcessDPIAware();
        if(Environment.GetEnvironmentVariable("ORIX_BENCH_ISOLATED")!="1" || (Clipboard.GetDataObject()!=null && Clipboard.GetText()!=token)){
            Console.WriteLine("Use an isolated desktop with an empty clipboard and set ORIX_BENCH_ISOLATED=1.");
            return;
        }
        bool system=args[0]=="system";
        int runs=int.Parse(args[1]);
        f=new Form{FormBorderStyle=FormBorderStyle.None,BackColor=Color.FromArgb(34,85,119),StartPosition=FormStartPosition.Manual,Bounds=new Rectangle(110,80,1850,1280)};
        edit=new TextBox{Location=new Point(500,320),Width=550,Font=new Font("Segoe UI",16)};
        f.Controls.Add(edit);f.Show();FocusForm();
        var old=Clipboard.GetDataObject();
        var orig=new DataObject();
        if(old!=null)foreach(var format in old.GetFormats(false)){
            try{
                var val=old.GetData(format,false);
                if(val is Image)val=new Bitmap((Image)val);
                else if(val is MemoryStream)val=new MemoryStream(((MemoryStream)val).ToArray());
                else if(!(val is string || val is string[] || val is byte[]))continue;
                orig.SetData(format,false,val);
            }catch{}
        }
        try{
            if(Clipboard.GetText()!=token)Clipboard.SetText(token);Wait(500);
            if(!system && args.Length>2 && args[2]=="media"){
                Clipboard.SetFileDropList(new System.Collections.Specialized.StringCollection{Path.GetFullPath("work/ORIX demo.mp4")});Wait(500);
                Clipboard.SetImage(new Bitmap("assets/orix.png"));Wait(500);
                Clipboard.SetText("剪贴板历史记录 · ORIX\r\n图片、视频和文本");Wait(600);
            }
            pid=Process.GetProcessesByName(system?"TextInputHost":"orix")[0].Id;
            Console.WriteLine("run,visible_ms,click_ms,success");
            for(int i=0;i<Math.Max(1,runs);i++){
                FocusForm();
                var dc=GetDC(IntPtr.Zero);
                var sw=Stopwatch.StartNew();Toggle();
                double visible=-1;
                while(sw.ElapsedMilliseconds<2200){
                    Application.DoEvents();
                    {
                        int px=GetPixel(dc,735,570);
                        if(px>=0 && px!=0x775522){visible=sw.Elapsed.TotalMilliseconds;break;}
                    }
                    Thread.SpinWait(500);
                }
                ReleaseDC(IntPtr.Zero,dc);
                Wait(500);
                var shown=system?visible>=0:Find();

                if(runs==0){
                    EnumWindows(delegate(IntPtr h,IntPtr l){
                        int p,c;GetWindowThreadProcessId(h,out p);
                        if(IsWindowVisible(h)||p==pid){
                           Rectangle r;GetWindowRect(h,out r);DwmGetWindowAttribute(h,14,out c,4);
                           if(p==pid)Console.WriteLine(Process.GetProcessById(p).ProcessName+" "+p+" "+r+" cloak="+c+" vis="+IsWindowVisible(h));
                        }
                        return true;
                    },IntPtr.Zero);
                    Console.WriteLine("visible="+visible+" rect="+area+" shown="+shown+" focus="+(GetForegroundWindow()==f.Handle));
                    if(!system&&shown){
                        Shot("panel");
                        Click(area.X+111,area.Y+130,true);Wait(230);Shot("menu");
                        if(args.Length>2&&args[2]=="pin"){Click(area.X+90,area.Y+134);Wait(500);Shot("pinned");}
                        if(args.Length>2&&args[2]=="delete"){Click(area.X+230,area.Y+134);Wait(500);Shot("deleted");}
                        Click(650,423);Wait(200);Console.WriteLine("input remains="+Find());
                        Click(435,235);Wait(150);Console.WriteLine("outside hidden="+!Find());
                    }
                    Key(27);Wait(320);break;
                }
                double click=-1;
                if(shown){
                    int x=735,y=system?int.Parse(args[2]):570;
                    SetCursorPos(x,y);Wait(90);
                    sw.Restart();mouse_event(2,0,0,0,0);mouse_event(4,0,0,0,0);
                    while(sw.ElapsedMilliseconds<1500){
                        Application.DoEvents();
                        if(edit.TextLength>0){click=sw.Elapsed.TotalMilliseconds;break;}
                    }
                }
                Console.WriteLine("{0},{1:F3},{2:F3},{3}",i,visible,click,edit.Text==token);
                if(edit.Text!=token){Console.Error.WriteLine("failure "+i+" focus="+(GetForegroundWindow()==f.Handle)+" visible="+Find()+" location="+area+" pointer="+Cursor.Position+" data="+(Clipboard.GetText()==token));Key(27);Wait(300);}
                Wait(350);
            }
        }catch(Exception e){Console.WriteLine(e.Message+" "+e.StackTrace);}finally{
            Wait(250);
            if(Clipboard.GetText()==token||Clipboard.GetText().StartsWith("剪贴板历史记录 · ORIX")){
                if(orig.GetData(DataFormats.UnicodeText) as string==token && Clipboard.GetText()==token){}else if(orig.GetFormats(false).Length>0)Clipboard.SetDataObject(orig,true,10,50);else Clipboard.Clear();
            }
            f.Close();
        }
    }
}
