using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using Utilities;
using WindowsInput.Native;

internal static class Performance3187GuiRegressionTests
{
    private const BindingFlags Private=BindingFlags.Instance|BindingFlags.NonPublic;
    private static string output;
    private sealed class Audio:IManualPianoAudio31710
    {
        private readonly object sync=new object();
        private readonly Dictionary<int,int> held=new Dictionary<int,int>();
        private readonly TaskCompletionSource<bool> done=new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        private CancellationTokenRegistration registration;
        private int onCount,disposed;
        internal int HeldCount {get{lock(sync)return held.Count;}}
        internal int OnCount {get{return Volatile.Read(ref onCount);}}
        internal bool Disposed {get{return Volatile.Read(ref disposed)!=0;}}
        public Task Ready {get{return Task.CompletedTask;}}
        public float Volume {get;set;}
        public Task RunAsync(CancellationToken token){registration=token.Register(()=>done.TrySetCanceled());return done.Task;}
        public void NoteOn(int key,int pitch){lock(sync){held.Add(key,pitch);Interlocked.Increment(ref onCount);}}
        public void NoteOff(int key){lock(sync)held.Remove(key);}
        public void Silence(){lock(sync)held.Clear();}
        public void Dispose(){registration.Dispose();Interlocked.Exchange(ref disposed,1);}
    }
    private sealed class RejectInput:IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key){Calls++;throw new InvalidOperationException("Neon Assist local fixture must not inject input");}
        public void KeyUp(VirtualKeyCode key){Calls++;throw new InvalidOperationException("Neon Assist local fixture must not inject input");}
    }
    private static T Field<T>(object target,string name){return (T)target.GetType().GetField(name,Private).GetValue(target);}
    private static void Set(object target,string name,object value){target.GetType().GetField(name,Private).SetValue(target,value);}
    private static object Call(object target,string name,params object[] args)
    {try{return target.GetType().GetMethod(name,Private).Invoke(target,args);}catch(TargetInvocationException e){throw e.InnerException??e;}}
    private static T Named<T>(Control parent,string name) where T:Control
    {return parent.Controls.Find(name,true).OfType<T>().Single();}
    private static void Wait(Func<bool> ready,int timeout=15000)
    {
        var clock=Stopwatch.StartNew();
        while(!ready()){Application.DoEvents();Thread.Sleep(2);if(clock.ElapsedMilliseconds>timeout)throw new TimeoutException("Neon Assist GUI gate timed out");}
        Application.DoEvents();
    }
    private static void Pump(Task task){Wait(()=>task.IsCompleted);task.GetAwaiter().GetResult();}
    private static void Settle(int ms=60)
    {var c=Stopwatch.StartNew();while(c.ElapsedMilliseconds<ms){Application.DoEvents();Thread.Sleep(2);}Application.DoEvents();}
    private static void Send(KeyboardHookTestPlatform platform,Keys key,bool down,uint flags=0)
    {platform.Send(down?0x100:0x101,key,flags).GetAwaiter().GetResult();Application.DoEvents();}
    private static void Fit(Form form,int width,int height)
    {
        var area=Screen.PrimaryScreen.WorkingArea;
        form.ClientSize=new Size(Math.Min(width,area.Width-40),Math.Min(height,area.Height-70));
        form.Location=new Point(area.Left+Math.Max(0,(area.Width-form.Width)/2),area.Top+Math.Max(0,(area.Height-form.Height)/2));
        Settle();
    }
    private static void Contained(Control control,Action<bool,string> check,string name)
    {
        var rect=control.RectangleToScreen(control.ClientRectangle);
        var visible=rect;
        for(Control parent=control.Parent;parent!=null;parent=parent.Parent)
            visible.Intersect(parent.RectangleToScreen(parent.ClientRectangle));
        bool fits=control.Visible&&rect.Width>0&&rect.Height>0&&visible==rect;
        if(!fits)
            Console.WriteLine("GEOMETRY3187 "+name+" bounds="+rect+" visible="+visible+" ancestors="+
                string.Join(" | ",Ancestors(control).Select(c=>c.Name+":"+c.Bounds+":"+c.ClientSize)));
        check(fits,name+" inside native client area");
    }
    private static void ChoiceFits(ComboBox combo,Action<bool,string> check,string name)
    {
        float scale=StudioTheme.DpiScale(combo);
        int arrow=Math.Min(combo.Height,StudioVisuals312.Scale(20,scale));
        int available=combo.ClientSize.Width-arrow-3*StudioVisuals312.Scale(6,scale);
        using(var dc=combo.CreateGraphics())
        {
            int needed=combo.Items.Cast<object>().Max(item=>TextRenderer.MeasureText(dc,combo.GetItemText(item),combo.Font,
                new Size(int.MaxValue,int.MaxValue),TextFormatFlags.SingleLine|TextFormatFlags.NoPrefix).Width);
            check(needed<=available,name+" longest item fits before chevron ("+needed+" / "+available+")");
        }
    }
    private static void NoticeRows(Form dialog,Action<bool,string> check,string name)
    {
        var corner=Named<ComboBox>(dialog,"NoticeCorner3187");
        var duration=Named<NumericUpDown>(dialog,"NoticeSeconds3187");
        check(corner.Parent==duration.Parent&&duration.Top>=corner.Bottom+3,
            name+" position and seconds are separated by "+(duration.Top-corner.Bottom)+" pixels");
        ChoiceFits(corner,check,name+" position");
    }
    private static IEnumerable<Control> Ancestors(Control control)
    {for(Control c=control;c!=null;c=c.Parent)yield return c;}
    private static void Capture(Form form,string name)
    {
        Settle(120);
        var area=Rectangle.Intersect(form.Bounds,Screen.FromControl(form).Bounds);
        if(area!=form.Bounds)throw new InvalidOperationException("Screenshot would be clipped: "+name);
        using(var image=new Bitmap(area.Width,area.Height,PixelFormat.Format32bppArgb))
        using(var graphics=Graphics.FromImage(image))
        {graphics.CopyFromScreen(area.Location,Point.Empty,area.Size);image.Save(Path.Combine(output,name),ImageFormat.Png);}
    }
    private static SongDocument Song()
    {
        var notes=new List<TimedNoteEvent>();
        int[] pitches={36,40,43,48,52,55,60,64};
        for(int i=0;i<32;i++)
        {
            int pitch=pitches[i%pitches.Length];char key;PianoKeyboardLayout.TryGetCharacter(pitch,out key);
            notes.Add(new TimedNoteEvent{StartMs=i*300,DurationMs=100,Character=key,MidiNoteNumber=pitch,Velocity=100});
        }
        // Keep a valid retained source stream independent of the prepared
        // keyboard chart, including two source channels/tracks and one
        // out-of-range percussion attack. This is a read-only analysis fixture.
        var messages=new List<TimedMidiEvent>();
        for(int i=0;i<notes.Count;i++)
        {
            var n=notes[i];int channel=i%2;
            messages.Add(new TimedMidiEvent{TimeMs=n.StartMs,Status=0x90|channel,Data1=n.MidiNoteNumber,Data2=n.Velocity,TrackIndex=channel});
            messages.Add(new TimedMidiEvent{TimeMs=n.StartMs+n.DurationMs,Status=0x80|channel,Data1=n.MidiNoteNumber,Data2=0,TrackIndex=channel});
        }
        messages.Add(new TimedMidiEvent{TimeMs=50,Status=0x99,Data1=20,Data2=100,TrackIndex=2});
        messages.Add(new TimedMidiEvent{TimeMs=75,Status=0x89,Data1=20,Data2=0,TrackIndex=2});
        return new SongDocument{Notes=SongDocumentCodec.BuildTimedNotation(notes),TimedNotes=notes,
            MidiEvents=messages.OrderBy(m=>m.TimeMs).ToList(),DurationMs=10000,KeyboardAdaptationVersion=1};
    }

    internal static void Run(Action<bool,string> check)
    {
        if(Environment.OSVersion.Platform!=PlatformID.Win32NT||Type.GetType("Mono.Runtime")!=null)
            throw new InvalidOperationException("Native Windows is required");
        output=Environment.GetEnvironmentVariable("PIANINO_NEON3180_SCREENSHOTS");
        if(string.IsNullOrWhiteSpace(output))throw new InvalidOperationException("Missing native evidence directory");
        Directory.CreateDirectory(output);
        int scale=StudioTheme.TextScalePercent;bool cross=Control.CheckForIllegalCrossThreadCalls;
        var settings=Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var savedSettings=settings.GetType().GetProperties(BindingFlags.Instance|BindingFlags.Public|BindingFlags.DeclaredOnly)
            .Where(p=>p.CanRead&&p.CanWrite&&p.GetIndexParameters().Length==0).ToDictionary(p=>p,p=>p.GetValue(settings,null));
        var oldDocument=Autoplayer.CaptureDocument();var oldSink=Autoplayer.KeyboardSink;
        var reject=new RejectInput();Autoplayer.KeyboardSink=reject;
        string folder=Path.Combine(Environment.GetEnvironmentVariable("PIANINO_SETTINGS_PROFILE"),"performance-gui3187-"+Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(folder);
        try
        {
            Control.CheckForIllegalCrossThreadCalls=true;settings.DraftNotation="";
            settings.StartHotkey="F2";settings.PauseHotkey="F3";settings.StopHotkey="F4";
            GraphicalUserInterface.BackgroundPrefetchDefault=false;GraphicalUserInterface.CatalogPersistenceDefault=false;
            StudioTheme.SetTextScale(100);
            MainSelector(check);
            using(var platform=new KeyboardHookTestPlatform())
            using(var hook=new GlobalKeyboardHook(platform))
            {
                check(hook.IsInstalled,"production hook path on controlled delivery platform");
                foreach(int percent in new[]{100,125})
                {
                    StudioTheme.SetTextScale(percent);
                    using(var font=new Font("Segoe UI",10f*percent/100f))
                    {
                        Calibration(hook,platform,font,percent,check);
                        Player(hook,platform,font,percent,folder,check);
                        PracticePlayer(hook,platform,font,percent,folder,check);
                    }
                }
            }
            check(reject.Calls==0,"all new local GUI operations sent zero Windows keyboard events");
        }
        finally
        {
            foreach(Form f in Application.OpenForms.Cast<Form>().ToArray()){f.Close();f.Dispose();}
            Application.DoEvents();Autoplayer.RestoreDocument(oldDocument);Autoplayer.KeyboardSink=oldSink;
            foreach(var pair in savedSettings)pair.Key.SetValue(settings,pair.Value,null);
            StudioTheme.SetTextScale(scale);Control.CheckForIllegalCrossThreadCalls=cross;
            if(Directory.Exists(folder))Directory.Delete(folder,true);
        }
    }

    private static void MainSelector(Action<bool,string> check)
    {
        using(var form=new GraphicalUserInterface())
        {
            Set(form,"onlineAutomaticEnabled",false);
            Field<GlobalKeyboardHook>(form,"gkh").Dispose();
            form.Show();Fit(form,1008,601);
            var windows=new ShortcutTestWindows{Main=form.Handle,ForegroundWindow=form.Handle};
            form.PlaybackWindows=windows;
            Autoplayer.RestoreDocument(Song());Set(form,"documentGeneration",Field<int>(form,"documentGeneration")+1);
            form.UpdateEverything();Call(form,"SetDocumentBusyControls");Settle();
            var destination=Named<StudioSegment3180>(form,"NeonDestination3180");
            var mode=Named<StudioSegment3180>(form,"NeonMode3180");
            destination.SelectItem(0);mode.SelectItem(2);
            check(mode.SelectedIndex==2&&mode.AccessibleDescription=="Assist","third transport choice is a real selection");
            InspectSetup(form,true,check);
            check(form.NeonActivePlaybackOwner3180==null&&Application.OpenForms.Cast<Form>().Count(f=>f.Name=="PerformanceSetup3187")==0,
                "game analysis cannot silently fall back to ordinary automatic playback");
            destination.SelectItem(1);
            foreach(int percent in new[]{100,125})
            {
                StudioTheme.SetTextScale(percent);StudioTheme.Apply(form);Call(form,"ApplyStudioDensity39");Settle();
                Contained(mode,check,percent+"% main Assist segment");
                check(!mode.Bounds.IntersectsWith(destination.Bounds),"three-way method selector does not overlap destination");
                Capture(form,"performance3187-main-"+percent+".png");
            }
            InspectSetup(form,false,check);
            NotificationPolicy(form,check);
            form.Close();Settle();
        }
    }

    private static void InspectSetup(GraphicalUserInterface form,bool game,Action<bool,string> check)
    {
        // A modal watcher may pump WinForms messages to capture evidence.
        // Stop it BEFORE entering any nested message loop, and close the
        // exact owned dialog in finally. No repeated successful assertions
        // from reentrant Tick callbacks.
        Form setup=null;Exception modalError=null;bool analyzed=false;int inspections=0;
        using(var close=new System.Windows.Forms.Timer{Interval=50})
        {
            var limit=Stopwatch.StartNew();
            close.Tick+=(s,e)=>
            {
                try
                {
                    setup=Application.OpenForms.Cast<Form>().FirstOrDefault(f=>f.Name=="PerformanceSetup3187");
                    if(setup==null){if(limit.ElapsedMilliseconds>15000)close.Stop();return;}
                    var detail=Named<TextBox>(setup,"PerformanceAnalysis3187");
                    if(!detail.Text.Contains("Ваша партия:")&&limit.ElapsedMilliseconds<15000)return;
                    close.Stop();inspections++;
                    try
                    {
                        analyzed=detail.Text.Contains("Ваша партия:")&&detail.Text.Contains("Игровой план:");
                        check(detail.Text.Contains("Сохранённый MIDI-поток до клавиатурной проекции")&&
                            detail.Text.Contains("Атак: 33")&&detail.Text.Contains("Дорожки/каналы: 3")&&
                            detail.Text.Contains("ноты вне диапазона: 1")&&detail.Text.Contains("канал 10: 1"),
                            "3187 native setup shows actual retained MIDI separately from prepared keyboard projection");
                        var analysis=Field<PerformanceSongAnalysis3187>(form,"performanceAnalysisCache3187");
                        check(analysis!=null&&analysis.Revision==Autoplayer.CurrentDocumentRevision&&
                            analysis.Source.Overall.Attacks==33&&analysis.Notes.Length==32,
                            "3187 read-only source report and projected chart retain independent counts");
                        var sourceBefore=Autoplayer.CaptureDocument().MidiEvents;
                        check(sourceBefore.Count==66&&sourceBefore.Count(m=>(m.Status&0xf0)==0x90&&m.Data2>0)==33,
                            "3187 original channel messages remain intact after analysis");
                        Fit(setup,980,620);
                        var play=Named<Button>(setup,"PerformancePlayLocal3187");
                        Contained(play,check,"setup local start");
                        Contained(Named<ComboBox>(setup,"PerformanceLevel3187"),check,"setup difficulty");
                        check(!game||!play.Enabled,"game analysis without a selected external target cannot launch either automatic or local output");
                        var reportTabs=Named<StudioSegment3180>(setup,"PerformanceReportTabs3187");
                        Contained(reportTabs,check,"report tabs contained");Contained(detail,check,"report surface contained");
                        check(Named<ComboBox>(setup,"PerformanceLevel3187") is StudioComboBox,"difficulty uses the shared Neon combo");
                        ChoiceFits(Named<ComboBox>(setup,"PerformanceLevel3187"),check,"setup difficulty");
                        Capture(setup,game?"performance3187-game-analysis.png":"performance3187-setup.png");
                        reportTabs.SelectItem(1);Settle();
                        check(detail.Text.Contains("Сохранённый MIDI-поток до клавиатурной проекции")&&detail.Text.Contains("Дорожка 0 / канал 1"),
                            "MIDI page shows original track details, not just overview");
                        if(!game)Capture(setup,"performance3187-midi.png");
                        reportTabs.SelectItem(2);Settle();
                        check(detail.Text.Contains("УСЛОВИЯ ЗАПУСКА")&&detail.Text.Contains("Игровой план:"),"launch constraints have their own visible page");
                        if(!game)Capture(setup,"performance3187-launch.png");
                        reportTabs.SelectItem(0);Settle();
                        check(detail.Text.Contains("Ваша партия:"),"overview restored through real segment");
                        var tempos=setup.Controls.Find("PerformanceTrainingTempo3187",true).OfType<ComboBox>().ToArray();
                        check(game?tempos.Length==0:tempos.Length==1,"training tempo exists only in local setup");
                        if(!game)
                        {
                            var tempo=tempos.Single();
                            check(tempo.SelectedIndex==0&&tempo.Items.Count==4,"local tempo defaults to unchanged 100 percent");
                            Contained(tempo,check,"local tempo selector");
                            ChoiceFits(tempo,check,"all local tempos including 100%");
                            tempo.SelectedIndex=3;
                            Wait(()=>detail.Text.Contains("Темп исполнения: 50%"));
                            check(detail.Text.Contains("тренировка без рейтинга")&&detail.Text.Contains("Атак: 33")&&
                                !detail.Text.Contains("Игровой план:"),"50 percent recomputes local report and leaves original MIDI statistics intact");
                            check(ReferenceEquals(analysis,Field<PerformanceSongAnalysis3187>(form,"performanceAnalysisCache3187")),
                                "tempo changes reuse the unchanged base analysis cache");
                            Capture(setup,"performance3187-practice-setup.png");
                            Fit(setup,660,460);Contained(tempo,check,"narrow local tempo selector");
                            Contained(play,check,"narrow local play action");
                            tempo.SelectedIndex=0;Wait(()=>detail.Text.Contains("Темп исполнения: 100%"));
                            ChoiceFits(tempo,check,"narrow 100% tempo");
                            Contained(detail,check,"compact analysis surface");
                            check(detail.ClientSize.Height>=2*detail.Font.Height,"compact report shows at least two full lines");
                            Capture(setup,"performance3187-setup-compact.png");
                            check(detail.Text.Contains("Игровой план:")&&!detail.Text.Contains("тренировка без рейтинга"),
                                "100 percent restores original report without stale practice result");
                        }
                    }
                    finally{setup.Close();}
                }
                catch(Exception error){modalError=error;close.Stop();if(setup!=null&&!setup.IsDisposed)setup.Close();}
            };
            close.Start();
            Pump(form.StartNeonPlayback3180Async());
            close.Stop();
        }
        if(modalError!=null)throw modalError;
        check(inspections==1&&analyzed&&setup!=null&&form.NeonActivePlaybackOwner3180==null,
            "owned configuration analyzed exactly once and returned without starting autoplay");
    }

    private static void NotificationPolicy(GraphicalUserInterface form,Action<bool,string> check)
    {
        var pref=Field<NeonUiPreference3180>(form,"neonPreference3180");
        var toast=Named<Control>(form,"NeonToast3185");
        var center=Named<Control>(form,"NeonNotificationCenter3185");
        var bell=Named<Button>(form,"NeonNotifications3185");
        var close=Named<Button>(form,"NeonNotificationClose3185");
        var list=Named<ListBox>(form,"NeonNotificationList3185");
        var transport=Named<Control>(form,"NeonGlobalTransport3180");
        var header=Named<Control>(form,"NeonHeader3180");
        var shell=Field<Panel>(form,"neonShell3180");
        var fixedBounds=new[]{transport.Bounds,header.Bounds,bell.Bounds};
        Set(form,"neonActiveToast3185",null);Call(form,"RefreshNeonToastVisibility3185");
        for(int i=0;i<50;i++)
        {
            Call(form,"RecordNeonNotification3185","Студия","Загружена композиция "+i,false,false);
            Call(form,"RecordNeonNotification3185","Студия","Выбрана композиция "+i,false,false);
        }
        check(Field<object>(form,"neonActiveToast3185")==null&&!toast.Visible,"50 load/switch cycles produce no default routine toast");
        bell.PerformClick();Settle();
        check(!list.Items.Cast<object>().Any(x=>x.ToString().Contains("композиция ")),
            "routine composition status is not copied into default history");
        if(center.Visible)close.PerformClick();
        // Open the actual settings form using the real bell menu. This watcher
        // stops before pumping just like the setup fixture.
        for(int percent=100;percent<=125;percent+=25)
        {
            StudioTheme.SetTextScale(percent);StudioTheme.Apply(form);Call(form,"ApplyStudioDensity39");Settle();
            Form dialog=null;Exception error=null;int count=0;
            using(var timer=new System.Windows.Forms.Timer{Interval=50})
            {
                timer.Tick+=(s,e)=>
                {
                    dialog=Application.OpenForms.Cast<Form>().FirstOrDefault(f=>f.Name=="NeonNotificationSettings3187");
                    if(dialog==null)return;
                    timer.Stop();count++;
                    try
                    {
                        Fit(dialog,800,620);
                        Contained(Named<Button>(dialog,"NoticeSave3187"),check,percent+"% notice settings save");
                        Contained(Named<ComboBox>(dialog,"NoticeCorner3187"),check,percent+"% notice position");
                        check(!Named<CheckBox>(dialog,"NoticeHistory3187_1").Enabled,"active update history cannot be disabled");
                        check(Named<CheckBox>(dialog,"NoticePopup3187_3") is NeonToggle3187&&Named<ComboBox>(dialog,"NoticeCorner3187") is StudioComboBox,
                            "notification choices use the shared Neon controls");
                        Contained(Named<CheckBox>(dialog,"NoticeHistory3187_7"),check,percent+"% final category visible without scrolling");
                        Contained(Named<NumericUpDown>(dialog,"NoticeSeconds3187"),check,percent+"% notice duration visible");
                        NoticeRows(dialog,check,percent+"% normal");
                        Capture(dialog,"performance3187-notices-"+percent+".png");
                        Fit(dialog,560,490);
                        NoticeRows(dialog,check,percent+"% compact");
                        Contained(Named<Button>(dialog,"NoticeSave3187"),check,percent+"% compact save stays pinned");
                        var seconds=Named<NumericUpDown>(dialog,"NoticeSeconds3187");
                        var panel=(Panel)seconds.Parent.Parent;
                        panel.ScrollControlIntoView(seconds);Settle();
                        Contained(seconds,check,percent+"% compact duration reachable");
                        Contained(Named<ComboBox>(dialog,"NoticeCorner3187"),check,percent+"% compact position reachable");
                        Capture(dialog,"performance3187-notices-compact-"+percent+".png");
                        panel.AutoScrollPosition=Point.Empty;Settle();
                        Fit(dialog,800,620);
                        Named<CheckBox>(dialog,"NoticePopup3187_3").Checked=true;
                        Named<CheckBox>(dialog,"NoticeHistory3187_3").Checked=false;
                        Named<ComboBox>(dialog,"NoticeCorner3187").SelectedIndex=percent==100?0:3;
                        Named<NumericUpDown>(dialog,"NoticeSeconds3187").Value=9;
                        Named<Button>(dialog,"NoticeSave3187").PerformClick();
                    }
                    catch(Exception failure){error=failure;dialog.Close();}
                };
                timer.Start();
                bell.ContextMenuStrip.Items[0].PerformClick();
                timer.Stop();
            }
            if(error!=null)throw error;
            check(count==1&&(pref.NoticePopupMask3187&8)!=0&&(pref.NoticeHistoryMask3187&8)==0&&pref.NoticeSeconds3187==9,
                "notification preferences applied by real controls");
        }
        string savedPath=(string)form.GetType().GetProperty("NeonPreferencePath3180",Private).GetValue(form,null);
        var persisted=new System.Web.Script.Serialization.JavaScriptSerializer().Deserialize<NeonUiPreference3180>(File.ReadAllText(savedPath));
        check(persisted.NoticeCorner3187==3&&persisted.NoticeSeconds3187==9&&(persisted.NoticePopupMask3187&8)!=0,
            "notification settings persist in the existing preference file");
        fixedBounds=new[]{transport.Bounds,header.Bounds,bell.Bounds};
        for(int corner=0;corner<4;corner++)
        {
            pref.NoticeCorner3187=corner;Call(form,"ArrangeNeonNotifications3185");
            var r=toast.Bounds;
            bool vertical=corner<2?r.Top>=header.Bottom:r.Bottom<=transport.Top;
            bool horizontal=(corner&1)==0?r.Right>shell.ClientSize.Width/2:r.Left<shell.ClientSize.Width/2;
            check(vertical&&horizontal&&shell.ClientRectangle.Contains(r)&&!r.IntersectsWith(transport.Bounds),
                "notification corner "+corner+" is contained above the pinned transport");
        }
        pref.NoticeCorner3187=0;Call(form,"ArrangeNeonNotifications3185");
        Set(form,"neonActiveToast3185",null);
        Call(form,"RecordNeonNotification3185","Студия","Загружена композиция · всплывающее только",false,false);
        var first=Field<object>(form,"neonActiveToast3185");
        Call(form,"RecordNeonNotification3185","Студия","Загружена композиция · всплывающее только",false,false);
        check(first!=null&&ReferenceEquals(first,Field<object>(form,"neonActiveToast3185")),
            "popup-only duplicate does not create a replacement toast");
        check(fixedBounds.SequenceEqual(new[]{transport.Bounds,header.Bounds,bell.Bounds}),"toast policy does not move player or header");
        bell.PerformClick();Settle();
        check(!list.Items.Cast<object>().Any(x=>x.ToString().Contains("всплывающее только")),"popup-only event never enters history");
        if(center.Visible)close.PerformClick();
        // Restore default masks for remaining independent fixtures.
        pref.NoticePopupMask3187=7;pref.NoticeHistoryMask3187=135;pref.NoticeCorner3187=0;pref.NoticeSeconds3187=5;
        Call(form,"SaveNeonPreference3180");Call(form,"ArrangeNeonNotifications3185");
    }

    private static void Calibration(GlobalKeyboardHook hook,KeyboardHookTestPlatform platform,Font font,int percent,Action<bool,string> check)
    {
        long ticks=Stopwatch.Frequency*100;IntPtr target=IntPtr.Zero;
        using(var form=new PerformanceCalibrationForm3187(hook,font,()=>target,()=>Interlocked.Read(ref ticks)))
        {
            form.Show();target=form.Handle;Fit(form,680,390);
            var start=Named<Button>(form,"PerformanceCalibrationStart3187");
            var save=Named<Button>(form,"PerformanceCalibrationSave3187");
            Contained(start,check,percent+"% calibration start");Contained(save,check,percent+"% calibration save");
            Fit(form,500,355);Contained(start,check,percent+"% narrow calibration start");Contained(save,check,percent+"% narrow calibration save");
            Fit(form,680,390);
            check(!save.Enabled,"no profile can be accepted before test");
            start.PerformClick();Settle();
            long origin=Field<long>(form,"origin");
            var groups=PerformanceTimeline3187.Exercise();
            for(int i=0;i<groups.Length;i++)
            {
                var group=groups[i];
                Interlocked.Exchange(ref ticks,origin+(long)((group.Time+20)*Stopwatch.Frequency/1000.0));
                if(group.Notes[0].Modifier==1)Send(platform,Keys.LShiftKey,true);
                foreach(var n in group.Notes)Send(platform,(Keys)n.Key,true);
                foreach(var n in group.Notes)Send(platform,(Keys)n.Key,false);
                if(group.Notes[0].Modifier==1)Send(platform,Keys.LShiftKey,false);
                if(i==2)
                {
                    Settle();
                    var cues=Named<Control>(form,"PerformanceCue3187");
                    var measured=cues.GetType().GetProperty("LabelsFit3187",Private);
                    check((bool)measured.GetValue(cues,null),percent+"% calibration title and all five rows fit their actual font");
                    Capture(form,"performance3187-calibration-"+percent+".png");
                    Fit(form,500,355);
                    check((bool)measured.GetValue(cues,null),percent+"% compact calibration maintains full cue height");
                    Fit(form,680,390);
                }
            }
            var run=Field<CalibrationRun3187>(form,"run");
            Interlocked.Exchange(ref ticks,origin+(long)((run.EndMs+500)*Stopwatch.Frequency/1000.0));
            Wait(()=>save.Enabled);
            var record=form.Result;
            check(record!=null&&record.Correct==record.Total&&record.NotesPerSecond==8&&record.ChordKeys>=2,
                percent+"% full GUI calibration receives real hook edge route with exact test clock");
            check(Math.Abs(record.TimingOffsetMs-20)<1,"calibration offset comes from delivered physical edges");
            start.PerformClick();Settle();target=IntPtr.Zero;
            Wait(()=>start.Enabled&&!save.Enabled);
            check(form.Result==null,"retest losing foreground cannot replace profile");
            form.Close();Settle();
        }
    }

    private static PerformanceAssignment3187[] Chart()
    {
        return new[]{
            new PerformanceAssignment3187(new PerformanceNote3187(1,36,(int)Keys.D1,0,0,100,100,1),NoteOwner3187.User),
            new PerformanceAssignment3187(new PerformanceNote3187(2,40,(int)Keys.D3,0,2,100,400,1),NoteOwner3187.Program),
            new PerformanceAssignment3187(new PerformanceNote3187(3,38,(int)Keys.D2,0,1,700,70,1),NoteOwner3187.User)};
    }
    private static void PracticePlayer(GlobalKeyboardHook hook,KeyboardHookTestPlatform platform,Font font,int percent,string folder,Action<bool,string> check)
    {
        long wall=0;IntPtr target=IntPtr.Zero;var original=Chart();
        var scaled=PerformanceTrainingTempo3187.Scale(original.Select(a=>a.Note).ToArray(),50,CancellationToken.None);
        var chart=scaled.Select((n,i)=>new PerformanceAssignment3187(n,original[i].Owner)).ToArray();
        var store=new PerformanceHistoryStore3187(Path.Combine(folder,"practice-"+percent));
        var identity=PerformanceChartIdentity3187.Create(chart,2,0);
        Audio audio=null;
        using(var form=new PerformancePlayForm3187(hook,font,()=>target,()=>{audio=new Audio();return audio;},
            chart,0,"Тренировочная композиция","Средний",.5f,CancellationToken.None,store,identity,null,()=>Interlocked.Read(ref wall),50))
        {
            form.Show();target=form.Handle;Fit(form,950,490);
            var start=Named<Button>(form,"PerformanceLiveStart3187");
            var pause=Named<Button>(form,"PerformanceLivePause3187");
            var status=Named<Label>(form,"PerformanceLiveStatus3187");
            var score=Named<Label>(form,"PerformanceLiveScore3187");
            start.PerformClick();Wait(()=>pause.Enabled);
            var transport=Field<AssistLocalTransport3187>(form,"transport");
            Action<long> advance=delta=>
            {
                double position=transport.Capture().Position;
                Interlocked.Add(ref wall,delta);
                Wait(()=>transport.Capture().Position>=Math.Min(transport.Capture().Duration,position+delta)-.01);
            };
            for(int i=0;i<32;i++)advance(100);
            check(audio.HeldCount==1&&transport.Capture().Points.Score==0,"50 percent automatic part uses scaled start");
            Send(platform,Keys.D1,true);Send(platform,Keys.D1,false);
            Wait(()=>score.Text.Contains("SCORE 100"));
            for(int i=0;i<12;i++)advance(100);
            Send(platform,Keys.D2,true);Send(platform,Keys.D2,false);
            Wait(()=>score.Text.Contains("SCORE 200"));
            for(int i=0;i<15&&!transport.Capture().Completed;i++)advance(100);
            Wait(()=>start.Enabled);
            check(status.Text.Contains("Тренировка 50%: без рейтинга")&&store.Load().Recent.Length==0&&store.Load().Records.Length==0,
                "completed slower practice reports scores but cannot write ranked history");
            check(audio.Disposed&&audio.HeldCount==0,"slower practice closes actual audio session");
            Capture(form,"performance3187-practice-"+percent+".png");
            form.Close();Settle();
        }
    }
    private static void Player(GlobalKeyboardHook hook,KeyboardHookTestPlatform platform,Font font,int percent,string folder,Action<bool,string> check)
    {
        long wall=0;IntPtr target=IntPtr.Zero;var chart=Chart();var audio=new List<Audio>();
        var store=new PerformanceHistoryStore3187(Path.Combine(folder,percent.ToString()));
        var identity=PerformanceChartIdentity3187.Create(chart,2,0);
        using(var form=new PerformancePlayForm3187(hook,font,()=>target,()=>{var a=new Audio();audio.Add(a);return a;},
            chart,0,"Тестовая композиция · Neon Assist","Средний",.5f,CancellationToken.None,store,identity,null,()=>Interlocked.Read(ref wall)))
        {
            form.Show();target=form.Handle;Fit(form,950,490);
            var start=Named<Button>(form,"PerformanceLiveStart3187");var pause=Named<Button>(form,"PerformanceLivePause3187");
            var stop=Named<Button>(form,"PerformanceLiveStop3187");var summary=Named<Label>(form,"PerformanceLiveScore3187");
            Contained(start,check,percent+"% local start");Contained(pause,check,percent+"% local pause");Contained(stop,check,percent+"% local stop");
            Contained(Named<Control>(form,"PerformanceLiveOverlay3187"),check,percent+"% live overlay");
            Fit(form,740,420);Contained(Named<Control>(form,"PerformanceLiveOverlay3187"),check,percent+"% narrow live overlay");
            Contained(stop,check,percent+"% narrow live stop");Fit(form,950,490);
            start.PerformClick();Wait(()=>pause.Enabled);
            var transport=Field<AssistLocalTransport3187>(form,"transport");
            Action<long> advance=delta=>
            {
                double position=transport.Capture().Position;
                Interlocked.Add(ref wall,delta);
                Wait(()=>transport.Capture().Position>=Math.Min(transport.Capture().Duration,position+delta)-.01);
            };
            for(int i=0;i<31;i++)advance(100);
            var a=audio.Last();
            check(a.HeldCount==1&&transport.Capture().Points.Score==0,"automatic accompaniment sounds without earning points");
            Send(platform,Keys.D1,true,0x10);Send(platform,Keys.D1,false,0x10);
            check(transport.Capture().Points.Score==0,"injected hook events do not score");
            Send(platform,Keys.D1,true);Send(platform,Keys.D1,true);
            Wait(()=>summary.Text.Contains("SCORE 100"));
            check(transport.Capture().Points.Hits==1&&a.HeldCount==2,"human and automatic voices use one transport; repeat earns no points");
            check(Named<Control>(form,"PerformanceLiveOverlay3187").Height>=160,percent+"% visible performance roll at 950x490");
            Capture(form,"performance3187-live-"+percent+".png");
            var show=Field<CheckBox>(form,"showProgram");show.Checked=false;Settle();
            var frame=Field<PianoManualOverlayFrame31710>(Named<Control>(form,"PerformanceLiveOverlay3187"),"frame");
            check(!frame.Notes.Any(n=>frame.ProgramNotes3187.Contains(n.SourceId)),"auto-note visibility control filters real frame");
            Send(platform,Keys.D1,false);
            target=IntPtr.Zero;Wait(()=>transport.Capture().Paused);
            double frozen=transport.Capture().Position;Interlocked.Add(ref wall,2000);target=form.Handle;Settle();
            check(transport.Capture().Paused&&transport.Capture().Position==frozen&&a.HeldCount==0,"focus return cannot auto-resume or retain sound");
            Capture(form,"performance3187-paused-"+percent+".png");
            pause.PerformClick();Wait(()=>!transport.Capture().Paused);
            for(int i=0;i<6;i++)advance(100);
            Send(platform,Keys.D2,true);Send(platform,Keys.D2,false);
            Wait(()=>summary.Text.Contains("SCORE 200"));
            for(int i=0;i<10&&!transport.Capture().Completed;i++)advance(100);
            Wait(()=>start.Enabled);
            var result=store.Load();
            check(result.Recent.Length==1&&result.Records.Length==1&&result.Recent[0].Score==200&&a.Disposed&&a.HeldCount==0,
                "natural finish closes audio and persists actual performance");
            Capture(form,"performance3187-result-"+percent+".png");
            start.PerformClick();Wait(()=>pause.Enabled);stop.PerformClick();Wait(()=>start.Enabled);
            check(store.Load().Recent.Length==1&&audio.Last().Disposed,"stopped retry does not create record");
            form.Close();Settle();
        }
        using(var history=new PerformanceHistoryForm3187(store.Load(),font))
        {
            history.Show();Fit(history,780,480);
            var list=Named<DataGridView>(history,"PerformanceRecent3187");
            check(list.Rows.Count==1&&Convert.ToInt64(list.Rows[0].Cells[4].Value)==200,"native history uses persisted result");
            check(list.Rows[0].Cells[0].ToolTipText.Contains(":")&&list.Columns[1].DefaultCellStyle.WrapMode==DataGridViewTriState.True&&
                list.Rows[0].Height>=2*(list.DefaultCellStyle.Font??list.Font).Height,percent+"% history retains date and time with wrapped titles");
            Contained(list,check,percent+"% results list");
            Contained(Named<Button>(history,"PerformanceExport3187"),check,percent+"% history export");
            Contained(Named<Button>(history,"PerformanceHistoryClose3187"),check,percent+"% history close");
            Fit(history,520,350);Contained(list,check,percent+"% narrow results list");
            Contained(Named<Button>(history,"PerformanceExport3187"),check,percent+"% narrow history export");
            Contained(Named<Button>(history,"PerformanceHistoryClose3187"),check,percent+"% narrow history close");
            Fit(history,780,480);
            Capture(history,"performance3187-history-"+percent+".png");
            Named<StudioSegment3180>(history,"PerformanceHistoryTabs3187").SelectItem(1);Settle();
            check(Named<DataGridView>(history,"PerformanceRecords3187").Rows.Count==1,"native personal-record tab");
            Fit(history,1100,600);
            Capture(history,"performance3187-records-"+percent+".png");
            history.Close();Settle();
        }
    }
}
