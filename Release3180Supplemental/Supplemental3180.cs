using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using Utilities;
using WindowsInput.Native;

internal static class Supplemental3180
{
    const BindingFlags Instance = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic;
    const string ExpectedApplication = "b7b3616075a9a22ec8895550189c16eee05436acf550201eadeb596a8073e6ca";
    private delegate bool EnumCallback(IntPtr hwnd, IntPtr param);
    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumCallback callback, IntPtr param);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern bool IsWindow(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int count);
    [DllImport("user32.dll", EntryPoint="GetWindowLongW")] private static extern int GetWindowLong(IntPtr hwnd, int index);
    private sealed class NoInput : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Unexpected keyboard output"); }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }
    private static void Require(bool ok, string error) { if (!ok) throw new InvalidOperationException(error); }
    private static string Hash(string path) { using (var stream = File.OpenRead(path)) using (var sha = SHA256.Create()) return BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", "").ToLowerInvariant(); }
    private static void Write(string path, object value)
    {
        var serializer = new JavaScriptSerializer { MaxJsonLength = 16 * 1024 * 1024 };
        File.WriteAllText(path, serializer.Serialize(value) + "\n", new UTF8Encoding(false));
    }
    private static T Field<T>(object target, string name) { return (T)target.GetType().GetField(name, Instance).GetValue(target); }
    private static void Set(object target, string name, object value) { target.GetType().GetField(name, Instance).SetValue(target,value); }
    private static void Call(object target, string name, params object[] args) { target.GetType().GetMethod(name,Instance).Invoke(target,args); }
    private static int VisibleOverlays()
    {
        int count=0; uint own=(uint)Process.GetCurrentProcess().Id;
        EnumWindows((hwnd, param) => {
            uint pid; GetWindowThreadProcessId(hwnd, out pid);
            if(pid!=own || !IsWindowVisible(hwnd)) return true;
            var text=new StringBuilder(512); GetWindowText(hwnd,text,text.Capacity);
            if(text.ToString()=="Pianino \u00b7 \u041e\u0432\u0435\u0440\u043b\u0435\u0439 \u043d\u043e\u0442") count++;
            return true;
        },IntPtr.Zero);
        return count;
    }
    [STAThread]
    private static int Main(string[] args)
    {
        Console.OutputEncoding = new UTF8Encoding(false);
        if(args.Length != 3 || !Environment.UserInteractive || Environment.OSVersion.Platform != PlatformID.Win32NT || Type.GetType("Mono.Runtime") != null) return 2;
        string mode=args[0], corpus=Path.GetFullPath(args[1]), output=Path.GetFullPath(args[2]);
        var result=new Dictionary<string,object> { {"schema","pianino-release-supplemental3180-v1"}, {"mode",mode}, {"passed",false}, {"application_sha256",ExpectedApplication} };
        try
        {
            Require(Hash(typeof(Autoplayer).Assembly.Location)==ExpectedApplication,"Candidate executable differs");
            Require(typeof(Autoplayer).Assembly.GetName().Version.ToString()=="3.18.0.0","Version differs");
            if(mode=="corpus") AuditCorpus(corpus,result);
            else if(mode=="idle") AuditIdle(result);
            else throw new InvalidOperationException("Unknown test mode");
            result["passed"]=true;
        }
        catch(Exception ex)
        {
            result["error_type"]=ex.GetType().Name;
            Console.Error.WriteLine("SUPPLEMENTAL_FAILED: "+ex.GetType().Name);
        }
        Write(output,result);
        Console.WriteLine((bool)result["passed"] ? "SUPPLEMENTAL_PASS" : "SUPPLEMENTAL_FAIL");
        return (bool)result["passed"] ? 0 : 1;
    }

    private static void AuditCorpus(string corpus, Dictionary<string,object> result)
    {
        var files=Directory.GetFiles(corpus,"*.txt").OrderBy(p=>Path.GetFileName(p),StringComparer.Ordinal).ToArray();
        Require(files.Length==128,"Published corpus count differs");
        var rows=new List<object>(); var allPitches=new HashSet<int>(); int invalid=0, midiDocuments=0;
        long sourceNotes=0, preparedNotes=0;
        foreach(string path in files)
        {
            var row=new Dictionary<string,object> { {"sha256",Hash(path)}, {"passed",false} };
            try
            {
                string header; using(var reader=new StreamReader(path,Encoding.UTF8,true)) header=reader.ReadLine();
                SongDocument doc=SongDocumentCodec.Load(path);
                var prepared=SongDocumentCodec.Prepare(doc);
                PlaybackTimeline timeline=PlaybackTimeline.Create(prepared,true,CancellationToken.None);
                var attacks=doc.MidiEvents.Where(m=>(m.Status&0xf0)==0x90 && m.Data2>0).ToArray();
                var pitches=timeline.Voices.Select(v=>v.Event.MidiNoteNumber).ToArray();
                var stored=doc.TimedNotes.Select(n=>n.MidiNoteNumber).ToArray();
                var nativeAttacks=timeline.MidiEvents.Where(m=>(m.Status&0xf0)==0x90 && m.Data2>0).ToArray();
                bool hasMidi=doc.MidiEvents.Count>0;
                row["stored_format"]=header=="Version: 3.2"||header=="Version: 3.0"||header=="Version: 2.2c"?header:"other";
                row["has_stored_midi_messages"]=hasMidi;
                row["stored_midi_events"]=hasMidi?(object)doc.MidiEvents.Count:null;
                row["stored_midi_note_on"]=hasMidi?(object)attacks.Length:null;
                row["stored_midi_pitch_counts"]=hasMidi?(object)attacks.GroupBy(a=>a.Data1).OrderBy(g=>g.Key).ToDictionary(g=>g.Key.ToString(CultureInfo.InvariantCulture),g=>g.Count()):null;
                row["stored_timed_notes"]=stored.Length;
                row["prepared_keyboard_notes"]=pitches.Length;
                row["prepared_pitch_counts"]=pitches.GroupBy(p=>p).OrderBy(g=>g.Key).ToDictionary(g=>g.Key.ToString(CultureInfo.InvariantCulture),g=>g.Count());
                row["prepared_lowest"]=pitches.Length>0?(object)pitches.Min():null;
                row["prepared_highest"]=pitches.Length>0?(object)pitches.Max():null;
                row["reported_skipped"]=doc.KeyboardSkippedNoteCount;
                row["reported_octave_folded"]=doc.KeyboardOctaveFoldedNoteCount;
                row["reported_register_changed"]=doc.KeyboardRegisterChangedNoteCount;
                row["reported_merged_unisons"]=doc.KeyboardMergedUnisonCount;
                row["reported_zero_length"]=doc.KeyboardZeroLengthNoteCount;
                row["custom_mapping_count"]=doc.Mappings.Count;
                bool inRange=pitches.All(p=>{char key;return PianoKeyboardLayout.TryGetCharacter(p,out key);});
                bool physical=timeline.Voices.All(v=>v.Key.NoteToPlay!=VirtualKeyCode.SPACE && SongDocumentCodec.GetMidiNumber(v.Key)==v.Event.MidiNoteNumber);
                double scale=(double)doc.NormalDelayMs/doc.TimingReferenceNormalMs;
                bool retainsMidi=!hasMidi || (timeline.MidiEvents.Count==doc.MidiEvents.Count && attacks.Length==nativeAttacks.Length && prepared.NativeMidiNoteCount==attacks.Length &&
                    doc.MidiEvents.Zip(timeline.MidiEvents,(a,b)=>a.Status==b.Status && a.Data1==b.Data1 && a.Data2==b.Data2 && a.TrackIndex==b.TrackIndex && Math.Abs(a.TimeMs*scale-b.TimeMs)<0.001).All(x=>x));
                bool countPreserved=stored.Length==0 || stored.Length==pitches.Length;
                row["all_prepared_pitches_reachable"]=inRange; row["physical_key_mapping_matches"]=physical;
                row["stored_midi_messages_preserved"]=hasMidi?(object)retainsMidi:null;
                row["prepared_timed_note_count_preserved"]=countPreserved;
                row["passed"]=pitches.Length>0 && inRange && physical && retainsMidi && countPreserved && doc.KeyboardSkippedNoteCount==0 && Hash(path)==(string)row["sha256"];
                if(!(bool)row["passed"]) invalid++;
                if(hasMidi){midiDocuments++;sourceNotes+=attacks.Length;}
                preparedNotes+=pitches.Length; foreach(int p in pitches) allPitches.Add(p);
            }
            catch(Exception e){row["error_type"]=e.GetType().Name;invalid++;}
            rows.Add(row);
        }
        result["files"]=rows; result["file_count"]=files.Length; result["files_failed"]=invalid;
        result["documents_with_stored_midi"]=midiDocuments; result["text_only_documents"]=files.Length-midiDocuments;
        result["stored_midi_attacks_total"]=sourceNotes; result["prepared_keyboard_notes_total"]=preparedNotes;
        result["prepared_pitches"]=allPitches.OrderBy(p=>p).ToArray();
        result["all_61_pitches_covered"]=allPitches.SetEquals(Enumerable.Range(36,61));
        result["original_external_midi_files_available"]=false;
        Require(invalid==0 && midiDocuments==98 && allPitches.SetEquals(Enumerable.Range(36,61)),"Corpus acceptance failed");
    }

    private static void AuditIdle(Dictionary<string,object> result)
    {
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        Application.SetUnhandledExceptionMode(UnhandledExceptionMode.CatchException);
        int errors=0; Application.ThreadException+=(s,e)=>errors++;
        string appRoot=AppDomain.CurrentDomain.BaseDirectory;
        File.WriteAllBytes(Path.Combine(appRoot,"portable.mode"),new byte[0]);
        WorkspaceStorage.Initialize(appRoot);
        GraphicalUserInterface.BackgroundPrefetchDefault=false;
        GraphicalUserInterface.CatalogPersistenceDefault=false;
        var sink=new NoInput(); Autoplayer.KeyboardSink=sink;
        Autoplayer.RestoreDocument(new SongDocument());
        Exception failure=null; bool completed=false;
        using(var context=new ApplicationContext())
        {
            EventHandler begin=null;
            begin=(s,e)=>{
                Application.Idle-=begin;
                try
                {
                    Require(Application.MessageLoop && SynchronizationContext.Current is WindowsFormsSynchronizationContext,"No actual UI message loop");
                    using(var form=new GraphicalUserInterface())
                    {
                        Set(form,"onlineAutomaticEnabled",false);
                        Field<IDisposable>(form,"gkh").Dispose();
                        form.Show(); form.Activate();
                        var startup=Stopwatch.StartNew();
                        while(!form.NeonShellReady3180 && startup.ElapsedMilliseconds<20000){Application.DoEvents();Thread.Sleep(10);}
                        Require(form.NeonShellReady3180,"Main shell did not initialize");
                        Call(form,"ShowManualOverlaySettings31710");
                        var dialog=Field<Form>(form,"manualOverlaySettingsDialog31710");
                        Require(dialog!=null && dialog.Visible,"Settings dialog not visible");
                        dialog.Controls.Find("ShowOverlayButton",true).OfType<Button>().Single().PerformClick();
                        Application.DoEvents();dialog.Close();Application.DoEvents();
                        var overlay=Field<PianoManualOverlayWindow31710>(form,"manualOverlayWindow31710");
                        Require(overlay!=null && overlay.Visible && !overlay.IsDisposed,"Pinned native window missing");
                        IntPtr hwnd=overlay.Handle;
                        Require(Field<object>(form,"manualOverlaySession31710")==null && !Field<bool>(form,"manualOverlayFaulted31710"),"Unexpected session or fault");
                        Require(VisibleOverlays()==1 && (GetWindowLong(hwnd,-20)&0x20)!=0 && (GetWindowLong(hwnd,-20)&0x08000000)!=0,"Wrong window identity or styles");
                        var timer=Field<System.Windows.Forms.Timer>(form,"manualOverlayTimer31710");
                        int ticks=0, observations=0, bad=0; EventHandler observeTick=(sender,args)=>ticks++;timer.Tick+=observeTick;
                        var clock=Stopwatch.StartNew(); long last=-1000;
                        try
                        {
                            while(clock.ElapsedMilliseconds<600000)
                            {
                                Application.DoEvents();
                                if(clock.ElapsedMilliseconds-last>=1000)
                                {
                                    last=clock.ElapsedMilliseconds;observations++;
                                    if(!overlay.Visible || overlay.IsDisposed || !IsWindow(hwnd) || overlay.Handle!=hwnd ||
                                        !ReferenceEquals(overlay,Field<PianoManualOverlayWindow31710>(form,"manualOverlayWindow31710")) ||
                                        VisibleOverlays()!=1 || Field<object>(form,"manualOverlaySession31710")!=null ||
                                        Field<bool>(form,"manualOverlayFaulted31710") || !timer.Enabled ||
                                        (GetWindowLong(hwnd,-20)&0x08000020)!=0x08000020 || sink.Calls!=0 || errors!=0)
                                    {bad++;break;}
                                }
                                Thread.Sleep(20);
                            }
                        }
                        finally {timer.Tick-=observeTick;}
                        result["elapsed_ms"]=clock.ElapsedMilliseconds;result["real_timer_ticks"]=ticks;result["observations"]=observations;
                        result["failed_observations"]=bad;result["ui_errors"]=errors;result["keyboard_output_calls"]=sink.Calls;
                        result["single_hwnd"]=bad==0 && overlay.Handle==hwnd && VisibleOverlays()==1;
                        result["no_composition"]=Field<object>(form,"manualOverlaySession31710")==null;
                        result["actual_desktop_width"]=Screen.PrimaryScreen.Bounds.Width;
                        result["actual_desktop_height"]=Screen.PrimaryScreen.Bounds.Height;
                        using(var g=form.CreateGraphics())result["actual_form_dpi"]=g.DpiX;
                        Require(clock.ElapsedMilliseconds>=600000 && observations>=590 && ticks>=500 && bad==0 && errors==0 && sink.Calls==0,"Ten-minute idle contract failed");
                        Call(form,"HideManualOverlay31710"); Application.DoEvents();
                        Require(!overlay.Visible && VisibleOverlays()==0 && !timer.Enabled,"Explicit hide failed");
                        result["explicit_hide_passed"]=true;
                        form.Dispose();
                        Require(!IsWindow(hwnd),"Overlay handle was not retired");
                        result["window_retired"]=true;
                    }
                    completed=true;
                }
                catch(Exception ex){failure=ex;}
                finally{context.ExitThread();}
            };
            Application.Idle+=begin;
            try{Application.Run(context);}finally{Application.Idle-=begin;}
        }
        if(failure!=null)throw failure;
        Require(completed && errors==0,"Native idle fixture incomplete");
    }
}
