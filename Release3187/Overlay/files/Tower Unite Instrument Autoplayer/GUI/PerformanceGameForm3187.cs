using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Utilities;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    // The main form is disabled by the owned modal. No legacy autoplay or
    // second local transport is started. Only this worker calls the sender.
    internal sealed class PerformanceGameForm3187 : Form
    {
        private sealed class Command
        {
            internal bool Toggle,Down,Shift,Other;
            internal int Key;
        }
        private readonly GlobalKeyboardHook hook;
        private readonly GameAssistWindowsOutput3187 output;
        private readonly PerformanceAssignment3187[] chart;
        private readonly GameAssistAdaptivePlan3187 adaptivePlan;
        private readonly double offset,duration;
        private readonly Func<double> clock;
        private readonly CancellationToken ownerToken;
        private readonly Keys pauseKey,stopKey;
        private readonly string song,level;
        private readonly PianoManualOverlaySettings31710 placement;
        private readonly PianoManualOverlayScore31710 roll;
        private readonly PianoManualOverlayRange31710 range;
        private readonly HashSet<int> programIds;
        private readonly ConcurrentQueue<Command> commands=new ConcurrentQueue<Command>();
        private readonly System.Windows.Forms.Timer refresh=new System.Windows.Forms.Timer{Interval=33};
        private readonly Label info,score;
        private readonly Button stop,close,abandon;
        private readonly CheckBox showProgram;
        private PianoManualOverlayWindow31710 overlay;
        private GameAssistRuntime3187 runtime;
        private readonly bool reducedMotion;
        private readonly PerformancePulse3187 pulse3187=new PerformancePulse3187();
        private Task worker;
        private int stopRequested,abandonRequested,overlayReady,queued,collision,subscribed;
        private bool closingAfterWorker,finished,disposed;
        private string status="Перейдите в выбранное окно игры. Начало только по явной команде.";
        internal PerformanceGameForm3187(GlobalKeyboardHook hook,IKeyboardSink sink,PianoManualOverlayTarget31710 target,
            PerformanceAssignment3187[] chart,double offset,string song,string level,Keys pauseKey,Keys stopKey,
            PianoManualOverlaySettings31710 settings,Font font,CancellationToken ownerToken,Func<double> clock=null,
            GameAssistAdaptivePlan3187 adaptivePlan=null,bool reducedMotion=false)
        {
            if(chart==null||(adaptivePlan==null?!GameAssistKeyboardPlan3187.Build(chart,offset).Ready:
                !adaptivePlan.Ready||!ReferenceEquals(chart,adaptivePlan.Source.InitialChart)||adaptivePlan.Offset!=offset))
                throw new ArgumentException("Клавиатурный план несовместим с игровым исполнением.");
            if(pauseKey<Keys.F1||pauseKey>Keys.F24||stopKey<Keys.F1||stopKey>Keys.F24||pauseKey==stopKey)
                throw new ArgumentException("Для игровой совместной партии назначьте разные функциональные клавиши паузы и остановки.");
            this.hook=hook;this.chart=chart;this.offset=offset;this.song=song;this.level=level;this.adaptivePlan=adaptivePlan;this.reducedMotion=reducedMotion;
            this.pauseKey=pauseKey;this.stopKey=stopKey;this.ownerToken=ownerToken;
            this.clock=clock??(()=>Stopwatch.GetTimestamp()*1000.0/Stopwatch.Frequency);
            output=new GameAssistWindowsOutput3187(hook,sink,target);
            placement=(settings??new PianoManualOverlaySettings31710()).ValidatedCopy();
            roll=new PianoManualOverlayScore31710(chart.Select(a=>new PianoManualOverlayNote31710(
                checked((int)a.Note.Id),a.Note.Pitch,a.Note.Start,a.Note.Duration,(char)a.Note.Key,a.Note.Modifier==1)));
            if(roll.Count!=chart.Length)throw new ArgumentException("Не все ноты могут быть показаны в игровом оверлее.");
            range=placement.AllKeys?PianoManualOverlayRange31710.Complete:roll.CompositionRange;
            programIds=new HashSet<int>(chart.Where(a=>a.Owner==NoteOwner3187.Program).Select(a=>checked((int)a.Note.Id)));
            duration=chart.Max(a=>a.Note.End)+400;
            Name="PerformancePlayGame3187";Text="Neon Assist · совместная игра в выбранном окне";
            Font=font;StartPosition=FormStartPosition.CenterParent;AutoScaleMode=AutoScaleMode.Font;
            ShowInTaskbar=false;MinimizeBox=false;MaximizeBox=false;ClientSize=new Size(820,400);MinimumSize=new Size(490,300);
            var root=new TableLayoutPanel{Dock=DockStyle.Fill,ColumnCount=1,RowCount=5,Padding=new Padding(12),GrowStyle=TableLayoutPanelGrowStyle.FixedSize};
            root.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
            root.RowStyles.Add(new RowStyle(SizeType.AutoSize));root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            root.RowStyles.Add(new RowStyle(SizeType.Percent,100));root.RowStyles.Add(new RowStyle(SizeType.AutoSize));root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            var title=new Label{AutoSize=true,Text=song+" · "+level};
            score=new Label{Name="PerformanceGameScore3187",AutoSize=true,Text="SCORE 0 · COMBO 0 · ×1"};
            info=new Label{Name="PerformanceGameStatus3187",Dock=DockStyle.Fill,Text=status+"\r\n"+pauseKey+" — начать/пауза/продолжить; "+stopKey+" — остановить."};
            showProgram=new NeonToggle3187{AutoSize=true,Checked=true,Text="Показывать партию программы"};
            var actions=new FlowLayoutPanel{Dock=DockStyle.Fill,AutoSize=true,AutoSizeMode=AutoSizeMode.GrowAndShrink,WrapContents=true};
            stop=new StudioButton{Name="PerformanceGameStop3187",Text="Остановить",AutoSize=true};
            close=new StudioButton{Name="PerformanceGameClose3187",Text="Закрыть",AutoSize=true};
            abandon=new StudioButton{Name="PerformanceGameAbandon3187",Text="Прервать ожидание…",AutoSize=true,Visible=false};
            actions.Controls.AddRange(new Control[]{stop,close,abandon});
            root.Controls.Add(title,0,0);root.Controls.Add(score,0,1);root.Controls.Add(info,0,2);root.Controls.Add(showProgram,0,3);root.Controls.Add(actions,0,4);
            Controls.Add(root);
            Action fit=()=>{int width=Math.Max(120,root.ClientSize.Width-root.Padding.Horizontal-12);title.MaximumSize=new Size(width,0);score.MaximumSize=new Size(width,0);};
            root.ClientSizeChanged+=(s,e)=>fit();fit();StudioTheme.Heading(title,true);StudioTheme.Apply(this);StudioTheme.Stop(stop);
            PerformanceDialog3187.FitToScreen(this,null);
            stop.Click+=(s,e)=>RequestStop();close.Click+=(s,e)=>Close();
            abandon.Click+=(s,e)=>
            {
                if(MessageBox.Show(this,"Автоматика остановлена, но безопасное отпускание не подтверждено. "+
                    "Вернитесь в исходное окно и вручную нажмите/отпустите оставшиеся клавиши. Прервать ожидание?",
                    Text,MessageBoxButtons.YesNo,MessageBoxIcon.Warning)==DialogResult.Yes)
                    Interlocked.Exchange(ref abandonRequested,1);
            };
            refresh.Tick+=(s,e)=>RefreshView();
            Shown+=(s,e)=>StartWorker();
            FormClosing+=(s,e)=>
            {
                if(!finished&&worker!=null){e.Cancel=true;closingAfterWorker=true;RequestStop();}
            };
            FormClosed+=(s,e)=>{refresh.Stop();Detach();HideOverlay();};
            Disposed+=(s,e)=>{disposed=true;RequestStop();Interlocked.Exchange(ref abandonRequested,1);Detach();refresh.Dispose();overlay?.Dispose();};
        }
        private void RequestStop(){Interlocked.Exchange(ref stopRequested,1);}
        private void Detach()
        {
            if(Interlocked.Exchange(ref subscribed,0)==0)return;
            hook.PhysicalKeyChanged31710-=Physical;hook.KeyDown-=Shortcut;
        }
        private bool ExactForeground()
        {
            var state=output.Read();return state.Valid&&state.Foreground&&state.PhysicalStateKnown;
        }
        private void Queue(Command command)
        {
            if(Volatile.Read(ref stopRequested)!=0)return;
            if(Interlocked.Increment(ref queued)>256){Interlocked.Decrement(ref queued);RequestStop();return;}
            commands.Enqueue(command);
        }
        private void Physical(object sender,GlobalKeyboardHook.PhysicalKeyEventArgs31710 e)
        {
            if(Volatile.Read(ref subscribed)==0)return;
            int k=(int)e.Key;
            if(e.IsDown&&output.PhysicalEdgeCollision(k)){Interlocked.Exchange(ref collision,1);RequestStop();}
            // Do not observe ordinary typing elsewhere; capture only the
            // piano edge addressed to this exact selected foreground window.
            if(!ExactForeground())return;
            int pitch;
            if(e.IsDown&&!PerformanceTimeline3187.TryPitch(k,e.Shift,out pitch))return;
            if(k<0x30||k>0x5A||k>0x39&&k<0x41)return;
            Queue(new Command{Key=k,Down=e.IsDown,Shift=e.Shift,Other=e.OtherModifier});
        }
        private void Shortcut(object sender,KeyEventArgs e)
        {
            if(Volatile.Read(ref subscribed)==0||(e.KeyCode!=pauseKey&&e.KeyCode!=stopKey)||
                hook.PhysicalOtherModifiersDown||!ExactForeground())return;
            e.Handled=true;
            if(e.KeyCode==stopKey)RequestStop();else Queue(new Command{Toggle=true});
        }
        private async void StartWorker()
        {
            if(worker!=null||finished||disposed)return;
            hook.PhysicalKeyChanged31710+=Physical;hook.KeyDown+=Shortcut;Interlocked.Exchange(ref subscribed,1);
            refresh.Start();
            worker=Task.Factory.StartNew(Work,CancellationToken.None,TaskCreationOptions.LongRunning,TaskScheduler.Default);
            try{await worker;}
            catch(Exception e){Volatile.Write(ref status,"Исполнение остановлено: "+e.Message);}
            finally
            {
                Detach();finished=true;refresh.Stop();HideOverlay();
                if(!disposed&&!IsDisposed)
                {
                    RefreshView();stop.Enabled=false;abandon.Visible=false;
                    var state=Volatile.Read(ref runtime)?.Capture();
                    if(state!=null&&state.CleanupPending)
                    {
                        info.Text="Исполнение прекращено. Не удалось подтвердить отпускание: "+
                            string.Join(", ",state.OwnedKeys.Select(k=>((Keys)k).ToString()))+
                            ". Отпустите их вручную в исходном окне. Ввод в другое окно не выполнялся намеренно.";
                        closingAfterWorker=false;
                    }
                    if(closingAfterWorker)Close();
                }
            }
        }
        private void Work()
        {
            GameAssistRuntime3187 active=null;
            try
            {
                using(var wait=new MonotonicPlaybackClock())
                {
                wait.Restart();
                while(true)
                {
                    var target=output.Read();
                    bool stopping=ownerToken.IsCancellationRequested||Volatile.Read(ref stopRequested)!=0;
                    if(stopping)
                    {
                        if(active==null){Volatile.Write(ref status,"Исполнение не начато.");return;}
                        active.Stop();
                        var final=active.Capture();
                        if(!final.CleanupPending){Volatile.Write(ref status,Volatile.Read(ref collision)!=0?"Конфликт физической клавиши. Исполнение остановлено.":"Исполнение остановлено.");return;}
                        if(Volatile.Read(ref abandonRequested)!=0||ownerToken.IsCancellationRequested||!target.Valid||!target.PhysicalStateKnown)return;
                        Volatile.Write(ref status,"Остановка: вернитесь в исходное окно и отпустите удерживаемые клавиши для безопасного завершения.");
                        wait.DelayPreciselyAsync(20,CancellationToken.None).GetAwaiter().GetResult();continue;
                    }
                    if(!target.Valid||!target.PhysicalStateKnown)
                    {
                        active?.Stop();Volatile.Write(ref status,"Выбранное окно или наблюдение за клавиатурой недоступно.");return;
                    }
                    Command command;
                    while(commands.TryDequeue(out command))
                    {
                        Interlocked.Decrement(ref queued);
                        if(Volatile.Read(ref stopRequested)!=0)break;
                        if(command.Toggle)
                        {
                            if(!target.Foreground||Volatile.Read(ref overlayReady)==0)
                            {Volatile.Write(ref status,"Для начала/продолжения требуется читаемый оверлей в выбранном окне.");continue;}
                            if(active==null)
                            {
                                try
                                {
                                    active=new GameAssistRuntime3187(chart,offset,output,output.Target.Handle.ToInt64(),output.Target.ProcessId,clock,3000,
                                        adaptivePlan,Math.Max(AdaptivePerformancePlan3187.CommitAheadMs,placement.LookAheadMs+250));
                                    Volatile.Write(ref runtime,active);
                                }
                                catch(InvalidOperationException e){Volatile.Write(ref status,e.Message);}
                            }
                            else if(active.Capture().Paused)active.Resume();else active.Pause();
                        }
                        else if(active!=null)
                        {
                            int pitch;bool valid=PerformanceTimeline3187.TryPitch(command.Key,command.Shift,out pitch);
                            active.Observe(command.Key,pitch,command.Down,false,false,valid&&!command.Other,true);
                        }
                    }
                    if(Volatile.Read(ref stopRequested)!=0)continue;
                    if(active!=null)
                    {
                        if(target.Foreground&&Volatile.Read(ref overlayReady)==0)active.Pause();
                        active.Tick();var state=active.Capture();
                        if(state.Completed){Volatile.Write(ref status,"Композиция завершена. "+
                            (state.Adaptive?"Адаптивный сеанс без рейтинга · смен уровня "+state.DifficultyChanges+". ":"")+
                            "Игровые результаты пока не входят в локальные рекорды.");return;}
                        if(state.Stopped){RequestStop();Volatile.Write(ref status,"Исполнение остановлено: "+state.Reason);continue;}
                        Volatile.Write(ref status,state.Paused?"Пауза · "+pauseKey+" — продолжить в выбранном окне.":"Совместное исполнение · "+pauseKey+" — пауза · "+stopKey+" — стоп.");
                    }
                    wait.DelayPreciselyAsync(active==null?20:4,CancellationToken.None).GetAwaiter().GetResult();
                }
                }
            }
            finally
            {
                // An exception must not abandon an otherwise live owner.
                // Stop itself only releases safely validated owned keys.
                if(active!=null&&!active.Capture().Completed)active.Stop();
            }
        }
        private static string TierText3187(int tier)
        {return new[]{"Новичок","Лёгкий","Средний","Сложный","Эксперт"}[Math.Max(0,Math.Min(4,tier))];}
        private void HideOverlay()
        {Volatile.Write(ref overlayReady,0);overlay?.HideOverlay();}
        private void RefreshView()
        {
            if(disposed||IsDisposed)return;
            var active=Volatile.Read(ref runtime);var state=active?.Capture();
            string text=Volatile.Read(ref status);
            if(info.Text!=text)info.Text=text;
            if(state!=null)
            {
                var p=state.Points;
                string metrics="SCORE "+p.Score+" · COMBO "+p.Combo+" · ×"+p.Multiplier+" · Точность "+(100*p.Accuracy).ToString("0.#")+"% · Лучшее "+p.BestCombo;
                if(state.Adaptive)metrics+="\r\nФраз "+state.CommittedPhrases+"/"+state.TotalPhrases+" · следующий уровень: "+
                    TierText3187(state.NextTier)+" · без рейтинга";
                if(score.Text!=metrics)score.Text=metrics;
                abandon.Visible=state.CleanupPending&&Volatile.Read(ref stopRequested)!=0&&!finished;
            }
            if(finished){HideOverlay();return;}
            try
            {
                var target=PianoManualOverlayNative31710.ReadTarget(output.Target);
                if(!target.Exists||!target.Visible||target.Minimized||target.Foreground!=output.Target.Handle)
                {HideOverlay();return;}
                Rectangle bounds=PianoManualOverlayLayout31710.Place(target.Client,placement,range);
                if(!PianoManualOverlayLayout31710.IsReadable(bounds,range))
                {
                    var expanded=placement.ValidatedCopy();expanded.Width=.88;expanded.Height=.55;
                    bounds=PianoManualOverlayLayout31710.Place(target.Client,expanded,range);
                }
                if(!PianoManualOverlayLayout31710.IsReadable(bounds,range))
                {HideOverlay();info.Text="Недостаточно места для читаемого оверлея. Увеличьте окно игры.";return;}
                double pos=state==null?-3000:state.Position;
                bool dense;var notes=roll.Visible(pos,placement.LookAheadMs,512,out dense);
                var visibleProgram=programIds;
                if(active!=null&&adaptivePlan!=null)
                {
                    var selected=active.Owners(notes.Select(n=>n.SourceId));
                    notes=notes.Where(n=>selected.ContainsKey(n.SourceId)).ToArray();
                    visibleProgram=new HashSet<int>(selected.Where(p=>p.Value==NoteOwner3187.Program).Select(p=>p.Key));
                }
                if(!showProgram.Checked)notes=notes.Where(n=>!visibleProgram.Contains(n.SourceId)).ToArray();
                var frame=new PianoManualOverlayFrame31710
                {
                    SongName=song,PositionMs=pos,DurationMs=state==null?duration:state.Duration,Range=range,
                    Notes=notes,PanelOpacity=placement.Opacity,LookAheadMs=placement.LookAheadMs,Paused=state==null||state.Paused||state.Stopped,
                    Dense=dense,PauseKey=pauseKey.ToString(),StopKey=stopKey.ToString(),Assist3187=true,
                    ProgramNotes3187=visibleProgram,Performance3187=state==null?new PerformancePoints3187(true).Snapshot():state.Points,
                    Pulse3187=pulse3187.Update(state?.Points,Stopwatch.GetTimestamp()*1000.0/Stopwatch.Frequency,
                        reducedMotion||state==null||state.Paused||state.Stopped||state.Completed),
                    PerformanceCaption3187=adaptivePlan==null?"":"ASSIST · СЛЕД.: "+TierText3187(state==null?2:state.NextTier).ToUpperInvariant(),
                    Grades3187=active==null?new Dictionary<int,HitGrade3187>():active.Grades(notes.Select(n=>n.SourceId))
                };
                if(overlay==null)overlay=new PianoManualOverlayWindow31710();
                overlay.Present(frame,bounds,placement.Opacity);
                Volatile.Write(ref overlayReady,1);
            }
            catch(Exception e){HideOverlay();RequestStop();info.Text="Оверлей недоступен: "+e.Message;}
        }
    }
}
