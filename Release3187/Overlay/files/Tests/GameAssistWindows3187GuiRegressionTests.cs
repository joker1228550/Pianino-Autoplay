using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using Utilities;
using WindowsInput.Native;

internal static class GameAssistWindows3187GuiRegressionTests
{
    private static void Wait(Func<bool> ready,int timeout=12000)
    {
        var clock=Stopwatch.StartNew();
        while(!ready()){Application.DoEvents();Thread.Sleep(2);if(clock.ElapsedMilliseconds>timeout)throw new TimeoutException("Native game-assist fixture timed out");}
        Application.DoEvents();
    }
    private static T Pump<T>(Task<T> task){Wait(()=>task.IsCompleted);return task.GetAwaiter().GetResult();}
    private static void Focus(Form f){f.Show();f.Activate();SetForegroundWindow(f.Handle);Wait(()=>PianoManualOverlayNative31710.GetForegroundWindow()==f.Handle);}
    [DllImport("user32.dll")]private static extern bool SetForegroundWindow(IntPtr window);
    private sealed class Sink:IKeyboardSink
    {
        private readonly object sync=new object();private readonly List<Tuple<int,bool>> edges=new List<Tuple<int,bool>>();
        public void KeyDown(VirtualKeyCode k){lock(sync)edges.Add(Tuple.Create((int)k,true));}
        public void KeyUp(VirtualKeyCode k){lock(sync)edges.Add(Tuple.Create((int)k,false));}
        internal Tuple<int,bool>[] Edges(){lock(sync)return edges.ToArray();}
    }
    private static Form Target(string title)
    {
        var area=Screen.PrimaryScreen.WorkingArea;
        return new Form{Text=title,StartPosition=FormStartPosition.Manual,
            Bounds=new Rectangle(area.Left+12,area.Top+12,Math.Min(1200,area.Width-24),Math.Min(800,area.Height-24)),
            BackColor=Color.FromArgb(25,34,48),KeyPreview=true};
    }
    internal static void Run(Action<bool,string> check)
    {
        string evidence=Environment.GetEnvironmentVariable("PIANINO_NEON3180_SCREENSHOTS");
        if(string.IsNullOrEmpty(evidence))throw new InvalidOperationException("Missing evidence directory");
        using(var target=Target("Owned Windows receiver · Neon Assist"))
        using(var foreign=Target("Owned unrelated receiver"))
        using(var hook=new GlobalKeyboardHook())
        {
            Focus(target);Wait(()=>hook.IsInstalled&&hook.CapturePhysicalKeys3187(hook.PhysicalEpoch3187)!=null);
            var seen=new List<Tuple<Keys,bool>>();int physical=0;
            target.KeyDown+=(s,e)=>{if(e.KeyCode==Keys.B)seen.Add(Tuple.Create(e.KeyCode,true));};
            target.KeyUp+=(s,e)=>{if(e.KeyCode==Keys.B)seen.Add(Tuple.Create(e.KeyCode,false));};
            hook.PhysicalKeyChanged31710+=(s,e)=>{if(e.Key==Keys.B)Interlocked.Increment(ref physical);};
            var targetHandle=target.Handle;
            var output=new GameAssistWindowsOutput3187(hook,Autoplayer.KeyboardSink,new PianoManualOverlayTarget31710(targetHandle));
            try
            {
                check(Pump(Task.Run(()=>output.Send(targetHandle.ToInt64(),output.Target.ProcessId,(int)Keys.B,true)))==GameAssistSendResult3187.Sent,
                    "production keyboard sink acknowledged a real owned native receiver down");
                Wait(()=>seen.Any(x=>x.Item2));
                check(Pump(Task.Run(()=>output.Send(targetHandle.ToInt64(),output.Target.ProcessId,(int)Keys.B,false)))==GameAssistSendResult3187.Sent,
                    "production keyboard sink acknowledged the corresponding release");
                Wait(()=>seen.Count>=2);
                check(seen.SequenceEqual(new[]{Tuple.Create(Keys.B,true),Tuple.Create(Keys.B,false)})&&physical==0,
                    "owned native receiver got paired input, injected events did not become physical scores");
                Focus(foreign);int before=seen.Count;
                check(Pump(Task.Run(()=>output.Send(targetHandle.ToInt64(),output.Target.ProcessId,(int)Keys.B,true)))==GameAssistSendResult3187.Rejected,
                    "foreground mismatch prevents native send");
                check(seen.Count==before,"no additional input reached original receiver");
                Focus(target);
            }
            finally
            {
                Focus(target);
                Pump(Task.Run(()=>output.Send(targetHandle.ToInt64(),output.Target.ProcessId,(int)Keys.B,false)));
            }
        }

        // Real external-style overlay/controller and controlled physical
        // delivery + clock, with a recording sink instead of additional OS
        // input. Production launcher separately rejects its own process.
        using(var target=Target("Owned game session receiver"))
        using(var platform=new KeyboardHookTestPlatform())
        using(var hook=new GlobalKeyboardHook(platform))
        {
            hook.HookedKeys.Replace(new[]{Keys.F3,Keys.F4});
            Focus(target);
            var sink=new Sink();long wall=0;
            var chart=new[]{
                new PerformanceAssignment3187(new PerformanceNote3187(1,36,(int)Keys.D1,0,0,100,100,1),NoteOwner3187.User),
                new PerformanceAssignment3187(new PerformanceNote3187(2,38,(int)Keys.D2,0,1,100,500,1),NoteOwner3187.Program)};
            var settings=new PianoManualOverlaySettings31710{Width=.85,Height=.5};
            using(var game=new PerformanceGameForm3187(hook,sink,new PianoManualOverlayTarget31710(target.Handle),chart,0,
                "Проверка игрового оверлея","Средний",Keys.F3,Keys.F4,settings,SystemFonts.MessageBoxFont,CancellationToken.None,()=>Interlocked.Read(ref wall)))
            {
                const BindingFlags flags=BindingFlags.Instance|BindingFlags.NonPublic;
                Func<GameAssistRuntime3187> active=()=> (GameAssistRuntime3187)game.GetType().GetField("runtime",flags).GetValue(game);
                Func<PianoManualOverlayWindow31710> hud=()=> (PianoManualOverlayWindow31710)game.GetType().GetField("overlay",flags).GetValue(game);
                Action<Keys,bool> edge=(key,down)=>{var task=platform.Send(down?0x100:0x101,key);Wait(()=>task.IsCompleted);task.GetAwaiter().GetResult();};
                Action<Keys> tap=key=>{edge(key,true);edge(key,false);};
                game.Show();Focus(target);
                Wait(()=>hud()!=null&&hud().Visible);
                check(active()==null&&sink.Edges().Length==0,"game form waits for explicit focused start");
                tap(Keys.F3);Wait(()=>active()!=null);
                var transport=active();
                Action<long> advance=ms=>{double old=transport.Capture().Position;Interlocked.Add(ref wall,ms);Wait(()=>transport.Capture().Position>=Math.Min(transport.Capture().Duration,old+ms)-.01);};
                for(int i=0;i<31;i++)advance(100);
                check(sink.Edges().SequenceEqual(new[]{Tuple.Create((int)Keys.D2,true)}),"game controller dispatches only the program party");
                edge(Keys.D1,true);Wait(()=>transport.Capture().Points.Hits==1);
                edge(Keys.D1,false);
                check(transport.Capture().Points.Score==100&&PianoManualOverlayNative31710.GetForegroundWindow()==target.Handle,
                    "game controller scores physical input and overlay does not activate");
                Wait(()=>
                {
                    var frame=(PianoManualOverlayFrame31710)typeof(PianoManualOverlayWindow31710)
                        .GetField("lastFrame",flags).GetValue(hud());
                    return frame!=null&&frame.Performance3187!=null&&frame.Performance3187.Score==100&&frame.Performance3187.Combo==1;
                });
                check(true,"game overlay presented the actual updated score and combo before capture");
                using(var bitmap=new Bitmap(hud().Bounds.Width,hud().Bounds.Height,PixelFormat.Format32bppArgb))
                using(var graphics=Graphics.FromImage(bitmap))
                {graphics.CopyFromScreen(hud().Bounds.Location,Point.Empty,hud().Bounds.Size);bitmap.Save(Path.Combine(evidence,"performance3187-game-overlay.png"),ImageFormat.Png);}
                tap(Keys.F3);Wait(()=>transport.Capture().Paused&&!transport.Capture().CleanupPending);
                check(sink.Edges().Last().Equals(Tuple.Create((int)Keys.D2,false)),"game pause releases only program key");
                tap(Keys.F3);Wait(()=>!transport.Capture().Paused);
                tap(Keys.F4);Wait(()=>transport.Capture().Stopped&&!transport.Capture().CleanupPending);
                Wait(()=>!(bool)game.Controls.Find("PerformanceGameStop3187",true).Single().Enabled);
                check(sink.Edges().All(x=>x.Item1==(int)Keys.D2)&&!hud().Visible,"game stop retires automatic input and hides the owned HUD");
                game.Close();Application.DoEvents();
            }
        }
        AdaptiveController(check,evidence);
    }

    private static void AdaptiveController(Action<bool,string> check,string evidence)
    {
        using(var target=Target("Owned adaptive game session receiver"))
        using(var platform=new KeyboardHookTestPlatform())
        using(var hook=new GlobalKeyboardHook(platform))
        {
            hook.HookedKeys.Replace(new[]{Keys.F3,Keys.F4});
            Focus(target);
            var sink=new Sink();long wall=0;long id=0;
            var notes=new List<PerformanceNote3187>();
            for(int phrase=0;phrase<4;phrase++)
                for(int i=0;i<25;i++)
                {
                    int key=(int)Keys.D1+i%8,pitch;
                    if(!PerformanceTimeline3187.TryPitch(key,false,out pitch))throw new InvalidOperationException("Invalid fixture key");
                    notes.Add(new PerformanceNote3187(++id,pitch,key,0,i%8,phrase*10000+i*120,35,1));
                }
            var plan=AdaptivePerformancePlan3187.Create(notes,new PerformanceProfile3187(8,3,90,20,0));
            var safe=GameAssistAdaptivePlan3187.Build(plan,0);
            check(safe.Ready&&safe.CheckedVariants==20,"native adaptive controller receives all prevalidated variants");
            var settings=new PianoManualOverlaySettings31710{Width=.85,Height=.5,LookAheadMs=8000};
            using(var game=new PerformanceGameForm3187(hook,sink,new PianoManualOverlayTarget31710(target.Handle),plan.InitialChart,0,
                "Проверка адаптивного режима","Адаптивный",Keys.F3,Keys.F4,settings,SystemFonts.MessageBoxFont,
                CancellationToken.None,()=>Interlocked.Read(ref wall),safe))
            {
                const BindingFlags flags=BindingFlags.Instance|BindingFlags.NonPublic;
                Func<GameAssistRuntime3187> active=()=> (GameAssistRuntime3187)game.GetType().GetField("runtime",flags).GetValue(game);
                Func<PianoManualOverlayWindow31710> hud=()=> (PianoManualOverlayWindow31710)game.GetType().GetField("overlay",flags).GetValue(game);
                Action<Keys,bool> edge=(key,down)=>{var task=platform.Send(down?0x100:0x101,key);Wait(()=>task.IsCompleted);task.GetAwaiter().GetResult();};
                Action<Keys> tap=key=>{edge(key,true);edge(key,false);};
                game.Show();Focus(target);Wait(()=>hud()!=null&&hud().Visible);
                check(active()==null&&sink.Edges().Length==0,"adaptive game awaits explicit focused start");
                tap(Keys.F3);Wait(()=>active()!=null);
                var transport=active();
                Action<double> advanceTo=goal=>
                {
                    while(transport.Capture().Position<goal-.01)
                    {
                        var state=transport.Capture();
                        if(state.Stopped||state.Paused||state.Completed)throw new InvalidOperationException("Unexpected adaptive game state: "+state.Reason);
                        long step=(long)Math.Min(20,Math.Max(1,Math.Ceiling(goal-state.Position)));
                        Interlocked.Add(ref wall,step);
                        Wait(()=>transport.Capture().Position>=Math.Min(goal,state.Position+step)-.01||
                            transport.Capture().Stopped||transport.Capture().Paused);
                    }
                };
                advanceTo(1760);
                var secondIds=notes.Skip(25).Take(25).Select(n=>(int)n.Id).ToArray();
                var second=transport.Owners(secondIds);
                check(second.Count==25&&transport.Capture().CommittedPhrases==2,
                    "eight-second native HUD uses extended commit horizon");
                advanceTo(14000);
                var thirdIds=notes.Skip(50).Take(25).Select(n=>(int)n.Id).ToArray();
                var fourthIds=notes.Skip(75).Take(25).Select(n=>(int)n.Id).ToArray();
                var third=transport.Owners(thirdIds);
                check(transport.Capture().NextTier==1&&third.Count==25&&transport.Owners(fourthIds).Count==0,
                    "future adaptive change does not rewrite an already visible eight-second phrase");
                advanceTo(23100);
                var fourth=transport.Owners(fourthIds);
                check(fourth.Count==25&&fourth.Count(x=>x.Value==NoteOwner3187.User)<third.Count(x=>x.Value==NoteOwner3187.User),
                    "next eligible native game phrase actually has an easier assignment");
                Wait(()=>
                {
                    var frame=(PianoManualOverlayFrame31710)typeof(PianoManualOverlayWindow31710).GetField("lastFrame",flags).GetValue(hud());
                    return frame!=null&&frame.PositionMs>=23100&&frame.Notes.Any(n=>fourth.ContainsKey(n.SourceId))&&
                        frame.Notes.Where(n=>fourth.ContainsKey(n.SourceId)).All(n=>frame.ProgramNotes3187.Contains(n.SourceId)==(fourth[n.SourceId]==NoteOwner3187.Program))&&
                        frame.PerformanceCaption3187.Contains("ЛЁГКИЙ");
                });
                check(true,"native adaptive HUD presents actual new ownership and next-tier caption");
                using(var bitmap=new Bitmap(hud().Bounds.Width,hud().Bounds.Height,PixelFormat.Format32bppArgb))
                using(var graphics=Graphics.FromImage(bitmap))
                {graphics.CopyFromScreen(hud().Bounds.Location,Point.Empty,hud().Bounds.Size);bitmap.Save(Path.Combine(evidence,"performance3187-game-adaptive.png"),ImageFormat.Png);}
                tap(Keys.F3);Wait(()=>transport.Capture().Paused&&!transport.Capture().CleanupPending);
                var frozen=transport.Capture().Position;Interlocked.Add(ref wall,1000);
                Application.DoEvents();
                check(transport.Capture().Position==frozen&&transport.Capture().CommittedPhrases==4,
                    "adaptive game pause preserves committed notes");
                tap(Keys.F4);Wait(()=>transport.Capture().Stopped&&!transport.Capture().CleanupPending);
                Wait(()=>!game.Controls.Find("PerformanceGameStop3187",true).Single().Enabled);
                check(!hud().Visible&&transport.Capture().Points.Hits==0,"adaptive stop closes HUD without scoring automatic notes");
                game.Close();Application.DoEvents();
            }
        }
    }
}
