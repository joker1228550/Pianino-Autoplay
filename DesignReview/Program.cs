using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using System.Windows.Forms;

namespace Pianino.DesignReview
{
    public static class Program
    {
        [STAThread]
        public static int Main(string[] args)
        {
            Application.EnableVisualStyles(); Application.SetCompatibleTextRenderingDefault(false);
            Application.SetUnhandledExceptionMode(UnhandledExceptionMode.ThrowException);
            if(Environment.OSVersion.Platform!=PlatformID.Win32NT)throw new PlatformNotSupportedException("The design preview requires native Windows.");
            bool capture=args.Length==2&&args[0]=="--capture";int result=0;
            using(var main=new StudioReviewForm())
            using(var overlays=new OverlayReviewController(main))
            {
                main.OverlayRequested+=(s,e)=>overlays.OpenSettings();
                main.KeyDown+=(s,e)=>{if(e.KeyCode==Keys.Escape){if(overlays.Editing)overlays.CompleteEditing();else if(!capture)main.Close();}};
                if(capture)
                {
                    main.Shown+=(s,e)=>main.BeginInvoke((Action)(()=>
                    {
                        try{CaptureReview(main,overlays,Path.GetFullPath(args[1]));}
                        catch(Exception ex){Console.Error.WriteLine(ex.ToString());result=1;}
                        finally{main.Close();}
                    }));
                }
                Application.Run(main);
            }
            return result;
        }

        private static void CaptureReview(StudioReviewForm main,OverlayReviewController overlays,string output)
        {
            Directory.CreateDirectory(output);var checks=new List<object>();var captures=new List<object>();
            Action<bool,string> check=(ok,name)=>{checks.Add(new{check=name,passed=ok});if(!ok)throw new InvalidOperationException(name);};
            check(Screen.PrimaryScreen.Bounds.Width>=1920&&Screen.PrimaryScreen.Bounds.Height>=1080,"Native desktop supports the requested 1920 x 1080 capture");
            Cursor.Position=new Point(1913,1073);
            main.Bounds=new Rectangle(0,0,1920,1080);main.ApplyLayout();main.Activate();Pump(240);
            Capture(main.Bounds,Path.Combine(output,"01_main1920.png"),captures,"native desktop screenshot");
            CheckMainLayout(main,check);
            main.Bounds=new Rectangle(0,0,1366,768);main.ApplyLayout();Pump(160);
            Capture(main.Bounds,Path.Combine(output,"02_main1366.png"),captures,"native desktop screenshot");
            CheckMainLayout(main,check);
            main.Bounds=new Rectangle(0,0,1920,1080);main.ApplyLayout();Pump(100);
            using(var menu=CompositionMenu.Create(main.SetAction))
            {
                menu.Show(main,new Point(1445,410));Pump(160);
                check(menu.Items.OfType<ToolStripMenuItem>().Count()==8,"Single-composition menu has eight first-level actions");
                check(menu.Bottom<=1080&&menu.Right<=1920,"Composition menu stays within the native desktop");
                Capture(new Rectangle(1400,325,520,690),Path.Combine(output,"03_menu.png"),captures,"native desktop screenshot containing the real popup HWND");
                ((ToolStripMenuItem)menu.Items["composition.edit"]).ShowDropDown();Pump(150);
                Capture(new Rectangle(1040,325,880,690),Path.Combine(output,"10_menu_edit.png"),captures,"native desktop screenshot of the real submenu");
                menu.Close();
            }
            using(var menu=CompositionMenu.CreateCollection(main.SetAction))
            {
                menu.Show(main,new Point(1410,355));Pump(150);
                check(menu.Items.OfType<ToolStripMenuItem>().Count()==8,"Library menu has eight first-level groups");
                Capture(new Rectangle(1330,285,590,730),Path.Combine(output,"11_collection_menu.png"),captures,"native desktop screenshot of the real collection popup");
                menu.Close();
            }
            var settings=overlays.OpenSettings();settings.Location=new Point(552,192);settings.Activate();Pump(200);
            check(FindButton(settings,"ShowOverlayButton").Text=="Показать оверлей","Idle settings expose a visible Show overlay action");
            Capture(settings.Bounds,Path.Combine(output,"04_overlaysettings.png"),captures,"native desktop screenshot of the real settings form");
            check(FindButton(settings,"ResetOverlayPositionButton").Visible,"Reset position control is available in settings");
            FindButton(settings,"ShowOverlayButton").PerformClick();Pump(120);
            check(overlays.Pinned&&overlays.Visible,"Show overlay creates a real visible layered window without a composition");
            check(!overlays.Window.ViewState.ShowNotes,"Idle overlay contains no simulated playing notes");
            check(FindButton(settings,"ShowOverlayButton").Text=="Скрыть оверлей","Show action becomes Hide after opening");
            settings.TopMost=true;settings.BringToFront();Pump(120);
            Capture(settings.Bounds,Path.Combine(output,"12_settings_visible.png"),captures,"native desktop screenshot after pressing Show");
            ((ReviewSlider)settings.Controls.Find("OverlayOpacitySlider",true)[0]).Value=65;
            ((ReviewSlider)settings.Controls.Find("OverlayLookAheadSlider",true)[0]).Value=6;
            ((ComboBox)settings.Controls.Find("OverlayRangeChoice",true)[0]).SelectedIndex=1;
            settings.Close();Pump(120);
            check(overlays.Visible&&overlays.Pinned,"Closing settings does not remove a manually opened overlay");
            overlays.SetSessionActive(false);Pump(80);
            check(overlays.Visible&&overlays.Pinned,"No active composition does not remove the manually pinned overlay");
            settings=overlays.OpenSettings();Pump(80);
            check(Math.Abs(settings.PanelOpacity-.65f)<.001f&&settings.LookAheadSeconds==6&&settings.SelectedRange=="Все 61 нота","Reopening settings preserves the current appearance values");
            settings.Close();Pump(80);
            overlays.HidePinned();check(!overlays.Visible&&!overlays.Pinned,"Explicit Hide closes the idle overlay");
            var state=new OverlayViewState{Opacity=.78f};
            SaveRendered(new Size(744,337),state,Path.Combine(output,"05_overlayQ-P744x337.png"),captures);
            SaveRendered(new Size(854,387),state,Path.Combine(output,"05b_overlay854x387.png"),captures);
            SaveRendered(new Size(608,275),state,Path.Combine(output,"05c_overlay608x275.png"),captures);
            state.AllKeys=true;
            SaveRendered(new Size(1600,387),state,Path.Combine(output,"06_overlay61.png"),captures);
            var keys=OverlaySkin.GetKeys(new Size(1600,387),true);
            check(keys.Count==61&&keys.Select(k=>k.MidiNote).Distinct().Count()==61,"Full renderer contains 61 distinct MIDI pitches");
            check(keys.Select(k=>k.MidiNote).OrderBy(n=>n).SequenceEqual(Enumerable.Range(36,61)),"The complete C2-C7 pitch range is present without omissions");
            check(keys.Count(k=>!k.IsBlack)==36&&keys.Count(k=>k.IsBlack)==25,"Complete renderer retains 36 white and 25 black keys");
            check(keys.All(k=>k.LabelBounds.Left>=0&&k.LabelBounds.Right<=1600&&k.LabelBounds.Top>=0&&k.LabelBounds.Bottom<=387),"All 61 physical-key label rectangles stay inside the exported viewport");
            File.WriteAllText(Path.Combine(output,"keyboard-layout.json"),new JavaScriptSerializer().Serialize(keys),new UTF8Encoding(false));
            state.AllKeys=false;state.Paused=true;
            SaveRendered(new Size(854,387),state,Path.Combine(output,"13_overlay_paused.png"),captures);
            state.Paused=false;state.Waiting=true;
            SaveRendered(new Size(854,387),state,Path.Combine(output,"14_overlay_waiting.png"),captures);
            state.Waiting=false;state.Configuring=true;state.ShowNotes=false;state.PositionMs=0;
            SaveRendered(new Size(854,387),state,Path.Combine(output,"07b_overlay_configure854x387.png"),captures);
            using(var surface=new OverlayProofSurface())
            {
                surface.Bounds=new Rectangle(0,0,1920,1080);surface.Show();surface.Activate();Pump(100);
                var previous=GetForegroundWindow();
                using(var window=new NativeOverlayWindow())
                {
                    var afterConstruction=GetForegroundWindow();
                    window.Present(state,new Rectangle(441,92,854,387));var afterPresent=GetForegroundWindow();Pump(180);
                    var afterPump=GetForegroundWindow();
                    File.WriteAllText(Path.Combine(output,"native-focus.json"),new JavaScriptSerializer().Serialize(new{
                        previous=previous.ToInt64(),after_constructor=afterConstruction.ToInt64(),after_present=afterPresent.ToInt64(),after_pump=afterPump.ToInt64(),
                        owned_surface=surface.Handle.ToInt64(),owned_overlay=window.Handle.ToInt64(),owned_main=main.Handle.ToInt64(),
                        overlay_ex_style=GetWindowLong(window.Handle,-20),overlay_visible=window.Visible,editing=window.Editing,
                        scope="Owned test windows only; no external process access"}),new UTF8Encoding(false));
                    check(afterPump==previous,"Presenting the real overlay does not activate or steal keyboard focus");
                    int style=GetWindowLong(window.Handle,-20);
                    check((style&0x80000)!=0&&(style&0x8000000)!=0,"Native HWND has layered and no-activate styles");
                    check((style&0x20)==0,"Only editing mode accepts pointer interaction");
                    Capture(new Rectangle(0,0,1920,1080),Path.Combine(output,"07_overlayconfigure.png"),captures,"native desktop screenshot of the actual layered window over an owned test surface");
                    window.CompleteEditing();Pump(80);
                    check(!window.Editing&&(GetWindowLong(window.Handle,-20)&0x20)!=0,"Completing placement restores click-through behavior");
                    window.HideOverlay();check(!window.Visible,"Native overlay hides on explicit request");
                }
                surface.Close();
            }
            main.Show();main.Activate();main.Bounds=new Rectangle(0,0,1366,768);main.ApplyLayout();main.SetLocalManual();Pump(120);
            Capture(main.Bounds,Path.Combine(output,"08_previewmanual.png"),captures,"native desktop screenshot of the local-manual preview layout");
            main.SetGameManual();main.SetEmpty(true);Pump(120);
            Capture(main.Bounds,Path.Combine(output,"09_empty_studio.png"),captures,"native desktop screenshot of the first-use state");
            var receipt=new{schema="pianino-native-design-review-v1",status="PASS_NATIVE_REVIEW_CAPTURE",native_windows=true,scope="Approval prototype, not a released application",date_utc=DateTime.UtcNow.ToString("o"),dpi=main.DeviceDpi,screens=captures,checks=checks,backend_connected=false,game_started=false,input_injection=false,update_channel_changed=false,notes="Native WinForms and native GDI+ renderer. Game-background illustrations, if later produced locally, are separately labelled composites; they are not CI game screenshots."};
            File.WriteAllText(Path.Combine(output,"design-review.json"),new JavaScriptSerializer{MaxJsonLength=8000000}.Serialize(receipt),new UTF8Encoding(false));
            Console.WriteLine("Native design review captured: "+captures.Count+" images, "+checks.Count+" checks.");
        }

        private static void CheckMainLayout(StudioReviewForm form,Action<bool,string> check)
        {
            var b=form.OverlayButton;
            Size measured=TextRenderer.MeasureText(b.Text,b.Font,Size.Empty,TextFormatFlags.NoPadding|TextFormatFlags.SingleLine|TextFormatFlags.NoPrefix);
            check(measured.Width<=b.Width-16,"Оверлей нот label fits at "+form.Width+" pixels");
            check(b.Bounds.Right<=form.ClientSize.Width&&b.Bounds.Left>=0,"Overlay action stays inside the main form at "+form.Width+" pixels");
            check(form.SongList.Parent.Bounds.Right<=form.ClientSize.Width,"Composition list stays inside the viewport at "+form.Width+" pixels");
        }
        private static Button FindButton(Control root,string name)
        {var result=root.Controls.Find(name,true).OfType<Button>().FirstOrDefault();if(result==null)throw new InvalidOperationException("Missing review button: "+name);return result;}
        private static void SaveRendered(Size size,OverlayViewState state,string path,List<object> captures)
        {using(var bitmap=OverlaySkin.Render(size,state)){bitmap.Save(path,ImageFormat.Png);}Record(path,captures,"Exact native renderer ARGB buffer also supplied to UpdateLayeredWindow");}
        private static void Capture(Rectangle area,string path,List<object> captures,string method)
        {
            Pump(70);
            using(var bitmap=new Bitmap(area.Width,area.Height,PixelFormat.Format32bppArgb))
            {using(var g=Graphics.FromImage(bitmap))g.CopyFromScreen(area.Location,Point.Empty,area.Size,CopyPixelOperation.SourceCopy);bitmap.Save(path,ImageFormat.Png);}
            Record(path,captures,method);
        }
        private static void Record(string path,List<object> captures,string method)
        {using(var image=Image.FromFile(path))using(var sha=SHA256.Create()){captures.Add(new{file=Path.GetFileName(path),width=image.Width,height=image.Height,sha256=BitConverter.ToString(sha.ComputeHash(File.ReadAllBytes(path))).Replace("-","").ToLowerInvariant(),capture_method=method});}}
        private static void Pump(int milliseconds)
        {var watch=Stopwatch.StartNew();do{Application.DoEvents();Thread.Sleep(10);}while(watch.ElapsedMilliseconds<milliseconds);}
        [DllImport("user32.dll")]private static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll",EntryPoint="GetWindowLongW")]private static extern int GetWindowLong(IntPtr hwnd,int index);
    }

    // Implements the review's explicit Show/Hide/Configure lifecycle without touching a profile.
    public sealed class OverlayReviewController : IDisposable
    {
        private readonly Form owner;private OverlaySettingsForm settings;private NativeOverlayWindow window;
        private bool pinned,sessionActive;private Rectangle bounds=new Rectangle(441,92,854,387);
        private int sizePercent=100,lookAheadSeconds=4;private bool autoShow=true;
        private OverlayViewState state=new OverlayViewState{ShowNotes=false,Opacity=.78f,ModeText="ОЖИДАНИЕ КОМПОЗИЦИИ",PositionMs=0,DurationMs=0};
        public bool Pinned{get{return pinned;}}public bool Visible{get{return window!=null&&window.Visible;}}public bool Editing{get{return window!=null&&window.Editing;}}public NativeOverlayWindow Window{get{return window;}}
        public OverlayReviewController(Form owner){this.owner=owner;}
        public OverlaySettingsForm OpenSettings()
        {
            if(settings!=null&&!settings.IsDisposed){settings.Show(owner);settings.Activate();return settings;}
            settings=new OverlaySettingsForm();settings.SetAppearance(sizePercent,state.Opacity,lookAheadSeconds,state.AllKeys?"Все 61 нота":"Диапазон композиции",autoShow);settings.IsOverlayShown=pinned;settings.ShowOverlayRequested+=(s,e)=>ShowPinned(false);settings.HideOverlayRequested+=(s,e)=>HidePinned();
            settings.CustomizeRequested+=(s,e)=>{ShowPinned(true);settings.Hide();};settings.ResetRequested+=(s,e)=>{bounds=new Rectangle(441,92,854,387);if(Visible)window.Present(state,bounds);};
            settings.AppearanceChanged+=(s,e)=>{sizePercent=settings.SizePercent;lookAheadSeconds=settings.LookAheadSeconds;autoShow=settings.AutoShowWhenManual;state.Opacity=settings.PanelOpacity;state.AllKeys=settings.SelectedRange=="Все 61 нота";int width=state.AllKeys?1600:854;float scale=settings.SizePercent/100f;bounds.Size=new Size((int)(width*scale),(int)(387*scale));var screen=Screen.FromControl(owner).WorkingArea;bounds.Width=Math.Min(bounds.Width,screen.Width-24);bounds.Height=Math.Min(bounds.Height,screen.Height-24);bounds.X=Math.Max(screen.Left+12,Math.Min(bounds.X,screen.Right-bounds.Width-12));bounds.Y=Math.Max(screen.Top+12,Math.Min(bounds.Y,screen.Bottom-bounds.Height-12));if(Visible)window.Present(state,bounds);};
            settings.Show(owner);return settings;
        }
        public void ShowPinned(bool edit)
        {
            pinned=true;state.Configuring=edit;state.ShowNotes=sessionActive;state.ModeText=edit?"НАСТРОЙКА ПОЛОЖЕНИЯ":sessionActive?"РУЧНОЙ РЕЖИМ":"ОЖИДАНИЕ КОМПОЗИЦИИ";
            if(window==null||window.IsDisposed){window=new NativeOverlayWindow();window.LayoutChanged+=(s,e)=>bounds=window.Bounds;window.EditCompleted+=(s,e)=>{state.Configuring=false;state.ModeText="ОЖИДАНИЕ КОМПОЗИЦИИ";window.SetState(state);if(settings!=null&&!settings.IsDisposed){settings.Show(owner);settings.TopMost=true;settings.Activate();}};}
            window.Present(state,bounds);if(settings!=null&&!settings.IsDisposed)settings.IsOverlayShown=true;
        }
        public void HidePinned(){pinned=false;if(window!=null)window.HideOverlay();if(settings!=null&&!settings.IsDisposed)settings.IsOverlayShown=false;}
        public void SetSessionActive(bool active){sessionActive=active;state.ShowNotes=active;state.ModeText=active?"РУЧНОЙ РЕЖИМ":"ОЖИДАНИЕ КОМПОЗИЦИИ";if(pinned)ShowPinned(false);else if(!active&&window!=null)window.HideOverlay();}
        public void CompleteEditing(){if(window!=null)window.CompleteEditing();}
        public void Dispose(){if(settings!=null)settings.Dispose();if(window!=null)window.Dispose();}
    }

    internal sealed class OverlayProofSurface : Form
    {
        public OverlayProofSurface(){FormBorderStyle=FormBorderStyle.None;StartPosition=FormStartPosition.Manual;DoubleBuffered=true;AutoScaleMode=AutoScaleMode.None;Text="Owned native overlay validation surface";}
        protected override void OnPaint(PaintEventArgs e)
        {
            using(var b=new LinearGradientBrush(ClientRectangle,Color.FromArgb(52,70,80),Color.FromArgb(19,31,37),90f))e.Graphics.FillRectangle(b,ClientRectangle);
            using(var p=new Pen(Color.FromArgb(20,170,205,216)))for(int x=0;x<Width;x+=80)e.Graphics.DrawLine(p,x,0,x,Height);
            using(var f=DesignTheme.Regular(17))DesignTheme.TextAt(e.Graphics,"Настройка без композиции",f,DesignTheme.Muted,new Rectangle(40,Height-80,Width-80,30));
        }
    }
}
