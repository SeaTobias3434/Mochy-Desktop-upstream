using System;
using System.Drawing;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows.Forms;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

sealed class MochyYouTube : Form {
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out Rectangle rect);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr h);
    bool left;
    readonly Panel bar=new Panel {Dock=DockStyle.Top};
    readonly IntPtr parent;
    readonly uint pid;
    readonly string video;
    readonly StreamWriter output = new StreamWriter(Console.OpenStandardOutput(),
        new System.Text.UTF8Encoding(false)) { AutoFlush=true };
    readonly System.Collections.Generic.Queue<string> pending = new System.Collections.Generic.Queue<string>();
    bool ready;
    readonly Timer timer = new Timer { Interval=200 };
    readonly WebView2 web = new WebView2 { Dock=DockStyle.Fill, DefaultBackgroundColor=Color.Black };
    readonly Label status = new Label { Dock=DockStyle.Fill, TextAlign=ContentAlignment.MiddleLeft, Text="  Mochy   /   YouTube     Cargando…" };
    static readonly string data = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"Mochy","YouTube");
    const string origin="https://com.mochy.desktop";
    protected override CreateParams CreateParams {
        get {
            var p=base.CreateParams;
            if(parent!=IntPtr.Zero) {
                p.Parent=parent;
                p.Style=(p.Style & ~unchecked((int)0x80000000))|0x40000000|0x02000000;
            }
            return p;
        }
    }
    void Log(string msg) {
        try { File.AppendAllText(Path.Combine(data,"player.log"), DateTime.UtcNow.ToString("s")+" "+msg+Environment.NewLine); } catch(IOException) {}
    }
    void Report(string msg) {
        status.Text="  YouTube   ·   "+msg;
        Log(msg);
    }
    bool Fit() {
        uint owner;
        Rectangle r;
        if(GetWindowThreadProcessId(parent,out owner)==0 || owner!=pid || !GetClientRect(parent,out r)
            || !IsWindowVisible(parent) || IsIconic(parent)) return false;
        double scale=Math.Max(1.0,GetDpiForWindow(parent)/96.0);
        int pad=(int)(12*scale), rail=(int)(76*scale), bottom=(int)(88*scale);
        int min=(int)Math.Ceiling(200*scale);
        bar.Height=(int)(36*scale);
        int maxW=r.Width-rail-2*pad, maxH=r.Height-bottom-bar.Height-(int)(44*scale);
        if(maxW<min || maxH<min)return false;
        int width=Math.Min(maxW,Math.Min((int)(480*scale),Math.Max((int)(360*scale),r.Width/3)));
        int height=bar.Height+Math.Min(maxH,Math.Max(min,width*9/16));
        var target=new Rectangle(left ? rail+pad : r.Width-width-pad,r.Height-bottom-height,width,height);
        if(Bounds!=target) Bounds=target;
        return true;
    }
    MochyYouTube(IntPtr h,uint process,string id) {
        parent=h; pid=process; video=id;
        TopLevel=false; FormBorderStyle=FormBorderStyle.None;
        ShowInTaskbar=false; Text="Mochy · YouTube";
        BackColor=Color.FromArgb(22,22,25); ForeColor=Color.White;
        Font=new Font("Segoe UI",10);
        AutoScaleMode=AutoScaleMode.None;
        status.AutoEllipsis=true;
        var back=new Button {Text="×",AccessibleName="Cerrar reproductor",Dock=DockStyle.Right,Width=42,FlatStyle=FlatStyle.Flat};
        var side=new Button {Text="←",AccessibleName="Cambiar de lado",Dock=DockStyle.Right,Width=42,FlatStyle=FlatStyle.Flat};
        back.FlatAppearance.BorderSize=side.FlatAppearance.BorderSize=0;
        side.Click+=(s,e)=>{left=!left;side.Text=left?"→":"←";Fit();};
        back.Click+=(s,e)=>Close();
        bar.Controls.Add(status); bar.Controls.Add(side); bar.Controls.Add(back);
        Controls.Add(web); Controls.Add(bar);
        timer.Tick+=(s,e)=>{ if(!Fit()) Close(); };
        FormClosed+=(s,e)=>{timer.Dispose();web.Dispose();output.Dispose();Application.ExitThread();};
        Shown+=(s,e)=>{WatchParent();StartPlayer();};
    }
    async void WatchParent() {
        try {
            using(var input=new StreamReader(Console.OpenStandardInput())) {
                while(!IsDisposed) {
                    string command=await System.Threading.Tasks.Task.Run(()=>input.ReadLine());
                    if(command==null || IsDisposed)break;
                    if(ready)web.CoreWebView2.PostWebMessageAsJson(command);
                    else pending.Enqueue(command);
                }
            }
        } catch(IOException) {}
        if(!IsDisposed)Close();
    }
    void Publish(string snapshot) {
        try { output.WriteLine(snapshot); } catch(IOException) { Close(); }
    }
    async void StartPlayer() {
        try {
            var env=await CoreWebView2Environment.CreateAsync(null,Path.Combine(data,"Profile"));
            await web.EnsureCoreWebView2Async(env);
            var c=web.CoreWebView2;
            c.Settings.AreDevToolsEnabled=false;
            c.Settings.AreDefaultContextMenusEnabled=false;
            c.NewWindowRequested+=(s,e)=>{e.Handled=true;};
            c.PermissionRequested+=(s,e)=>{
                e.SavesInProfile=false;
                Uri u;
                bool autoplay=e.PermissionKind==CoreWebView2PermissionKind.Autoplay
                    && Uri.TryCreate(e.Uri,UriKind.Absolute,out u)
                    && (u.GetLeftPart(UriPartial.Authority)==origin || u.GetLeftPart(UriPartial.Authority)=="https://www.youtube.com");
                e.State=autoplay ? CoreWebView2PermissionState.Allow : CoreWebView2PermissionState.Deny;
            };
            c.IsDocumentPlayingAudioChanged+=(s,e)=>{
                if(c.IsDocumentPlayingAudio && !c.IsMuted) Log("WebView2: audio activo");
            };
            foreach(string site in new[]{origin,"https://www.youtube.com"})
                await c.Profile.SetPermissionStateAsync(CoreWebView2PermissionKind.Autoplay,site,CoreWebView2PermissionState.Allow);
            c.NavigationStarting+=(s,e)=>{if(!e.Uri.StartsWith(origin+"/",StringComparison.Ordinal)) e.Cancel=true;};
            c.WebMessageReceived+=(s,e)=>{
                if(!e.Source.StartsWith(origin+"/",StringComparison.Ordinal))return;
                if(e.WebMessageAsJson.StartsWith("[",StringComparison.Ordinal)){
                    if(e.WebMessageAsJson.Length<256)Publish(e.WebMessageAsJson);
                    return;
                }
                string m=e.TryGetWebMessageAsString();
                if(m=="Listo") {
                    ready=true;
                    while(pending.Count>0)c.PostWebMessageAsJson(pending.Dequeue());
                }
                if(m.Length<90 && !m.Contains("\n"))Report(m);
            };
            c.SetVirtualHostNameToFolderMapping("com.mochy.desktop",AppDomain.CurrentDomain.BaseDirectory,CoreWebView2HostResourceAccessKind.Deny);
            c.Navigate(origin+"/YouTube.html#"+video);
        } catch(Exception e) {
            if(!IsDisposed) { Report("Error de WebView2 "+e.HResult); Publish("[-2,0,0,0,0]"); }
        }
    }
    [STAThread] static void Main(string[] args) {
        long h; uint pid;
        if(args.Length!=3 || !long.TryParse(args[0],out h) || !uint.TryParse(args[1],out pid)
            || !System.Text.RegularExpressions.Regex.IsMatch(args[2],@"\A[A-Za-z0-9_-]{11}\z")) return;
        if(Process.GetProcessById((int)pid).ProcessName!="Mochy")return;
        try {SetProcessDpiAwarenessContext(new IntPtr(-4));} catch(EntryPointNotFoundException){}
        Directory.CreateDirectory(data);
        Application.EnableVisualStyles();
        var panel=new MochyYouTube(new IntPtr(h),pid,args[2]);
        if(!panel.Fit())return;
        panel.Show();panel.timer.Start();Application.Run();
    }
}
