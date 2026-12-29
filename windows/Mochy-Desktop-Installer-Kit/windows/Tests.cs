using System;
using System.IO;
using System.Web.Script.Serialization;
using Microsoft.Win32;
class Tests{
    static string Run(Engine e,string path,string locale,bool shortcut,bool startup=false){
        return new JavaScriptSerializer().Serialize(e.Install(path,locale,shortcut,startup));
    }
    static void Expect(bool ok,string name){Console.WriteLine(name+" "+ok);if(!ok)throw new Exception(name);}
    [STAThread] static void Main(){
        var path=Product.Root;
        string app=Path.Combine(path,"Mochy.exe");
        Action<string,int?,bool> noop=(p,i,c)=>{};
        try{
            var e=new Engine();
            e.Progress=(p,i,c)=>{if(p=="copy")e.Cancel=true;};
            Expect(Run(e,path,"es-419",true,true).Contains("cancelled")&&!Directory.Exists(path)&&!Product.HasStartup(app),"cancel");
            Expect(Run(new Engine{Progress=noop,Fail=true},path,"ko",true,true).Contains("installError")&&!Directory.Exists(path)&&Product.Location()==null&&!Product.HasStartup(app),"rollback");
            Expect(Run(new Engine{Progress=noop},path,"xx",true).Contains("failed"),"invalid locale");
            var invalid=new Engine{Progress=noop};
            Expect(new JavaScriptSerializer().Serialize(invalid.Install(path,"en",false,false,"invalid")).Contains("failed"),"invalid graphics");
            Directory.CreateDirectory(path);
            string backup=Path.Combine(path,"Mochy.exe.previous.bak");
            File.WriteAllText(backup,"previous build");
            string foreign=Path.Combine(path,"Uninstall.exe");
            File.WriteAllText(foreign,"unregistered file");
            Expect(Run(new Engine{Progress=noop},path,"es-419",true).Contains("failed")&&File.ReadAllText(foreign)=="unregistered file"&&!File.Exists(Path.Combine(path,"Mochy.exe"))&&Product.Location()==null,"unregistered collision preserves files");
            File.Delete(foreign);
            Expect(Run(new Engine{Progress=noop},path,"es-419",true,true).Contains("success")&&File.Exists(Product.Menu)&&File.Exists(Product.Desktop)&&Product.HasStartup(app),"reinstall alongside backup with startup");
            using(var k=Registry.CurrentUser.OpenSubKey(Product.Key))Expect((string)k.GetValue("DisplayVersion")==Build.Version,"version");
            Expect(File.ReadAllText(backup)=="previous build","reinstall preserves backup");
            for(int i=0;i<Build.Files.GetLength(0);i++)
                Expect(Engine.Hash(Path.Combine(path,Build.Files[i,0]))==Build.Files[i,1],Build.Files[i,0]);
            string icon=Path.Combine(path,"assets","icons","settings.svg");
            string graphics=Path.Combine(path,"tools","graphics.json");
            string originalGraphics=File.ReadAllText(graphics);
            Expect(originalGraphics.Contains("\"auto\""),"default graphics");
            File.WriteAllText(icon,"user edit");
            string obsolete=Path.Combine(path,"tools","old.exe");
            File.WriteAllText(obsolete,"old build");
            using(var k=Registry.CurrentUser.OpenSubKey(Product.Key,true)){
                var entries=new System.Collections.Generic.List<string>((string[])k.GetValue("ComponentFiles"));
                entries.Add("tools/old.exe|"+Engine.Hash(obsolete));
                k.SetValue("ComponentFiles",entries.ToArray(),RegistryValueKind.MultiString);
            }
            Expect(Run(new Engine{Progress=noop,Fail=true},path,"fr",false).Contains("failed")&&File.Exists(Product.Desktop)&&Product.Location()==path&&Product.HasStartup(app),"upgrade rollback");
            Expect(File.Exists(obsolete) && File.ReadAllText(icon)=="user edit","restore edited component on rollback");
            Expect(File.ReadAllText(graphics)==originalGraphics,"restore graphics on rollback");
            Expect(Run(new Engine{Progress=noop},path,"fr",false).Contains("success")&&!File.Exists(Product.Desktop)&&File.ReadAllText(Path.Combine(path,"Mochy.locale"))=="es","upgrade");
            Expect(!File.Exists(obsolete),"retired component removed");
            Expect(!Product.HasStartup(app),"startup disabled");
            using(var key=Registry.CurrentUser.CreateSubKey(Product.RunKey))key.SetValue(Product.RunName,"foreign");
            Expect(Run(new Engine{Progress=noop},path,"fr",false,true).Contains("failed"),"startup collision");
            using(var key=Registry.CurrentUser.OpenSubKey(Product.RunKey))Expect((string)key.GetValue(Product.RunName)=="foreign","foreign startup preserved");
            for(int i=0;i<Build.Files.GetLength(0);i++)
                if(Engine.Hash(Path.Combine(path,Build.Files[i,0]))!=Build.Files[i,1])throw new Exception("upgrade component");
        }finally{
            Registry.CurrentUser.DeleteSubKey(Product.Key,false);
            Registry.CurrentUser.DeleteSubKey(Product.RunKey,false);
            if(Path.GetFileName(path)==Build.TestId&&Build.TestId.StartsWith("MochyQA-")&&Directory.Exists(path))Directory.Delete(path,true);
        }
    }
}
