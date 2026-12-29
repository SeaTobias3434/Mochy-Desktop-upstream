using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Security.Cryptography;
using System.Reflection;
using System.Threading;
using Microsoft.Win32;

class Engine {
    public string Target,Operation;
    public volatile bool Cancel,Commit;
    public Action<string,int?,bool> Progress;
    public static string Hash(string path){
        using(var sha=SHA256.Create())using(var file=File.OpenRead(path))
            return BitConverter.ToString(sha.ComputeHash(file)).Replace("-","");
    }
    static Stream Resource(string name){return Assembly.GetExecutingAssembly().GetManifestResourceStream(name);}
    void Check(){if(Cancel)throw new OperationCanceledException();}
    // Keep driver initialization out of WebView and isolate faulty drivers from setup.
    public static string ProbeGraphics(){
        string folder=Path.Combine(Path.GetTempPath(),"MochyProbe-"+Guid.NewGuid().ToString("N"));
        string exe=Path.Combine(folder,"Probe.exe");
        try{
            Directory.CreateDirectory(folder);
            using(var zip=new GZipStream(Resource("player"),CompressionMode.Decompress))
            using(var file=new FileStream(exe,FileMode.CreateNew,FileAccess.Write))zip.CopyTo(file);
            if(Hash(exe)!=Build.Hash)return null;
            var info=new System.Diagnostics.ProcessStartInfo(exe,"--graphics-probe"){
                UseShellExecute=false,CreateNoWindow=true,WorkingDirectory=folder
            };
            using(var process=System.Diagnostics.Process.Start(info)){
                if(!process.WaitForExit(6000)){process.Kill();process.WaitForExit(1000);return null;}
                switch(process.ExitCode){
                    case 10:return "auto";
                    case 11:return "full";
                    case 12:return "light";
                    default:return null;
                }
            }
        }catch(Exception){return null;}
        finally{try{File.Delete(exe);Directory.Delete(folder);}catch(Exception){}}
    }
    public object Install(string input,string language,bool desktop,bool startup=false,string graphics="auto"){
        var undo=new Stack<Action>();
        string work=null;
        bool clean=true;
        try{
            Progress("prepare",null,true);
            if(graphics!="auto"&&graphics!="full"&&graphics!="light")throw new IOException("Graphics");
            if(Array.IndexOf(new[]{"en","fr","es-419","ko","pt-BR"},language)<0)throw new IOException("Locale");
            string dir=Product.Validate(input),old=Product.Location();
            bool update=old!=null;
            if(update&&!String.Equals(dir,old,StringComparison.OrdinalIgnoreCase))throw new IOException("Already installed elsewhere");
            if(!Directory.Exists(dir)){
                var missing=new Stack<string>();
                for(var p=new DirectoryInfo(dir);p!=null&&!p.Exists;p=p.Parent)missing.Push(p.FullName);
                while(missing.Count>0){
                    string part=missing.Pop();Directory.CreateDirectory(part);
                    undo.Push(()=>Directory.Delete(part));
                }
            }
            string app=Path.Combine(dir,"Mochy.exe"),seed=Path.Combine(dir,"Mochy.locale");
            if(update&&File.Exists(app))using(File.Open(app,FileMode.Open,FileAccess.ReadWrite,FileShare.None)){}
            Check();
            work=Path.Combine(dir,".mochy-"+Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(work);
            string stage=work;
            undo.Push(()=>{if(clean)Directory.Delete(stage,true);});
            string next=Path.Combine(work,"Mochy.exe");
            using(var zipped=new GZipStream(Resource("player"),CompressionMode.Decompress))
            using(var file=File.Create(next)){
                var buffer=new byte[262144];int n,last=-1;
                while((n=zipped.Read(buffer,0,buffer.Length))>0){
                    Check();file.Write(buffer,0,n);
#if TEST
                    if(Operation!=null)Thread.Sleep(5);
#endif
                    int pct=(int)(file.Position*85/Build.Length);
                    if(last!=pct){Progress("copy",pct,true);last=pct;}
                }
                file.Flush(true);
            }
            Check();
            if(Hash(next)!=Build.Hash)throw new InvalidDataException();
            Progress("configure",88,true);
            string locale=language=="es-419"?"es":language;
            if(update&&File.Exists(seed))locale=File.ReadAllText(seed).Trim();
            File.WriteAllText(Path.Combine(work,"Mochy.locale"),locale);
            using(var src=Resource("remove"))using(var dst=File.Create(Path.Combine(work,"Uninstall.exe")))src.CopyTo(dst);
            var installFiles=new List<string>(new[]{"Mochy.exe","Mochy.locale","Uninstall.exe"});
            const string graphicsFile="tools/graphics.json";
            if(update && File.Exists(Path.Combine(dir,graphicsFile))){
                using(var registration=Registry.CurrentUser.OpenSubKey(Product.Key)){
                    if(registration==null || registration.GetValue("GraphicsHash")==null)
                        throw new IOException("Unregistered graphics file");
                }
            }
            Directory.CreateDirectory(Path.Combine(work,"tools"));
            string graphicsPath=Path.Combine(work,graphicsFile);
            File.WriteAllText(graphicsPath,new System.Web.Script.Serialization.JavaScriptSerializer()
                .Serialize(new {mode=graphics,id=Guid.NewGuid().ToString("N")}));
            string graphicsHash=Hash(graphicsPath);
            installFiles.Add(graphicsFile);
            using(var archive=new ZipArchive(Resource("components"),ZipArchiveMode.Read)){
                for(int i=0;i<Build.Files.GetLength(0);i++){
                    Check();
                    string name=Build.Files[i,0], staged=Path.Combine(work,name);
                    Directory.CreateDirectory(Path.GetDirectoryName(staged));
                    archive.GetEntry(name).ExtractToFile(staged);
                    if(Hash(staged)!=Build.Files[i,1])throw new InvalidDataException(name);
                    installFiles.Add(name);
                }
            }
            Check();
            Commit=true;
            Progress("finalize",94,false);
            // Only retire files previously installed by this kit. Leave user additions alone.
            var current=new HashSet<string>(installFiles,StringComparer.OrdinalIgnoreCase);
            using(var key=Registry.CurrentUser.OpenSubKey(Product.Key)){
                var previous=key==null?null:key.GetValue("ComponentFiles") as string[];
                if(update && previous!=null)foreach(var entry in previous){
                    var fields=entry.Split('|');
                    if(fields.Length!=2 || current.Contains(fields[0]))continue;
                    if(!System.Text.RegularExpressions.Regex.IsMatch(fields[0],@"\A(?:assets/icons|components/monochrome|tools)/[a-zA-Z0-9_-]+(?:\.[a-zA-Z0-9_-]+)+\z"))continue;
                    var obsolete=Path.Combine(dir,fields[0]);
                    Product.Validate(Path.GetDirectoryName(obsolete));
                    if(!File.Exists(obsolete) || (File.GetAttributes(obsolete)&FileAttributes.ReparsePoint)!=0 || Hash(obsolete)!=fields[1])continue;
                    var savedFile=Path.Combine(work,Guid.NewGuid().ToString("N")+".old");
                    File.Move(obsolete,savedFile);undo.Push(()=>File.Move(savedFile,obsolete));
                }
            }
            foreach(string name in installFiles){
                string dest=Path.Combine(dir,name),backup=Path.Combine(work,Guid.NewGuid().ToString("N")+".old");
                var missingDirs=new Stack<DirectoryInfo>();
                for(var parent=new DirectoryInfo(Path.GetDirectoryName(dest)); !parent.Exists; parent=parent.Parent)missingDirs.Push(parent);
                Product.Validate(Path.GetDirectoryName(dest));
                while(missingDirs.Count>0){
                    string folder=missingDirs.Pop().FullName;
                    Directory.CreateDirectory(folder);undo.Push(()=>Directory.Delete(folder));
                }
                // Reserve replacement for registered updates. File.Move fails on collisions in a fresh install.
                if(update&&File.Exists(dest)){
                    File.Move(dest,backup);undo.Push(()=>File.Move(backup,dest));
                }
                File.Move(Path.Combine(work,name),dest);undo.Push(()=>File.Delete(dest));
            }
            foreach(string link in new[]{Product.Menu,Product.Desktop}){
                bool create=link==Product.Menu||desktop;
                if(File.Exists(link)){
                    if(!create&&!update)continue;
                    try{Product.Shortcut(link,app,false);}catch{if(!create)continue;throw;}
                    byte[] saved=File.ReadAllBytes(link);
                    File.Delete(link);undo.Push(()=>File.WriteAllBytes(link,saved));
                }
                if(create){
                    undo.Push(()=>File.Delete(link));
                    Product.Shortcut(link,app,true); Product.Shortcut(link,app,false);
                }
            }
            if(!update)undo.Push(()=>Registry.CurrentUser.DeleteSubKey(Product.Key,false));
            using(var k=Registry.CurrentUser.CreateSubKey(Product.Key)){
                var values=new Dictionary<string,string>{
                    {"GraphicsHash",graphicsHash},
                    {"DisplayName","Mochy Desktop"},{"DisplayVersion",Build.Version},{"DisplayIcon",app},
                    {"RemovalHash",Hash(Path.Combine(dir,"Uninstall.exe"))},{"LocaleHash",Hash(seed)},{"InstallLocation",dir},{"UninstallString","\""+Path.Combine(dir,"Uninstall.exe")+"\""}
                };
                var components=new string[Build.Files.GetLength(0)];
                for(int i=0;i<components.Length;i++)components[i]=Build.Files[i,0]+"|"+Build.Files[i,1];
                object oldComponents=k.GetValue("ComponentFiles");
                if(update)undo.Push(()=>{using(var reg=Registry.CurrentUser.CreateSubKey(Product.Key)){
                    if(oldComponents==null)reg.DeleteValue("ComponentFiles",false);else reg.SetValue("ComponentFiles",oldComponents);
                }});
                k.SetValue("ComponentFiles",components,RegistryValueKind.MultiString);
                foreach(var item in values){
                    string key=item.Key;object prior=k.GetValue(key);
                    if(update)undo.Push(()=>{using(var reg=Registry.CurrentUser.CreateSubKey(Product.Key)){
                        if(prior==null)reg.DeleteValue(key,false);else reg.SetValue(key,prior);
                    }});
                    k.SetValue(key,item.Value);
                }
            }
            // Only manage the per-user Run entry when opted in or when clearing our own prior registration.
            string runCmd=Product.RunCommand(app);
            using(var run=Registry.CurrentUser.CreateSubKey(Product.RunKey)){
                object priorRun=run.GetValue(Product.RunName);
                bool ownsRun=String.Equals(priorRun as string,runCmd,StringComparison.OrdinalIgnoreCase);
                if(startup){
                    if(priorRun!=null&&!ownsRun)throw new IOException("Startup entry already in use");
                    undo.Push(()=>{using(var reg=Registry.CurrentUser.OpenSubKey(Product.RunKey,true)){
                        if(reg==null)return;
                        if(priorRun==null)reg.DeleteValue(Product.RunName,false);else reg.SetValue(Product.RunName,priorRun);
                    }});
                    run.SetValue(Product.RunName,runCmd);
                }else if(ownsRun){
                    undo.Push(()=>{using(var reg=Registry.CurrentUser.CreateSubKey(Product.RunKey)){
                        reg.SetValue(Product.RunName,priorRun);
                    }});
                    run.DeleteValue(Product.RunName,false);
                }
            }
            if(Hash(app)!=Build.Hash||Product.Location()!=dir||File.ReadAllText(seed)!=locale||
                Hash(Path.Combine(dir,graphicsFile))!=graphicsHash)throw new IOException("Verification");
#if TEST
            if(Fail)throw new IOException("Test failure");
#endif
            Target=app;
            try{Directory.Delete(work,true);}catch(IOException){}catch(UnauthorizedAccessException){}
            return new {status="success",localeApplied=locale=="es"?"es-419":locale,existingPreferencePreserved=update};
        }catch(Exception e){
            System.Diagnostics.Trace.WriteLine(e);
            while(undo.Count>0){
                Action restore=undo.Pop();

                try{restore();}catch{clean=false;}
            }
            if(clean&&e is OperationCanceledException)return new {status="cancelled",rolledBack=true};
            return new {status="failed",code=clean?"installError":"rollbackFailed"};
        }
    }
#if TEST
    public bool Fail;
#endif
}
