using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Security.AccessControl;
using System.Security.Principal;
using System.IO;
using System.IO.Compression;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Threading;
using System.Windows.Forms;
using Microsoft.Win32;

[assembly: AssemblyTitle("Morrow Setup")]
[assembly: AssemblyProduct("Morrow by Endermost")]
[assembly: AssemblyCompany("Endermost")]
[assembly: AssemblyDescription("Morrow by Endermost alpha setup")]
[assembly: AssemblyVersion("0.1.0.3")]
[assembly: AssemblyFileVersion("0.1.0.3")]

static class Setup
{
    const string Product = "Morrow";
    const string Marker = "MorrowInstall.marker";
    const string KeyPath = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\Morrow";
    const string PayloadSha = PayloadInfo.Sha;
    const long PayloadSize = PayloadInfo.Size;
    const string MarkerValue = "Morrow Setup v1";
#if QA
    static readonly string Fixture = Path.Combine(@"D:\Morrow\ReleaseInstaller\QA", Guid.NewGuid().ToString("N"));
    static readonly string ProgramRoot = Path.Combine(Fixture,"Programs");
    static readonly string StartRoot = Path.Combine(Fixture,"Start");
    static readonly string DesktopRoot = Path.Combine(Fixture,"Desktop");
#else
    static readonly string ProgramRoot = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"Programs");
    static readonly string StartRoot = Environment.GetFolderPath(Environment.SpecialFolder.Programs);
    static readonly string DesktopRoot = Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
#endif
    static readonly string Root = Path.Combine(ProgramRoot, "Morrow");
    static readonly string Launcher = Path.Combine(Root, "Morrow.exe");
    static readonly string StartLink = Path.Combine(StartRoot, Product + ".lnk");
    static readonly string DesktopLink = Path.Combine(DesktopRoot, Product + ".lnk");
    static readonly string[] Owned = {"Morrow.exe","Uninstall.exe","LICENSE.txt","THIRD_PARTY_NOTICES.txt","SOURCE.txt",Marker};
    static string Sha(string path)
    {
        using (var h=SHA256.Create()) using(var f=File.OpenRead(path)) return BitConverter.ToString(h.ComputeHash(f)).Replace("-","").ToLowerInvariant();
    }
    static void NoReparse(string directory)
    {
        for(var d=new DirectoryInfo(directory); d!=null; d=d.Parent)
            if(d.Exists && (d.Attributes & FileAttributes.ReparsePoint)!=0)
                throw new IOException("A redirected installation path is not supported: "+d.FullName);
    }
    static void GuardRoot(bool forInstall)
    {
        string parent=ProgramRoot;
        if (!String.Equals(Path.GetFullPath(Root), Path.GetFullPath(Path.Combine(parent,"Morrow")),StringComparison.OrdinalIgnoreCase)) throw new IOException("Invalid destination.");
        NoReparse(Root);
        if (!Directory.Exists(Root)) { if(forInstall) return; throw new IOException("Installation not found."); }
        string mark=Path.Combine(Root,Marker);
        if (!File.Exists(mark)) {
            if (forInstall && Directory.GetFileSystemEntries(Root).Length==0) return;
            throw new IOException("This directory is not a recognized Morrow installation. It was left untouched.");
        }
        if ((File.GetAttributes(mark)&FileAttributes.ReparsePoint)!=0 || File.ReadAllText(mark)!=MarkerValue)
            throw new IOException("Unrecognized installation marker. Nothing was changed.");
        foreach(string name in Owned) {
            string path=Path.Combine(Root,name);
            if(File.Exists(path)&&(File.GetAttributes(path)&FileAttributes.ReparsePoint)!=0) throw new IOException("Refusing to overwrite redirected file "+name);
        }
    }
    static void SecureRoot()
    {
        var acl=new DirectorySecurity(); acl.SetAccessRuleProtection(true,false);
        var sid=WindowsIdentity.GetCurrent().User;
        foreach(var who in new SecurityIdentifier[]{sid,new SecurityIdentifier(WellKnownSidType.LocalSystemSid,null),new SecurityIdentifier(WellKnownSidType.BuiltinAdministratorsSid,null)})
            acl.AddAccessRule(new FileSystemAccessRule(who,FileSystemRights.FullControl,InheritanceFlags.ContainerInherit|InheritanceFlags.ObjectInherit,PropagationFlags.None,AccessControlType.Allow));
        Directory.SetAccessControl(Root,acl);
    }
    static FileStream UpdateLock()
    {
        string p=Path.Combine(Root,".morrow-update-lock");
        if(File.Exists(p)&&(File.GetAttributes(p)&FileAttributes.ReparsePoint)!=0)throw new IOException("Unsafe update lock.");
        return new FileStream(p,FileMode.OpenOrCreate,FileAccess.ReadWrite,FileShare.None);
    }
    static Stream Resource(string name)
    {
        var s=Assembly.GetExecutingAssembly().GetManifestResourceStream(name);
        if(s==null) throw new IOException("Missing embedded resource: "+name);
        return s;
    }
    static void WriteResource(string name,string target,bool gzip)
    {
        using(var r=Resource(name)) using(var output=new FileStream(target,FileMode.CreateNew,FileAccess.Write,FileShare.None))
        { if(gzip) using(var z=new GZipStream(r,CompressionMode.Decompress,true)) z.CopyTo(output); else r.CopyTo(output); }
    }
    static string Quote(string p){return "\""+p+"\"";}
    static string LinkTarget(string path)
    {
        if(!File.Exists(path)) return null;
        Type t=Type.GetTypeFromProgID("WScript.Shell"); object shell=Activator.CreateInstance(t), shortcut=null;
        try{shortcut=t.InvokeMember("CreateShortcut",BindingFlags.InvokeMethod,null,shell,new object[]{path});
            return (string)shortcut.GetType().InvokeMember("TargetPath",BindingFlags.GetProperty,null,shortcut,null);
        } finally {if(shortcut!=null) Marshal.FinalReleaseComObject(shortcut); Marshal.FinalReleaseComObject(shell);}
    }
    static void MakeLink(string path)
    {
        if(File.Exists(path)&&!String.Equals(LinkTarget(path),Launcher,StringComparison.OrdinalIgnoreCase))
            throw new IOException("An unrelated shortcut exists at "+path+". It was not overwritten.");
        Type t=Type.GetTypeFromProgID("WScript.Shell"); object shell=Activator.CreateInstance(t), shortcut=null;
        try {
            shortcut=t.InvokeMember("CreateShortcut",BindingFlags.InvokeMethod,null,shell,new object[]{path});
            Type s=shortcut.GetType();
            s.InvokeMember("TargetPath",BindingFlags.SetProperty,null,shortcut,new object[]{Launcher});
            s.InvokeMember("WorkingDirectory",BindingFlags.SetProperty,null,shortcut,new object[]{Root});
            s.InvokeMember("IconLocation",BindingFlags.SetProperty,null,shortcut,new object[]{Launcher+",0"});
            s.InvokeMember("Description",BindingFlags.SetProperty,null,shortcut,new object[]{"Morrow by Endermost – private alpha"});
            s.InvokeMember("Save",BindingFlags.InvokeMethod,null,shortcut,null);
        } finally{if(shortcut!=null) Marshal.FinalReleaseComObject(shortcut); Marshal.FinalReleaseComObject(shell);}
    }
    static void RemoveLink(string path){ if(File.Exists(path)&&String.Equals(LinkTarget(path),Launcher,StringComparison.OrdinalIgnoreCase)) File.Delete(path); }
    static void Register()
    {
        #if QA
        File.WriteAllText(Path.Combine(Fixture,"registration.txt"),Root);
#else
        using(var k=Registry.CurrentUser.CreateSubKey(KeyPath)){
            k.SetValue("DisplayName",Product); k.SetValue("Publisher","Endermost"); k.SetValue("DisplayVersion","0.1.0-alpha.4");
            k.SetValue("InstallLocation",Root); k.SetValue("DisplayIcon",Launcher);
            k.SetValue("UninstallString",Quote(Path.Combine(Root,"Uninstall.exe")));
            k.SetValue("NoModify",1,RegistryValueKind.DWord); k.SetValue("NoRepair",1,RegistryValueKind.DWord);
            k.SetValue("EstimatedSize",(int)(PayloadSize/1024),RegistryValueKind.DWord);
        }
#endif
    }
#if !UNINSTALLER
    static void Install(bool desktop,Action<string> report)
    {
        GuardRoot(true);
        if(File.Exists(Launcher)){
            // Lock the existing executable briefly to detect an active installation before staging.
            using(var f=File.Open(Launcher,FileMode.Open,FileAccess.ReadWrite,FileShare.None)){}
        }
        if(File.Exists(StartLink)&&!String.Equals(LinkTarget(StartLink),Launcher,StringComparison.OrdinalIgnoreCase))
            throw new IOException("An unrelated Start menu shortcut is present.");
        if(desktop&&File.Exists(DesktopLink)&&!String.Equals(LinkTarget(DesktopLink),Launcher,StringComparison.OrdinalIgnoreCase))
            throw new IOException("An unrelated desktop shortcut is present.");
        Directory.CreateDirectory(Root);
        GuardRoot(true); SecureRoot();
        using(var updateLock=UpdateLock()) {
        if(File.Exists(Path.Combine(Root,".morrow-update-journal.json"))||File.Exists(Path.Combine(Root,".morrow-update-request.json"))||File.Exists(Path.Combine(Root,".morrow-update-payload")))throw new IOException("A signed update is pending. Finish the launcher update before reinstalling.");
        if(File.Exists(Launcher)) {
            var existing=FileVersionInfo.GetVersionInfo(Launcher);
            var version=new Version(existing.FileMajorPart,existing.FileMinorPart,existing.FileBuildPart,existing.FilePrivatePart);
            if(version>new Version(0,1,0,3))throw new IOException("A newer Morrow version is already installed.");
        }
        string stage=Path.Combine(Root,".setup-"+Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(stage);
        var committed=new List<string>(); bool keepStage=false;
        try {
            report("Checking the bundled launcher...");
            WriteResource("morrow.gz",Path.Combine(stage,"Morrow.exe"),true);
            if(new FileInfo(Path.Combine(stage,"Morrow.exe")).Length!=PayloadSize || Sha(Path.Combine(stage,"Morrow.exe"))!=PayloadSha)
                throw new IOException("The bundled launcher failed its integrity check.");
            WriteResource("uninstaller",Path.Combine(stage,"Uninstall.exe"),false);
            WriteResource("license",Path.Combine(stage,"LICENSE.txt"),false);
            WriteResource("notices",Path.Combine(stage,"THIRD_PARTY_NOTICES.txt"),false);
            WriteResource("source",Path.Combine(stage,"SOURCE.txt"),false);
            File.WriteAllText(Path.Combine(stage,Marker),MarkerValue);
            report("Installing the verified files...");
            foreach(string name in Owned) {
                string target=Path.Combine(Root,name), staged=Path.Combine(stage,name);
                if(File.Exists(target)) File.Replace(staged,target,Path.Combine(stage,name+".bak"));
                else File.Move(staged,target);
                committed.Add(name);
            }
            try {
                MakeLink(StartLink);
                if(desktop) MakeLink(DesktopLink);
                Register();
            } catch {
                // Payload is intact and recognized. Retain it for repair instead of leaving
                // a shortcut to a missing executable. Report partial registration.
                throw new InvalidOperationException("Morrow files were installed, but Windows could not finish shortcut or uninstall registration. Re-run the installer to repair it.");
            }
        } catch {
            // Roll back only an incomplete file commit; complete payload left for repair.
            if(committed.Count!=Owned.Length) {
                try {
                    for(int i=committed.Count-1;i>=0;i--){
                        string name=committed[i], target=Path.Combine(Root,name), backup=Path.Combine(stage,name+".bak");
                        if(File.Exists(backup)) File.Replace(backup,target,null);
                        else if(File.Exists(target)) File.Delete(target);
                    }
                } catch {
                    keepStage=true;
                    throw new IOException("Installation was interrupted and rollback could not finish. Recovery files were preserved at "+stage);
                }
            }
            throw;
        } finally {
            // Only known stage files, never recursively remove arbitrary content.
            if(!keepStage) foreach(string name in Owned) {
                foreach(string suffix in new string[]{"",".bak"}) {
                    string p=Path.Combine(stage,name+suffix);
                    try{if(File.Exists(p))File.Delete(p);}catch{}
                }
            }
            if(!keepStage)try{Directory.Delete(stage,false);}catch{}
        }
        }
    }
#else
    static void Uninstall()
    {
        GuardRoot(false);
        if(File.Exists(Launcher)) using(var f=File.Open(Launcher,FileMode.Open,FileAccess.ReadWrite,FileShare.None)){}
        // Windows locks the running uninstaller. Copy only this small executable to a
        // temporary helper, never start the launcher or delete user data.
        string own=Assembly.GetExecutingAssembly().Location;
        string original=Path.Combine(Root,"Uninstall.exe");
        if(!String.Equals(Path.GetFullPath(own),Path.GetFullPath(original),StringComparison.OrdinalIgnoreCase))
            throw new IOException("Run the installed uninstaller from Windows Settings.");
        string temp=Path.Combine(Path.GetTempPath(),"MorrowUninstall-"+Guid.NewGuid().ToString("N")+".exe");
        File.Copy(own,temp,false);
        var start=new ProcessStartInfo(temp,"--finish "+Process.GetCurrentProcess().Id);
        start.UseShellExecute=false;
        Process.Start(start);
    }
    static void Finish(int parent)
    {
        try {using(var p=Process.GetProcessById(parent)) if(!p.WaitForExit(15000)) throw new IOException("Uninstaller is still open.");}
        catch(ArgumentException){}
        string path=Assembly.GetExecutingAssembly().Location;
        string prefix=Path.Combine(Path.GetTempPath(),"MorrowUninstall-");
        if(!path.StartsWith(prefix,StringComparison.OrdinalIgnoreCase)||!path.EndsWith(".exe",StringComparison.OrdinalIgnoreCase))
            throw new IOException("Invalid uninstaller helper.");
        RemoveInstalledFiles();
        MessageBox.Show("Morrow was removed. Your game files, worlds and profiles were kept.","Morrow",MessageBoxButtons.OK,MessageBoxIcon.Information);
    }
#endif
    static void RemoveInstalledFiles()
    {
        GuardRoot(false);
        using(var updateLock=UpdateLock()) {
        foreach(string name in Owned) {string p=Path.Combine(Root,name);if(File.Exists(p)&&(File.GetAttributes(p)&FileAttributes.ReparsePoint)!=0)throw new IOException("Unsafe uninstall target.");}
        RemoveLink(StartLink);RemoveLink(DesktopLink);
        // Remove only files belonging to this installation; leave other files and all game data.
        foreach(string name in Owned) {if(name==Marker)continue; string target=Path.Combine(Root,name);if(File.Exists(target)) File.Delete(target);}
#if QA
        File.Delete(Path.Combine(Fixture,"registration.txt"));
#else
        Registry.CurrentUser.DeleteSubKeyTree(KeyPath,false);
#endif
        foreach(string name in new string[]{".morrow-update-state.json",".morrow-update-request.json",".morrow-update-payload",".morrow-update-failed-sequence",".morrow-update-journal.json",".morrow-update-stage",".morrow-update-backup",".morrow-update-failed"}){
            string p=Path.Combine(Root,name); if(File.Exists(p)&&(File.GetAttributes(p)&FileAttributes.ReparsePoint)==0)File.Delete(p);
        }
        File.Delete(Path.Combine(Root,Marker));
        }
        File.Delete(Path.Combine(Root,".morrow-update-lock"));
        if(Directory.Exists(Root)&&Directory.GetFileSystemEntries(Root).Length==0)Directory.Delete(Root,false);
    }
#if QA
    static void Assert(bool value,string label){if(!value)throw new Exception("FAIL: "+label);Console.WriteLine("PASS: "+label);}
    static void RunFixture()
    {
        Directory.CreateDirectory(ProgramRoot);Directory.CreateDirectory(StartRoot);Directory.CreateDirectory(DesktopRoot);
        string userData=Path.Combine(Fixture,"world-fixture.txt");File.WriteAllText(userData,"keep me");
        Install(true,Console.WriteLine);
        Assert(Sha(Launcher)==PayloadSha,"installed exact launcher hash");
        Assert(File.Exists(Path.Combine(Root,"Uninstall.exe")),"uninstaller exists");
        Assert(File.Exists(Path.Combine(Root,"LICENSE.txt"))&&File.Exists(Path.Combine(Root,"THIRD_PARTY_NOTICES.txt")),"licenses installed");
        Assert(String.Equals(LinkTarget(StartLink),Launcher,StringComparison.OrdinalIgnoreCase),"Start menu link targets installed launcher");
        Assert(String.Equals(LinkTarget(DesktopLink),Launcher,StringComparison.OrdinalIgnoreCase),"desktop link targets installed launcher");
        Assert(File.ReadAllText(Path.Combine(Fixture,"registration.txt"))==Root,"fixture registration");
        string unrelated=Path.Combine(Root,"user-owned.txt");File.WriteAllText(unrelated,"keep me");
        Install(false,Console.WriteLine);
        Assert(Sha(Launcher)==PayloadSha,"reinstall exact payload");
        Assert(File.ReadAllText(unrelated)=="keep me","unrelated file preserved on reinstall");
        RemoveInstalledFiles();
        Assert(!File.Exists(Launcher)&&!File.Exists(StartLink)&&!File.Exists(DesktopLink),"remove installed launcher and links");
        Assert(!File.Exists(Path.Combine(Fixture,"registration.txt")),"remove fixture registration");
        Assert(File.ReadAllText(unrelated)=="keep me"&&File.ReadAllText(userData)=="keep me","unrelated user files and data preserved");
        Console.WriteLine("Fixture: "+Fixture);
    }
#endif
#if !QA && !UNINSTALLER
    static void PaintSky(object sender,PaintEventArgs e)
    {
        var g=e.Graphics;g.SmoothingMode=SmoothingMode.AntiAlias;
        var area=new Rectangle(0,0,760,490);
        using(var sky=new LinearGradientBrush(area,Color.FromArgb(5,13,33),Color.FromArgb(28,46,87),35f))g.FillRectangle(sky,area);
        var random=new Random(1702);
        using(var stars=new SolidBrush(Color.FromArgb(125,219,231,255)))for(int i=0;i<85;i++){float x=random.Next(760),y=random.Next(250);float z=i%11==0?2f:1f;g.FillEllipse(stars,x,y,z,z);}
        using(var aurora=new GraphicsPath()){
            aurora.AddBezier(new Point(0,160),new Point(210,-45),new Point(315,200),new Point(760,20));
            for(int i=14;i>0;i--)using(var pen=new Pen(Color.FromArgb(5,115,151,254),i*5))g.DrawPath(pen,aurora);
        }
        using(var aurora=new GraphicsPath()){
            aurora.AddBezier(new Point(-15,215),new Point(225,30),new Point(510,210),new Point(780,45));
            for(int i=12;i>0;i--)using(var pen=new Pen(Color.FromArgb(5,249,188,83),i*5))g.DrawPath(pen,aurora);
        }
        using(var meteor=new Pen(Color.FromArgb(160,249,211,143),1.5f)){g.DrawLine(meteor,555,58,622,25);g.DrawLine(meteor,450,85,488,66);}
        using(var glow=new PathGradientBrush(new Point[]{new Point(550,4),new Point(760,4),new Point(760,210),new Point(550,210)})){glow.CenterColor=Color.FromArgb(70,255,190,68);glow.SurroundColors=new[]{Color.Transparent};g.FillRectangle(glow,550,4,210,206);}
        using(var sun=new SolidBrush(Color.FromArgb(242,189,100)))g.FillEllipse(sun,641,32,55,55);
        using(var land=new SolidBrush(Color.FromArgb(11,26,54)))g.FillPolygon(land,new Point[]{new Point(520,123),new Point(590,98),new Point(635,107),new Point(697,78),new Point(760,116),new Point(760,175),new Point(520,175)});
    }
#endif
    [STAThread]
    static void Main(string[] args)
    {
        #if QA
        try{if(args.Length==1&&args[0]=="--install-fixture") {
            Directory.CreateDirectory(ProgramRoot);Directory.CreateDirectory(StartRoot);Directory.CreateDirectory(DesktopRoot);Install(true,Console.WriteLine);Console.WriteLine("Fixture: "+Fixture);
        }else RunFixture();}catch(Exception e){Console.Error.WriteLine(e.ToString());Environment.ExitCode=1;}return;
#else
        Application.EnableVisualStyles(); Application.SetCompatibleTextRenderingDefault(false);
#if UNINSTALLER
        try{
            if(args.Length==2&&args[0]=="--finish"){int parent;if(!int.TryParse(args[1],out parent))throw new IOException("Invalid uninstaller session.");Finish(parent);return;}
            if(MessageBox.Show("Remove the Morrow launcher? Your worlds, settings and game files will not be removed.","Morrow",MessageBoxButtons.YesNo,MessageBoxIcon.Question)==DialogResult.Yes)Uninstall();
        }catch(Exception e){MessageBox.Show(e.Message,"Morrow",MessageBoxButtons.OK,MessageBoxIcon.Error);}
#else
        var form=new Form {Text="Morrow by Endermost - Setup",StartPosition=FormStartPosition.CenterScreen,ClientSize=new Size(760,490),FormBorderStyle=FormBorderStyle.FixedDialog,MaximizeBox=false,MinimizeBox=false,BackColor=Color.FromArgb(11,17,34),ForeColor=Color.White,Font=new Font("Segoe UI",10f),AutoScaleMode=AutoScaleMode.Dpi};
        form.Paint+=PaintSky;
        try{using(var r=Resource("logo")) using(var img=Image.FromStream(r)){var logo=new PictureBox{Location=new Point(35,37),Size=new Size(82,82),SizeMode=PictureBoxSizeMode.Zoom,BackColor=Color.Transparent,Image=new Bitmap(img)};form.Controls.Add(logo);}}catch{}
        var title=new Label{Location=new Point(137,33),Size=new Size(466,54),Font=new Font("Segoe UI",31f,FontStyle.Bold),Text="Morrow",BackColor=Color.Transparent};
        var sub=new Label{Location=new Point(142,94),Size=new Size(460,26),ForeColor=Color.FromArgb(255,211,129),Text="BY ENDERMOST   |   ALPHA 0.1",BackColor=Color.Transparent};
        var panel=new Panel{Location=new Point(34,146),Size=new Size(692,235),BackColor=Color.FromArgb(14,28,55)};
        var heading=new Label{Location=new Point(24,17),Size=new Size(644,38),Font=new Font("Segoe UI",19f,FontStyle.Bold),Text="Your worlds. Your way."};
        var body=new Label{Location=new Point(25,67),Size=new Size(642,74),Text="A fresh dawn for your Minecraft worlds. Your worlds and settings stay local. Install Morrow for this Windows user; no administrator access required.",ForeColor=Color.FromArgb(218,229,249)};
        var path=new Label{Location=new Point(25,153),Size=new Size(642,31),Text="Installation folder: "+Root,ForeColor=Color.FromArgb(165,189,236),AutoEllipsis=true};
        var desktop=new CheckBox{Location=new Point(25,194),Size=new Size(610,28),Text="Create a desktop shortcut",Checked=true,ForeColor=Color.White};
        panel.Controls.AddRange(new Control[]{heading,body,path,desktop});
        var status=new Label{Location=new Point(36,404),Size=new Size(436,58),Text="Offline installer  |  Windows x64  |  0.1.0-alpha.4",ForeColor=Color.FromArgb(182,203,242),BackColor=Color.Transparent};
        var button=new Button{Location=new Point(496,403),Size=new Size(230,62),Text="Install Morrow",BackColor=Color.FromArgb(255,199,105),ForeColor=Color.FromArgb(16,22,39),Font=new Font("Segoe UI",13f,FontStyle.Bold),FlatStyle=FlatStyle.Flat};
        button.FlatAppearance.BorderSize=0;
        bool busy=false,done=false;
        form.FormClosing+=(s,e)=>{if(busy)e.Cancel=true;};
        button.Click+=(s,e)=>{
            if(done){form.Close();return;}
            busy=true;button.Enabled=false;desktop.Enabled=false;bool shortcut=desktop.Checked;
            Thread worker=new Thread(()=>{
                try{
                    Install(shortcut,msg=>form.BeginInvoke((Action)(()=>status.Text=msg)));
                    form.BeginInvoke((Action)(()=>{busy=false;done=true;status.Text="Installed. Open Morrow from Start.\r\nYour data was preserved.";button.Text="Finish";button.Enabled=true;}));
                }catch(Exception err){
                    form.BeginInvoke((Action)(()=>{busy=false;status.Text="Setup did not finish. "+err.Message;button.Enabled=true;desktop.Enabled=true;MessageBox.Show(form,err.Message,"Morrow Setup",MessageBoxButtons.OK,MessageBoxIcon.Error);}));
                }
            });
            worker.SetApartmentState(ApartmentState.STA);worker.IsBackground=true;worker.Start();
        };
        form.Controls.AddRange(new Control[]{title,sub,panel,status,button});form.AcceptButton=button;
#if PREVIEW
        form.StartPosition=FormStartPosition.Manual; form.Location=new Point(-20000,-20000); form.ShowInTaskbar=false; form.Show();Application.DoEvents();using(var bitmap=new Bitmap(form.Width,form.Height)){form.DrawToBitmap(bitmap,new Rectangle(Point.Empty,bitmap.Size));bitmap.Save(@"D:\Morrow\ReleaseInstaller\installer-preview.png",System.Drawing.Imaging.ImageFormat.Png);}form.Close();return;
#else
        Application.Run(form);
#endif
#endif
#endif
    }
}