using System;
using System.IO;
using System.Diagnostics;
using Microsoft.Win32;
using System.Windows.Forms;
class Remove {
    [STAThread] static int Main(string[] args){
        try{
            string dir=Product.Validate(Product.Location());
            string self=Application.ExecutablePath,installed=Path.Combine(dir,"Uninstall.exe");
            string app=Path.Combine(dir,"Mochy.exe"),seed=Path.Combine(dir,"Mochy.locale");
            if(!File.Exists(installed)||!File.Exists(seed))return 1;
            if(args.Length==0){
                if(!String.Equals(self,installed,StringComparison.OrdinalIgnoreCase))return 1;
                var msg="Remove Mochy Desktop and keep your library?";
                switch(File.ReadAllText(seed).Trim()){
                    case "es":msg="¿Desinstalar Mochy Desktop y conservar tu biblioteca?";break;
                    case "ko":msg="라이브러리를 유지하고 Mochy Desktop을 제거할까요?";break;
                    case "fr":msg="Désinstaller Mochy Desktop et conserver votre bibliothèque ?";break;
                    case "pt-BR":msg="Desinstalar o Mochy Desktop e manter sua biblioteca?";break;
                }
                if(MessageBox.Show(msg,"Mochy Desktop",MessageBoxButtons.YesNo)!=DialogResult.Yes)return 0;
                var tmp=Path.Combine(Path.GetTempPath(),"MochyRemove-"+Guid.NewGuid().ToString("N")+".exe");
                File.Copy(self,tmp);
                Process.Start(new ProcessStartInfo(tmp,""+Process.GetCurrentProcess().Id){UseShellExecute=false,WorkingDirectory=Path.GetTempPath()});
                return 0;
            }
            if(String.Equals(self,installed,StringComparison.OrdinalIgnoreCase))return 1;
            try{if(!Process.GetProcessById(int.Parse(args[0])).WaitForExit(5000))return 1;}catch(ArgumentException){}
            if(File.Exists(app))using(File.Open(app,FileMode.Open,FileAccess.ReadWrite,FileShare.None)){}
            File.Delete(app);
            foreach(var path in new[]{Product.Menu,Product.Desktop}){
                if(!File.Exists(path))continue;
                try{Product.Shortcut(path,app,false);}catch{continue;}
                File.Delete(path);
            }
            File.Delete(seed);File.Delete(installed);
            Registry.CurrentUser.DeleteSubKey(Product.Key);
            if(Directory.GetFileSystemEntries(dir).Length==0)Directory.Delete(dir);
            return 0;
        }catch(Exception e){MessageBox.Show(e.Message,"Mochy Desktop");return 1;}
    }
}
