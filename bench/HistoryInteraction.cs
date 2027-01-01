using System;
using System.Diagnostics;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

class HistoryInteraction {
    [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string cls,string title);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h,uint msg,IntPtr w,IntPtr l);
    [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr h,out int pid);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h,out Rectangle r);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x,int y);
    [DllImport("user32.dll")] static extern void keybd_event(byte key,byte scan,uint flags,UIntPtr data);
    [DllImport("user32.dll")] static extern void mouse_event(int flags,int x,int y,int data,int extra);
    delegate bool EnumCb(IntPtr h,IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumCb cb,IntPtr l);

    class ObservedTextBox : TextBox {
        public int PasteCount;
        protected override void WndProc(ref Message m) {
            // Test only the delivery of Ctrl+V to the original editor. The
            // private clipboard round-trip separately verifies actual formats.
            if (m.Msg == 0x302) { PasteCount++; return; }
            base.WndProc(ref m);
        }
    }

    static IntPtr host, panel;
    static Rectangle area;
    static int pid;
    static Form form;
    static ObservedTextBox box;

    static void Wait(int ms) {
        var clock=Stopwatch.StartNew();
        do { Application.DoEvents();Thread.Sleep(2); } while (clock.ElapsedMilliseconds<ms);
    }
    static bool Find() {
        panel=IntPtr.Zero;
        EnumWindows(delegate(IntPtr h,IntPtr dummy) {
            int p;GetWindowThreadProcessId(h,out p);
            if(p!=pid||!IsWindowVisible(h))return true;
            Rectangle r;GetWindowRect(h,out r);r.Width-=r.X;r.Height-=r.Y;
            if(r.Width>=250&&r.Height>=300&&r.Width<1000&&r.Height<1300){panel=h;area=r;return false;}
            return true;
        },IntPtr.Zero);
        return panel!=IntPtr.Zero;
    }
    static void Shot(string name) {
        if (!Find())throw new Exception("ORIX panel missing");
        using(var bitmap=new Bitmap(area.Width,area.Height)){
            using(var graphics=Graphics.FromImage(bitmap))graphics.CopyFromScreen(area.Location,Point.Empty,area.Size);
            bitmap.Save("work/orix14-"+name+".png");
        }
    }
    static void Open() {
        if(GetForegroundWindow()!=form.Handle||!box.Focused)throw new Exception("Fixture is unfocused");
        PostMessage(host,0x800c,form.Handle,IntPtr.Zero);Wait(500);
        if(!Find())throw new Exception("Panel did not open");
    }
    static void Key(byte code,bool up) {keybd_event(code,0,up?2u:0u,UIntPtr.Zero);}
    static void Press(byte code) {Key(code,false);Wait(28);Key(code,true);Wait(55);}
    static void Chord(byte modifier,byte key) {Key(modifier,false);Wait(24);Press(key);Key(modifier,true);Wait(80);}
    static void Click(int x,int y) {
        SetCursorPos(x,y);Wait(60);mouse_event(2,0,0,0,0);Wait(36);mouse_event(4,0,0,0,0);Wait(320);
    }
    static void RequirePaste(int expected) {
        var clock=Stopwatch.StartNew();
        do{Wait(16);}while(box.PasteCount<expected&&clock.ElapsedMilliseconds<3000);
        if(box.PasteCount!=expected||GetForegroundWindow()!=form.Handle||!box.Focused)
            throw new Exception("Paste/focus test failed show="+Find()+" pastes="+box.PasteCount+" focused="+box.Focused);
    }

    [STAThread] static void Main() {
        try{Run();}catch(Exception ex){Console.Error.WriteLine(ex.Message);Environment.ExitCode=1;}
    }
    static void Run() {
        SetProcessDPIAware();
        var original=Cursor.Position;
        host=FindWindow("ORIX.Preview.11","ORIX Ready");
        if(host==IntPtr.Zero)throw new Exception("Start --preview --samples --interaction-test first");
        GetWindowThreadProcessId(host,out pid);
        form=new Form{FormBorderStyle=FormBorderStyle.None,BackColor=Color.FromArgb(223,235,247),
            StartPosition=FormStartPosition.Manual,Bounds=new Rectangle(80,70,1700,1200)};
        box=new ObservedTextBox{Location=new Point(495,260),Width=410};
        form.Controls.Add(box);form.Show();form.Activate();box.Focus();Wait(200);
        try{
            SetCursorPos(650,390);
            Open();
            Press(40);Press(40);Shot("selection");
            Press(13);RequirePaste(1);
            Open();
            Chord(17,70);Wait(450);
            if(GetForegroundWindow()!=panel)throw new Exception("Ctrl+F did not focus search");
            foreach(char key in "NEEDLE")Press((byte)key);
            Press(13); // Commit the active IME composition on the test desktop.
            Wait(850);Shot("search");
            Press(40);Shot("result");
            Chord(17,13);RequirePaste(2);
            Open();
            Click(area.Right-84,area.Top+36);Shot("pinned");
            Press(27);Wait(200);
            if(Find())throw new Exception("Escape did not close panel");
            PostMessage(host,0x8007,IntPtr.Zero,IntPtr.Zero);Wait(500);Shot("settings");
            Console.WriteLine("Arrow selection, focused search, Enter and Ctrl+Enter delivery, focus restoration, and Escape passed.");
        }finally{
            SetCursorPos(original.X,original.Y);
            form.Close();PostMessage(host,16,IntPtr.Zero,IntPtr.Zero);
        }
    }
}
