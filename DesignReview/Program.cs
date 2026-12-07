using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Reflection;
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
            Action<bool,string> check=(ok,name)=>{checks.Add(new{check=name,passed=ok});WriteJson(Path.Combine(output,"checks-progress.json"),new{checks=checks});if(!ok)throw new InvalidOperationException(name);};
            check(Screen.PrimaryScreen.Bounds.Width>=1920&&Screen.PrimaryScreen.Bounds.Height>=1080,"Native desktop supports the requested 1920 x 1080 capture");
            var fonts=CaptureFontEvidence(output);
            check(fonts.embedded_ready&&fonts.ui_family.IndexOf("Manrope",StringComparison.OrdinalIgnoreCase)>=0&&fonts.display_family.IndexOf("Unbounded",StringComparison.OrdinalIgnoreCase)>=0,"The running application loaded the reviewed embedded Manrope and Unbounded families without fallback");
            check(fonts.actual_regular_family.IndexOf("Manrope",StringComparison.OrdinalIgnoreCase)>=0&&fonts.actual_bold_family.IndexOf("Manrope",StringComparison.OrdinalIgnoreCase)>=0,"Actual UI Font instances use embedded Manrope for regular and bold text");
            check(fonts.resources.Count==4,"All four reviewed static TTF files are embedded in the native executable");
            Cursor.Position=new Point(1913,1073);
            main.Bounds=new Rectangle(0,0,1920,1080);main.ApplyLayout();main.Activate();Pump(240);
            Capture(main.Bounds,Path.Combine(output,"01_main1920.png"),captures,"native desktop screenshot");
            CheckMainLayout(main,check);
            main.Bounds=new Rectangle(0,0,1366,768);main.ApplyLayout();Pump(160);
            Capture(main.Bounds,Path.Combine(output,"02_main1366.png"),captures,"native desktop screenshot");
            CheckMainLayout(main,check);
            CheckCatalogInput(main,output,check);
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
            CaptureNavigationActivity(main,output,captures,check);
            var receipt=new{schema="pianino-native-neon-review-v2",status="PASS_NATIVE_REVIEW_CAPTURE",native_windows=true,scope="Approval prototype, not a released application",date_utc=DateTime.UtcNow.ToString("o"),dpi=main.DeviceDpi,screens=captures,checks=checks,fonts=fonts,animation_receipt="animation-sequence.json",backend_connected=false,game_started=false,input_injection=false,update_channel_changed=false,notes="Native WinForms and native GDI+ renderer. Navigation sequence consists of actual desktop crops after application state updates; no generated or reconstructed frames. Game-background illustrations, if later produced locally, are separately labelled composites; they are not CI game screenshots."};
            WriteJson(Path.Combine(output,"design-review.json"),receipt);
            Console.WriteLine("Native design review captured: "+captures.Count+" images, "+checks.Count+" checks.");
        }

        private static FontEvidence CaptureFontEvidence(string output)
        {
            var evidence=new FontEvidence{embedded_ready=DesignTheme.EmbeddedFontsReady,ui_family=DesignTheme.UiFontFamilyName,display_family=DesignTheme.DisplayFontFamilyName,loading_report=DesignTheme.FontLoadingReport};
            using(var regular=DesignTheme.Regular(14))using(var bold=DesignTheme.Bold(14))
            {evidence.actual_regular_family=regular.FontFamily.Name;evidence.actual_bold_family=bold.FontFamily.Name;}
            var assembly=Assembly.GetExecutingAssembly();
            foreach(var name in assembly.GetManifestResourceNames().Where(n=>n.EndsWith(".ttf",StringComparison.OrdinalIgnoreCase)).OrderBy(n=>n))
            using(var stream=assembly.GetManifestResourceStream(name))using(var sha=SHA256.Create())
            {if(stream==null)throw new InvalidOperationException("Missing embedded font: "+name);evidence.resources.Add(new{name=name,bytes=stream.Length,sha256=Hex(sha.ComputeHash(stream))});}
            WriteJson(Path.Combine(output,"embedded-fonts.json"),evidence);return evidence;
        }

        private static void CaptureNavigationActivity(StudioReviewForm main,string output,List<object> captures,Action<bool,string> check)
        {
            var states=new List<object>();
            Action<string> remember=name=>{states.Add(new{step=name,state=main.CaptureNavigationSnapshot()});WriteJson(Path.Combine(output,"navigation-state-review.json"),new{snapshots=states});};
            main.SetEmpty(false);main.SetGameManual();main.Bounds=new Rectangle(0,0,1920,1080);main.ApplyLayout();main.Show();main.Activate();main.ReducedMotion=false;
            main.SelectSection(NavigationSection.MidiCatalog);
            var first=main.BeginDemoPlayback(NavigationSection.MidiCatalog,"Interstellar");main.AnimationPhase=.22;Pump(160);
            check(main.Activity.SessionId==first&&main.Activity.Status==PlaybackActivityStatus.Playing&&main.Activity.Origin==NavigationSection.MidiCatalog,"Beginning catalog playback records its session and source section");
            remember("catalog-playing");
            Capture(main.Bounds,Path.Combine(output,"15_catalog_playing.png"),captures,"native desktop screenshot of playback initiated in the MIDI catalog");
            var navigationBounds=main.NavigationCaptureBounds;var itemBounds=NavigationGeometry(main);
            main.SelectSection(NavigationSection.Studio);Pump(130);
            check(main.SelectedSection==NavigationSection.Studio&&main.Activity.SessionId==first&&main.Activity.Origin==NavigationSection.MidiCatalog&&main.Activity.Status==PlaybackActivityStatus.Playing,"Navigation to Studio preserves the original catalog playback session and source badge");
            check(main.PlaybackSourceText.IndexOf("Каталог MIDI",StringComparison.OrdinalIgnoreCase)>=0&&main.PlaybackSourceText.IndexOf("Interstellar",StringComparison.OrdinalIgnoreCase)>=0,"The persistent playback source caption identifies both the catalog and composition");
            remember("studio-with-catalog-origin");
            Capture(main.Bounds,Path.Combine(output,"16_main_playing_from_catalog.png"),captures,"native desktop screenshot after navigating away from the playback source");
            main.SetDemoBackgroundTask(NavigationSection.YouTubeMidi,"Анализ",42);Pump(120);
            check(main.Activity.SessionId==first&&main.Activity.Origin==NavigationSection.MidiCatalog&&main.Activity.Status==PlaybackActivityStatus.Playing&&main.CaptureNavigationSnapshot().Rows.Single(row=>row.Section==NavigationSection.YouTubeMidi.ToString()).BackgroundTaskVisible,"A separate background-status example does not alter the music session source or status");
            remember("independent-background-status");
            Capture(main.Bounds,Path.Combine(output,"21_background_status.png"),captures,"native desktop screenshot of the independent visual background-status example; no conversion backend is connected");
            main.ClearDemoBackgroundTask(NavigationSection.YouTubeMidi);
            check(main.Activity.SessionId==first&&main.Activity.Origin==NavigationSection.MidiCatalog&&main.Activity.Status==PlaybackActivityStatus.Playing&&main.CaptureNavigationSnapshot().Rows.All(row=>!row.BackgroundTaskVisible),"Clearing a background-status example leaves the MIDI playback session active");
            bool allRoutesRetainSource=true;
            foreach(NavigationSection destination in Enum.GetValues(typeof(NavigationSection)))
            {
                main.SelectSection(destination);var snapshot=main.CaptureNavigationSnapshot();
                allRoutesRetainSource=allRoutesRetainSource&&main.SelectedSection==destination&&main.Activity.SessionId==first&&main.Activity.Origin==NavigationSection.MidiCatalog&&main.Activity.Status==PlaybackActivityStatus.Playing&&snapshot.Rows.Count(row=>row.PlaybackBadgeVisible)==1&&snapshot.Rows.Single(row=>row.PlaybackBadgeVisible).Section==NavigationSection.MidiCatalog.ToString();
                remember("navigate-"+destination);
            }
            check(allRoutesRetainSource,"All eight navigation destinations preserve one source badge and the same playback session");
            main.SelectSection(NavigationSection.Studio);
            main.AnimationPhase=null;double movingFrom=main.DisplayedAnimationPhase;Pump(240);
            check(main.NavigationAnimationRunning&&PhaseDistance(movingFrom,main.DisplayedAnimationPhase)>.02,"The live native navigation timer advances the playing activity phase");
            check(main.SetDemoPlaybackStatus(first,PlaybackActivityStatus.Paused),"The current playback session accepts pause");
            double pausedAt=main.DisplayedAnimationPhase;Pump(240);
            check(!main.NavigationAnimationRunning&&PhaseDistance(pausedAt,main.DisplayedAnimationPhase)<.00001&&main.Activity.Status==PlaybackActivityStatus.Paused,"Pause freezes the animation phase while retaining the current session");
            var startButton=FindButton(main,"StartPlaybackButton");var pauseButton=FindButton(main,"PauseResumeButton");
            WriteJson(Path.Combine(output,"pause-command-review.json"),new{session_id=first.ToString(),start_enabled=startButton.Enabled,start_text=startButton.Text,pause_enabled=pauseButton.Enabled,pause_text=pauseButton.Text,scope="Actual native controls before invoking the sole resume action"});
            check(!startButton.Enabled&&startButton.Text.IndexOf("Продолж",StringComparison.OrdinalIgnoreCase)<0&&startButton.Text.IndexOf("F3",StringComparison.OrdinalIgnoreCase)<0&&pauseButton.Enabled&&pauseButton.Text=="Продолжить · F3"&&Descendants(main).OfType<Button>().Count(b=>b.Visible&&b.Enabled&&b.Text.IndexOf("Продолж",StringComparison.OrdinalIgnoreCase)>=0)==1,"Pause exposes exactly one enabled Resume command while the start action is disabled");
            remember("paused");
            Capture(main.Bounds,Path.Combine(output,"17_main_paused.png"),captures,"native desktop screenshot of a paused source activity");
            pauseButton.PerformClick();
            check(main.Activity.SessionId==first&&main.Activity.Status==PlaybackActivityStatus.Playing&&main.Activity.Origin==NavigationSection.MidiCatalog&&main.Activity.CompositionName=="Interstellar","The real Resume button continues the same catalog session after pause");
            Pump(220);check(main.NavigationAnimationRunning&&PhaseDistance(pausedAt,main.DisplayedAnimationPhase)>.02,"Resuming playback restarts the live native animation");
            var second=main.BeginDemoPlayback(NavigationSection.NotesCatalog,"Experience");
            bool rejectedOld=!main.SetDemoPlaybackStatus(first,PlaybackActivityStatus.Paused)&&!main.SetDemoPlaybackStatus(first,PlaybackActivityStatus.Error,"Позднее событие старого сеанса")&&!main.SetDemoPlaybackStatus(first,PlaybackActivityStatus.Stopped);
            check(rejectedOld&&main.Activity.SessionId==second&&main.Activity.Origin==NavigationSection.NotesCatalog&&main.Activity.CompositionName=="Experience"&&main.Activity.Status==PlaybackActivityStatus.Playing,"Late pause error and stop events from the previous session cannot alter the new source activity");
            remember("stale-events-rejected");
            check(main.SetDemoPlaybackStatus(second,PlaybackActivityStatus.Stopped),"The current source session accepts an explicit stop");
            check(main.Activity.Status==PlaybackActivityStatus.Stopped&&!main.Activity.IsActive&&!main.Activity.Origin.HasValue&&!main.NavigationAnimationRunning,"Stopping clears the source badge and animation");
            check(!main.SetDemoPlaybackStatus(second,PlaybackActivityStatus.Playing)&&main.Activity.Status==PlaybackActivityStatus.Stopped,"A late playing event cannot resurrect a stopped session");
            remember("stopped");
            var failed=main.BeginDemoPlayback(NavigationSection.MidiCatalog,"Interstellar");
            check(main.SetDemoPlaybackStatus(failed,PlaybackActivityStatus.Error,"MIDI-файл недоступен. Выберите его заново."),"The current source session accepts an explicit error state");
            Pump(140);
            check(main.Activity.Status==PlaybackActivityStatus.Error&&!main.NavigationAnimationRunning&&!string.IsNullOrEmpty(main.Activity.ErrorText)&&main.Activity.Origin==NavigationSection.MidiCatalog,"An error retains its source and explanation without a playing animation");
            remember("error");
            Capture(main.Bounds,Path.Combine(output,"18_main_error.png"),captures,"native desktop screenshot of the explicit source error state");
            check(!main.SetDemoPlaybackStatus(failed,PlaybackActivityStatus.Playing),"A terminal error requires a new playback session before playing again");
            main.SetDemoPlaybackStatus(failed,PlaybackActivityStatus.Stopped);
            var reduced=main.BeginDemoPlayback(NavigationSection.MidiCatalog,"Interstellar");main.AnimationPhase=null;main.ReducedMotion=true;
            double reducedAt=main.DisplayedAnimationPhase;Pump(240);
            check(main.Activity.SessionId==reduced&&main.Activity.Status==PlaybackActivityStatus.Playing&&main.Activity.Origin==NavigationSection.MidiCatalog&&!main.NavigationAnimationRunning&&PhaseDistance(reducedAt,main.DisplayedAnimationPhase)<.00001,"Reduced motion removes animation without losing the playing session or source status");
            remember("reduced-motion");
            Capture(main.Bounds,Path.Combine(output,"19_main_reduced_motion.png"),captures,"native desktop screenshot of playing status with reduced motion enabled");
            main.ReducedMotion=false;Pump(220);
            check(main.NavigationAnimationRunning&&main.Activity.SessionId==reduced&&PhaseDistance(reducedAt,main.DisplayedAnimationPhase)>.02,"Disabling reduced motion resumes animation without replacing the session");
            main.SelectSection(NavigationSection.MidiCatalog);main.SetDemoPlaybackStatus(reduced,PlaybackActivityStatus.WaitingForInput);double waitingAt=main.DisplayedAnimationPhase;Pump(220);
            check(main.Activity.Status==PlaybackActivityStatus.WaitingForInput&&main.Activity.Origin==NavigationSection.MidiCatalog&&!main.NavigationAnimationRunning&&PhaseDistance(waitingAt,main.DisplayedAnimationPhase)<.00001,"Waiting for manual input preserves the source and freezes the activity motion");
            remember("waiting-for-input");
            Capture(main.Bounds,Path.Combine(output,"20_catalog_waiting.png"),captures,"native desktop screenshot of the manual input waiting state");
            check(main.NavigationCaptureBounds==navigationBounds&&NavigationGeometry(main)==itemBounds,"Playing paused stopped error and waiting states retain the same navigation hit-target positions");
            CaptureNavigationSequence(main,output,check);
            main.SetDemoPlaybackStatus(main.Activity.SessionId,PlaybackActivityStatus.Stopped);main.AnimationPhase=null;main.ReducedMotion=false;
        }

        private static void CaptureNavigationSequence(StudioReviewForm main,string output,Action<bool,string> check)
        {
            const int count=72,fps=12;var frames=new List<NavigationFrame>();
            string directory=Path.Combine(output,"Frames");Directory.CreateDirectory(directory);
            main.Bounds=new Rectangle(0,0,1366,768);main.ApplyLayout();main.Activate();Pump(160);
            main.SelectSection(NavigationSection.MidiCatalog);main.ReducedMotion=false;
            var session=main.BeginDemoPlayback(NavigationSection.MidiCatalog,"Interstellar");main.AnimationPhase=0;
            var expectedBounds=main.NavigationCaptureBounds;string geometry=NavigationGeometry(main);bool stableGeometry=true;
            var watch=Stopwatch.StartNew();Exception failure=null;bool done=false;int index=0;
            using(var timer=new System.Windows.Forms.Timer{Interval=1})
            {
                timer.Tick+=(sender,args)=>
                {
                    timer.Stop();
                    try
                    {
                        if(index==18)main.SelectSection(NavigationSection.Studio);
                        if(index==48)main.SetDemoPlaybackStatus(session,PlaybackActivityStatus.Paused);
                        if(index==60)main.SetDemoPlaybackStatus(session,PlaybackActivityStatus.Stopped);
                        if(index<48)main.AnimationPhase=(index/(fps*1.2))%1.0;
                        main.Refresh();main.Update();Application.DoEvents();DwmFlush();
                        var local=main.NavigationCaptureBounds;var area=main.Bounds;
                        stableGeometry=stableGeometry&&local==expectedBounds&&NavigationGeometry(main)==geometry;
                        string name="Frames/frame-"+index.ToString("D3")+".png",path=Path.Combine(output,name.Replace('/',Path.DirectorySeparatorChar));
                        string navigationHash=CaptureSequenceFrame(area,local,path);
                        frames.Add(new NavigationFrame{index=index,file=name,sha256=FileHash(path),navigation_sha256=navigationHash,width=area.Width,height=area.Height,nominal_time_ms=(int)Math.Round(index*1000.0/fps),captured_elapsed_ms=watch.ElapsedMilliseconds,phase=main.DisplayedAnimationPhase,selected_section=main.SelectedSection.ToString(),status=main.Activity.Status.ToString(),source_section=main.Activity.Origin.HasValue?main.Activity.Origin.Value.ToString():null,session_id=main.Activity.SessionId.ToString(),source_rectangle=new{area.X,area.Y,area.Width,area.Height},navigation_rectangle=new{local.X,local.Y,local.Width,local.Height},state=main.CaptureNavigationSnapshot()});
                        index++;if(index>=count)done=true;else{timer.Interval=Math.Max(1,(int)Math.Round(index*1000.0/fps-watch.ElapsedMilliseconds));timer.Start();}
                    }
                    catch(Exception ex){failure=ex;done=true;}
                };
                timer.Start();while(!done&&watch.ElapsedMilliseconds<20000)Pump(10);timer.Stop();
            }
            if(failure!=null)throw new InvalidOperationException("Native navigation frame capture failed.",failure);
            check(done&&frames.Count==count,"The UI timer captured all 72 real application frames");
            check(stableGeometry&&frames.All(f=>f.width==1366&&f.height==768),"Animation and source-status changes do not move navigation rows or their hit targets");
            check(frames.Take(18).Select(f=>f.navigation_sha256).Distinct().Count()>=6,"Playing animation changes actual captured navigation pixels across fixed phases");
            check(frames.Skip(48).Take(12).All(f=>f.status==PlaybackActivityStatus.Paused.ToString())&&frames.Skip(48).Take(12).Select(f=>f.navigation_sha256).Distinct().Count()==1,"The twelve paused native navigation crops are pixel-identical");
            check(frames.Take(60).All(f=>f.source_section==NavigationSection.MidiCatalog.ToString()&&f.session_id==session.ToString())&&frames.Take(18).All(f=>f.selected_section==NavigationSection.MidiCatalog.ToString())&&frames.Skip(18).All(f=>f.selected_section==NavigationSection.Studio.ToString()),"The actual animation sequence keeps the catalog source through navigation and pause");
            check(frames.Skip(60).All(f=>f.status==PlaybackActivityStatus.Stopped.ToString()&&f.source_section==null)&&frames.Skip(60).Select(f=>f.navigation_sha256).Distinct().Count()==1,"The actual stop action clears the source badge and leaves the navigation static");
            WriteJson(Path.Combine(output,"animation-sequence.json"),new{schema="pianino-native-navigation-sequence-v2",status="PASS_NATIVE_NAVIGATION_SEQUENCE",nominal_fps=fps,duration_ms=count*1000/fps,frames=frames,capture_method="Graphics.CopyFromScreen of the complete actual 1366 x 768 native application after UI timer state updates and DwmFlush",navigation_hash_method="SHA256 of a PNG crop from the same captured bitmap; no control redrawing",phase_driver="Application AnimationPhase review override; the same navigation paint path and controls as interactive playback",generated_or_reconstructed_frames=false,private_inputs_used=false,segments=new[]{new{first=0,last=17,meaning="Catalog playing"},new{first=18,last=47,meaning="Studio selected; catalog remains playback source"},new{first=48,last=59,meaning="Paused; source badge is static"},new{first=60,last=71,meaning="Stopped; source badge cleared"}}});
            Console.WriteLine("Native navigation sequence captured: "+frames.Count+" complete application screenshots at "+fps+" nominal fps.");
        }

        private static string NavigationGeometry(StudioReviewForm main)
        {
            return string.Join(";",Descendants(main).OfType<NavItem>().Select(c=>{var p=main.PointToClient(c.PointToScreen(Point.Empty));return c.Text+":"+p.X+","+p.Y+","+c.Width+","+c.Height;}).OrderBy(s=>s));
        }
        private static IEnumerable<Control> Descendants(Control root)
        {foreach(Control child in root.Controls){yield return child;foreach(var nested in Descendants(child))yield return nested;}}
        private static double PhaseDistance(double left,double right)
        {double distance=Math.Abs(left-right)%1.0;return Math.Min(distance,1.0-distance);}

        private static void CheckCatalogInput(StudioReviewForm main,string output,Action<bool,string> check)
        {
            var diagnostics=new List<object>();var steps=new List<object>();
            string folder=Path.Combine(output,"Diagnostics");Directory.CreateDirectory(folder);
            main.SelectSection(NavigationSection.MidiCatalog);Pump(80);
            var browser=main.Controls.Find("CatalogBrowser",true).OfType<CatalogBrowserControl>().Single();
            if(browser.FindForm()!=main||!browser.Visible||main.Activity.Status!=PlaybackActivityStatus.Stopped)
                throw new InvalidOperationException("Catalog input review requires the visible owned control and a stopped transport.");
            browser.Focus();var initialSession=main.Activity.SessionId;
            Action<string> remember=step=>
            {
                steps.Add(new{step=step,offset=browser.ScrollOffset,session_id=main.Activity.SessionId.ToString(),status=main.Activity.Status.ToString(),composition=main.Activity.CompositionName});
                WriteJson(Path.Combine(output,"catalog-input-review.json"),new{scope="Native messages sent only to the CatalogBrowser HWND owned by this review process",hwnd=browser.Handle.ToInt64(),viewport=new{browser.Width,browser.Height},initial_session_id=initialSession.ToString(),steps=steps,diagnostic_screens=diagnostics});
            };
            Action<Keys> key=value=>{SendMessage(browser.Handle,0x100,new IntPtr((int)value),new IntPtr(1));SendMessage(browser.Handle,0x101,new IntPtr((int)value),new IntPtr(unchecked((int)0xc0000001)));Pump(35);};
            Action<int,int> click=(x,y)=>{SendMessage(browser.Handle,0x201,new IntPtr(1),PackPoint(x,y));SendMessage(browser.Handle,0x202,IntPtr.Zero,PackPoint(x,y));Pump(40);};
            key(Keys.Home);remember("initial-home");
            Point wheelPoint=browser.PointToScreen(new Point(browser.Width/2,browser.Height/2));
            SendMessage(browser.Handle,0x20a,new IntPtr(unchecked(-120<<16)),PackPoint(wheelPoint.X,wheelPoint.Y));Pump(40);
            int wheelOffset=browser.ScrollOffset;remember("mouse-wheel-down");
            key(Keys.Home);int homeOffset=browser.ScrollOffset;remember("home");
            key(Keys.End);int endOffset=browser.ScrollOffset;remember("end");
            Capture(main.Bounds,Path.Combine(folder,"catalog-scrolled-end.png"),diagnostics,"Native desktop screenshot after WM_KEYDOWN End on the owned catalog control");
            key(Keys.Home);
            int scrollX=browser.Width-7;
            SendMessage(browser.Handle,0x201,new IntPtr(1),PackPoint(scrollX,12));
            SendMessage(browser.Handle,0x200,new IntPtr(1),PackPoint(scrollX,browser.Height-5));
            SendMessage(browser.Handle,0x202,IntPtr.Zero,PackPoint(scrollX,browser.Height-5));Pump(40);
            int dragOffset=browser.ScrollOffset;remember("scroll-thumb-drag-bottom");
            check(wheelOffset>0&&homeOffset==0&&endOffset>=wheelOffset&&dragOffset==endOffset&&main.Activity.SessionId==initialSession&&main.Activity.Status==PlaybackActivityStatus.Stopped&&!main.Activity.Origin.HasValue,"Native wheel Home End and scrollbar drag reach the compact catalog boundaries without starting music");
            click(browser.Width*3/4,browser.Height-40);remember("bottom-card-click");
            bool selectedBottom=main.Activity.SessionId!=initialSession&&main.Activity.Status==PlaybackActivityStatus.Playing&&main.Activity.Origin==NavigationSection.MidiCatalog&&main.Activity.CompositionName=="Blinding Lights";
            FindButton(main,"StopPlaybackButton").PerformClick();key(Keys.Home);remember("stop-and-home");
            main.SetEmpty(false);main.SetGameManual();main.ActiveControl=null;Pump(50);
            check(selectedBottom&&browser.ScrollOffset==0&&main.SelectedSection==NavigationSection.Studio&&main.Activity.Status==PlaybackActivityStatus.Stopped&&!main.Activity.Origin.HasValue,"Clicking the visible bottom catalog card selects its matching composition and Stop Home restores the idle Studio");
            remember("restored-studio");
        }
        private static IntPtr PackPoint(int x,int y){return new IntPtr((x&0xffff)|((y&0xffff)<<16));}
        private static string CaptureSequenceFrame(Rectangle area,Rectangle navigationArea,string path)
        {using(var bitmap=new Bitmap(area.Width,area.Height,PixelFormat.Format32bppArgb)){using(var g=Graphics.FromImage(bitmap))g.CopyFromScreen(area.Location,Point.Empty,area.Size,CopyPixelOperation.SourceCopy);bitmap.Save(path,ImageFormat.Png);using(var crop=bitmap.Clone(navigationArea,PixelFormat.Format32bppArgb))using(var stream=new MemoryStream())using(var sha=SHA256.Create()){crop.Save(stream,ImageFormat.Png);return Hex(sha.ComputeHash(stream.ToArray()));}}}
        private static string Hex(byte[] value){return BitConverter.ToString(value).Replace("-","").ToLowerInvariant();}
        private static string FileHash(string path){using(var sha=SHA256.Create())return Hex(sha.ComputeHash(File.ReadAllBytes(path)));}
        private static void WriteJson(string path,object value){File.WriteAllText(path,new JavaScriptSerializer{MaxJsonLength=8000000}.Serialize(value),new UTF8Encoding(false));}

        private sealed class FontEvidence
        {
            public bool embedded_ready{get;set;}public string ui_family{get;set;}public string display_family{get;set;}public string actual_regular_family{get;set;}public string actual_bold_family{get;set;}public object loading_report{get;set;}
            public List<object> resources{get;set;}=new List<object>();
        }
        private sealed class NavigationFrame
        {
            public int index{get;set;}public string file{get;set;}public string sha256{get;set;}public string navigation_sha256{get;set;}public int width{get;set;}public int height{get;set;}public int nominal_time_ms{get;set;}public long captured_elapsed_ms{get;set;}public double phase{get;set;}public string selected_section{get;set;}public string status{get;set;}public string source_section{get;set;}public string session_id{get;set;}public object source_rectangle{get;set;}public object navigation_rectangle{get;set;}public object state{get;set;}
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
        [DllImport("user32.dll",EntryPoint="SendMessageW")]private static extern IntPtr SendMessage(IntPtr hwnd,uint message,IntPtr wParam,IntPtr lParam);
        [DllImport("user32.dll",EntryPoint="GetWindowLongW")]private static extern int GetWindowLong(IntPtr hwnd,int index);
        [DllImport("dwmapi.dll")]private static extern int DwmFlush();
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
