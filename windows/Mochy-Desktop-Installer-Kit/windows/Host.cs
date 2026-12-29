using System;
using System.IO;
using System.Drawing;
using System.Windows.Forms;
using System.Diagnostics;
using System.Threading;
using System.Threading.Tasks;
using System.Runtime.InteropServices;
using System.Web.Script.Serialization;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

partial class Host:Form {
    const string Page="https://mochy.invalid/index.html?mode=host";
    WebView2 web=new WebView2();
    JavaScriptSerializer json=new JavaScriptSerializer {MaxJsonLength=16384};
#if !REMOVE
    Engine engine;
    readonly Task<string> graphicsProbe=Task.Run(()=>Engine.ProbeGraphics());
#endif
    double initialZoom;
    bool busy;
    IntPtr bigIcon,smallIcon;
    [DllImport("user32.dll")]static extern bool ReleaseCapture();
    [DllImport("user32.dll")]static extern IntPtr SendMessage(IntPtr hwnd,int msg,int w,int l);
    [DllImport("user32.dll")]static extern IntPtr SendMessage(IntPtr hwnd,int msg,IntPtr w,IntPtr l);
    [DllImport("user32.dll")]static extern bool SetProcessDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll",SetLastError=true)]static extern IntPtr LoadImage(IntPtr hInst,IntPtr name,uint type,int cx,int cy,uint fuLoad);
    [DllImport("user32.dll")]static extern bool DestroyIcon(IntPtr hIcon);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode)]static extern IntPtr GetModuleHandle(string moduleName);
    [DllImport("dwmapi.dll")]static extern int DwmSetWindowAttribute(IntPtr hwnd,int attr,ref int value,int size);
    [STAThread] static int Main(){
        try{SetProcessDpiAwarenessContext(new IntPtr(-4));}catch{}
        using(var mutex=new Mutex(false,@"Local\MochyDesktopInstaller"+Build.TestId)){
            if(!mutex.WaitOne(0))return 1;
            Application.EnableVisualStyles();
            Application.Run(new Host());
            return Environment.ExitCode;
        }
    }
    Host(){
        Text="Mochy Desktop";Icon=Icon.ExtractAssociatedIcon(Application.ExecutablePath);
        FormBorderStyle=FormBorderStyle.None;StartPosition=FormStartPosition.Manual;
        var area=Screen.FromPoint(Cursor.Position).WorkingArea;
        Location=area.Location;
        float scale;using(var g=CreateGraphics())scale=g.DpiX/96;
        initialZoom=Math.Min(1.0,Math.Min(area.Width/(992.0*scale),area.Height/(612.0*scale)));
        scale*=(float)initialZoom;
        ClientSize=new Size(Math.Min(area.Width,(int)(960*scale)),Math.Min(area.Height,(int)(580*scale)));
        Location=new Point(area.Left+(area.Width-Width)/2,area.Top+(area.Height-Height)/2);
        BackColor=Color.FromArgb(16,16,18);web.DefaultBackgroundColor=BackColor;
        web.Dock=DockStyle.Fill;Controls.Add(web);
        FormClosing+=(s,e)=>{if(busy){e.Cancel=true;if(!engine.Commit)engine.Cancel=true;}};
        Shown+=Init;
    }
    protected override CreateParams CreateParams {
        get {
            var cp=base.CreateParams;
            // Allow taskbar click-to-minimize on a borderless window without restoring a native caption bar.
            cp.Style|=0x00020000;
            return cp;
        }
    }
    protected override void OnHandleCreated(EventArgs e){
        base.OnHandleCreated(e);
        // Borderless WinForms windows skip WM_SETICON, so apply the embedded Win32 icon directly for the taskbar.
        IntPtr mod=GetModuleHandle(null);
        bigIcon=LoadImage(mod,(IntPtr)32512,1,48,48,0);
        smallIcon=LoadImage(mod,(IntPtr)32512,1,16,16,0);
        IntPtr fallback=Icon!=null?Icon.Handle:IntPtr.Zero;
        IntPtr big=bigIcon!=IntPtr.Zero?bigIcon:fallback;
        IntPtr small=smallIcon!=IntPtr.Zero?smallIcon:fallback;
        if(big!=IntPtr.Zero)SendMessage(Handle,0x0080,(IntPtr)1,big);
        if(small!=IntPtr.Zero)SendMessage(Handle,0x0080,(IntPtr)0,small);
        // Request Windows 11 native rounded corners and drop shadow; ignored safely on older Windows builds.
        try{
            int round=2;
            DwmSetWindowAttribute(Handle,33,ref round,sizeof(int));
        }catch{}
    }
    protected override void OnFormClosed(FormClosedEventArgs e){
        if(bigIcon!=IntPtr.Zero){DestroyIcon(bigIcon);bigIcon=IntPtr.Zero;}
        if(smallIcon!=IntPtr.Zero){DestroyIcon(smallIcon);smallIcon=IntPtr.Zero;}
        base.OnFormClosed(e);
    }
    async void Init(object sender,EventArgs args){
        try{
            var root=AppDomain.CurrentDomain.BaseDirectory;
            var env=await CoreWebView2Environment.CreateAsync(null,Path.Combine(root,"cache"));
            await web.EnsureCoreWebView2Async(env);
            web.ZoomFactor=initialZoom;
            var w=web.CoreWebView2;
            w.Settings.AreDevToolsEnabled=false;w.Settings.AreDefaultContextMenusEnabled=false;
            w.Settings.AreBrowserAcceleratorKeysEnabled=false;w.Settings.IsZoomControlEnabled=false;
            w.Settings.AreHostObjectsAllowed=false;
            w.SetVirtualHostNameToFolderMapping("mochy.invalid",Path.Combine(root,"web"),CoreWebView2HostResourceAccessKind.Deny);
            w.NavigationStarting+=(s,e)=>{e.Cancel=e.Uri!=Page;};
            w.NewWindowRequested+=(s,e)=>e.Handled=true;
            w.PermissionRequested+=(s,e)=>e.State=CoreWebView2PermissionState.Deny;
            w.WebMessageReceived+=Message;
            w.ProcessFailed+=(s,e)=>{if(e.ProcessFailedKind==CoreWebView2ProcessFailedKind.BrowserProcessExited){Environment.ExitCode=2;Close();}};
#if TEST
            w.NavigationCompleted+=Smoke;
#endif
            w.Navigate(Page);
        }catch(Exception ex){
#if TEST
            File.WriteAllText("error.txt",ex.ToString());
#else
            MessageBox.Show("Mochy Desktop requires Microsoft Edge WebView2 Runtime.\nhttps://developer.microsoft.com/microsoft-edge/webview2/","Mochy Desktop");
#endif
            Environment.ExitCode=2;Close();
        }
    }
    void Send(object msg){web.CoreWebView2.PostWebMessageAsJson(json.Serialize(msg));}
#if !REMOVE
    async void Message(object sender,CoreWebView2WebMessageReceivedEventArgs args){
        if(args.Source!=Page)return;
        int id=0;
        try{
            dynamic req=json.DeserializeObject(args.WebMessageAsJson);
            id=(int)req["id"];string method=req["method"];
            var data=req["data"];object result=null;
            switch(method){
                case "defaults":
                    var completed=await Task.WhenAny(graphicsProbe,Task.Delay(8000));
                    if(IsDisposed)return;
                    string existingDir=Product.Location();
                    string existingApp=existingDir==null?null:Path.Combine(existingDir,"Mochy.exe");
                    result=new {
                        version=Build.Version,
                        recommendation=completed==graphicsProbe?graphicsProbe.Result:null,
                        installDir=existingDir??Product.Root,
                        desktopShortcut=existingDir==null||File.Exists(Product.Desktop),
                        launchOnStartup=Product.HasStartup(existingApp)
                    };break;
                case "install":
                    if(busy||(engine!=null&&engine.Target!=null))throw new InvalidOperationException();
                    string op=data["operationId"],dir=data["installDir"],locale=data["locale"];
                    bool desktop=data["desktopShortcut"];
                    string graphics=data["graphics"];
                    bool startup=data.ContainsKey("launchOnStartup")&&(bool)data["launchOnStartup"];
                    if(op.Length>80)throw new InvalidDataException();
                    engine=new Engine{Operation=op};
                    engine.Progress=(phase,percent,cancellable)=>BeginInvoke(new Action(()=>Send(new {progress=new {operationId=op,phase,percent,cancellable}})));
                    busy=true;
                    try{
                        var completion=new TaskCompletionSource<object>();
                        var worker=new Thread(()=>completion.SetResult(engine.Install(dir,locale,desktop,startup,graphics)));
                        worker.SetApartmentState(ApartmentState.STA);worker.Start();
                        result=await completion.Task;
                    }finally{busy=false;}
                    break;
                case "cancel":if(busy&&engine.Operation==data["operationId"]&&!engine.Commit)engine.Cancel=true;break;
                case "close":if(!busy)Close();return;
                case "launch":
                    if(busy||engine==null||engine.Target==null||Engine.Hash(engine.Target)!=Build.Hash)throw new InvalidOperationException();
                    Process.Start(new ProcessStartInfo(engine.Target){UseShellExecute=false,WorkingDirectory=Path.GetDirectoryName(engine.Target)});
                    Close();return;
                case "drag":ReleaseCapture();SendMessage(Handle,0xA1,2,0);break;
                case "minimize":WindowState=FormWindowState.Minimized;break;
                case "maximize":WindowState=WindowState==FormWindowState.Maximized?FormWindowState.Normal:FormWindowState.Maximized;break;
                case "folder":
                    if(busy)return;
                    using(var dialog=new FolderBrowserDialog()){
                        string current=data!=null&&data.ContainsKey("current")?data["current"] as string:null;
                        if(!String.IsNullOrWhiteSpace(current)){
                            try{
                                for(var probe=new DirectoryInfo(Path.GetFullPath(current));probe!=null;probe=probe.Parent){
                                    if(probe.Exists){dialog.SelectedPath=probe.FullName;break;}
                                }
                            }catch{}
                        }
                        if(dialog.ShowDialog(this)==DialogResult.OK)result=dialog.SelectedPath;
                    }break;
                default:throw new InvalidOperationException();
            }
            Send(new {id,ok=true,value=result});
        }catch{if(!IsDisposed)Send(new {id,ok=false});}
    }
#if TEST
    async void Smoke(object sender,CoreWebView2NavigationCompletedEventArgs args){
        try{
            var w=web.CoreWebView2;
            for(int i=0;i<60;i++){
                await Task.Delay(250);
                if(await w.ExecuteScriptAsync("!!document.querySelector('#language')")=="true")break;
            }
            await Task.Delay(800);
            const string time="document.querySelector('video.visible')?.currentTime || 0";
            var first=await w.ExecuteScriptAsync(time);
            await Task.Delay(600);
            var second=await w.ExecuteScriptAsync(time);
            var motion=await w.ExecuteScriptAsync("matchMedia('(prefers-reduced-motion: reduce)').matches");
            File.WriteAllText("autoplay.txt","reduced="+motion+" first="+first+" second="+second);
            if(double.Parse(second,System.Globalization.CultureInfo.InvariantCulture)<=double.Parse(first,System.Globalization.CultureInfo.InvariantCulture))throw new Exception("No automatic playback");
            if(await w.ExecuteScriptAsync("!document.querySelector('#motion') && document.querySelector('.window-controls').children.length===3")!="true")throw new Exception("Unexpected titlebar controls");
            File.AppendAllText("autoplay.txt"," titlebar OK");
            foreach(var lang in new[]{"en","ko","fr","pt-BR","es-419","graphics","setup","progress","finish"}){
                if(lang=="graphics"){
                    await w.ExecuteScriptAsync("document.querySelector('#next').click()");
                    if(await w.ExecuteScriptAsync("!!document.querySelector('.modeCard input:checked')")!="true")throw new Exception("Graphics missing");
                    await Task.Delay(400);
                    if(await w.ExecuteScriptAsync("document.querySelector('.graphics').scrollHeight<=document.querySelector('.graphics').clientHeight+1")!="true")throw new Exception("Graphics overflow");
                    using(var f=File.Create("recommended.png"))await w.CapturePreviewAsync(CoreWebView2CapturePreviewImageFormat.Png,f);
                    await w.ExecuteScriptAsync("document.querySelector('#gpu-light').click()");
                }
                else if(lang=="setup"){
                    await w.ExecuteScriptAsync("document.querySelector('#next').click()");
                    await Task.Delay(300);
                    if(await w.ExecuteScriptAsync("document.querySelector('#startup')?.checked===false")!="true")throw new Exception("Startup should be opt-in");
                    await w.ExecuteScriptAsync("document.querySelector('#startup').click()");
                }
                else if(lang=="progress")await w.ExecuteScriptAsync("document.querySelector('#install').click()");
                else if(lang=="finish"){
                    for(int i=0;i<200&&busy;i++)await Task.Delay(100);
                    if(!Product.HasStartup(Path.Combine(Product.Root,"Mochy.exe")))throw new Exception("Startup option not saved");
                    if(!File.ReadAllText(Path.Combine(Product.Root,"tools","graphics.json")).Contains("\"light\""))throw new Exception("Graphics selection not saved");
                }
                else await w.ExecuteScriptAsync("(()=>{let l=document.querySelector('#language');l.value='"+lang+"';l.dispatchEvent(new Event('change'))})()");
                await Task.Delay(lang=="progress"?160:700);
                var info=await w.ExecuteScriptAsync("JSON.stringify([document.documentElement.lang,document.querySelector('h1')?.innerText,document.body.scrollHeight,innerHeight,document.querySelector('video.visible')?.src,document.querySelector('video.visible')?.currentTime,!!document.querySelector('#open')])");
                File.AppendAllText("smoke.txt",lang+" "+info+"\n");
                using(var f=File.Create(lang+".png"))await w.CapturePreviewAsync(CoreWebView2CapturePreviewImageFormat.Png,f);
            }
        }catch(Exception e){Environment.ExitCode=1;File.WriteAllText("error.txt",e.ToString());}
        Close();
    }
#endif
#endif
}
