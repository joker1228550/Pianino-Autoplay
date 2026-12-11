using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Linq;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Utilities;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    // One owned local rehearsal. It does not start a parallel Autoplayer session
    // and does not send keys to any game. The existing recorded-piano audio
    // stream receives both human and accompaniment voices.
    internal sealed class PerformancePlayForm3187 : Form
    {
        private readonly GlobalKeyboardHook hook;
        private readonly Func<IntPtr> foreground;
        private readonly Func<double> clockMilliseconds;
        private readonly Func<IManualPianoAudio31710> createAudio;
        private readonly PerformanceAssignment3187[] chart;
        private readonly double offset;
        private readonly string song, level;
        private readonly float volume;
        private readonly CancellationToken ownerToken;
        private readonly PerformanceHistoryStore3187 historyStore;
        private readonly PerformanceChartIdentity3187 chartIdentity;
        private readonly AdaptivePerformancePlan3187 adaptivePlan;
        private readonly int trainingPercent;
        private readonly bool reducedMotion;
        private readonly PerformancePulse3187 pulse3187=new PerformancePulse3187();
        private readonly PianoManualOverlayScore31710 roll;
        private readonly double chartDuration;
        private readonly HashSet<int> programIds;
        private readonly System.Windows.Forms.Timer redraw = new System.Windows.Forms.Timer { Interval = 33 };
        private readonly Label summary, hint;
        private readonly Button start, pause, stop;
        private readonly CheckBox showProgram;
        private readonly Roll3187 view;
        private CancellationTokenSource cancellation;
        private Task sessionTask;
        private AssistLocalTransport3187 transport;
        private IntPtr target;
        private bool closeRequested, running, closed;
        private int subscribed;

        internal PerformancePlayForm3187(GlobalKeyboardHook hook,Font font,Func<IntPtr> foreground,
            Func<IManualPianoAudio31710> createAudio,PerformanceAssignment3187[] chart,double offset,
            string song,string level,float volume,CancellationToken ownerToken,
            PerformanceHistoryStore3187 historyStore,PerformanceChartIdentity3187 chartIdentity,AdaptivePerformancePlan3187 adaptivePlan=null,Func<double> clockMilliseconds=null,int trainingPercent=100,bool reducedMotion=false)
        {
            if (hook == null || foreground == null || createAudio == null || chart == null || chart.Length == 0 ||
                chart.Any(a => a == null || a.Note == null || a.Owner == NoteOwner3187.Unavailable))
                throw new ArgumentException("Партия недоступна.");
            this.hook = hook; this.foreground = foreground; this.createAudio = createAudio; this.chart = chart;
            this.clockMilliseconds=clockMilliseconds??ClockMs;
            this.offset = offset; this.song = song; this.level = level; this.volume = volume; this.ownerToken = ownerToken;
            this.historyStore = historyStore ?? throw new ArgumentNullException(nameof(historyStore));
            if(chartIdentity==null&&adaptivePlan==null)throw new ArgumentException("No fixed or adaptive chart identity");
            if(!PerformanceTrainingTempo3187.IsSupported(trainingPercent))throw new ArgumentOutOfRangeException(nameof(trainingPercent));
            this.chartIdentity=chartIdentity;this.adaptivePlan=adaptivePlan;this.trainingPercent=trainingPercent;this.reducedMotion=reducedMotion;
            chartDuration=chart.Max(a=>a.Note.End)+400;
            programIds = new HashSet<int>(chart.Where(a => a.Owner == NoteOwner3187.Program).Select(a => checked((int)a.Note.Id)));
            // The interval-tree note view and renderer are the existing overlay,
            // not a second unrelated visual piano implementation.
            roll = new PianoManualOverlayScore31710(chart.Select(a => new PianoManualOverlayNote31710(
                checked((int)a.Note.Id),a.Note.Pitch,a.Note.Start,a.Note.Duration,(char)a.Note.Key,a.Note.Modifier == 1)));
            Name = "PerformancePlayLocal3187"; Text = "Neon Assist · совместная игра на ПК";
            StartPosition = FormStartPosition.CenterParent; ShowInTaskbar = false; MinimizeBox = false;
            Font = font; AutoScaleMode = AutoScaleMode.Font; ClientSize = new Size(1080,620); MinimumSize = new Size(720,420);
            KeyPreview = true;
            var root = new TableLayoutPanel { Dock = DockStyle.Fill, AutoSize = false, GrowStyle = TableLayoutPanelGrowStyle.FixedSize, ColumnCount = 1, RowCount = 5, Padding = new Padding(12) };
            root.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
            root.RowStyles.Add(new RowStyle(SizeType.AutoSize)); root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            root.RowStyles.Add(new RowStyle(SizeType.Percent,100));root.RowStyles.Add(new RowStyle(SizeType.AutoSize));root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            var title = new Label { Text = song + " · " + level + (trainingPercent==100?"":" · темп "+trainingPercent+"% · без рейтинга"), Dock=DockStyle.Fill, AutoSize=false, AutoEllipsis=true, UseMnemonic=false, TextAlign=ContentAlignment.MiddleLeft };
            summary = new Label { Name = "PerformanceLiveScore3187", AutoSize = true,
                Text = "SCORE 0    COMBO 0    ×1    Точность —    Лучшее комбо 0" };
            var host = new Panel { Dock = DockStyle.Fill, AutoSize = false, Margin = new Padding(3), MinimumSize = Size.Empty };
            view = new Roll3187 { Name = "PerformanceLiveOverlay3187" };
            host.Controls.Add(view);
            host.ClientSizeChanged += (s,e) => PlaceRoll(host);
            hint = new Label { Name = "PerformanceLiveStatus3187", AutoSize = true, MaximumSize = new Size(900,0),
                Text = "Голубые ноты — ваши, фиолетовые — программы. Нажмите «Начать». Звук воспроизводится только на ПК." };
            var actions = new FlowLayoutPanel { Dock = DockStyle.Fill,AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, WrapContents = true };
            start = new StudioButton { Name = "PerformanceLiveStart3187",Text = "Начать",AutoSize = true };
            pause = new StudioButton { Name = "PerformanceLivePause3187",Text = "Пауза · F3",AutoSize = true,Enabled = false };
            stop = new StudioButton { Name = "PerformanceLiveStop3187",Text = "Стоп · F4",AutoSize = true,Enabled = false };
            showProgram = new NeonToggle3187 { Text = "Партия программы",AccessibleName="Показывать партию программы",Checked = true,AutoSize = true,Margin = new Padding(8,9,4,4) };
            var close = new StudioButton { Text = "Закрыть",AutoSize = true };
            close.Click += (s,e) => Close();
            actions.Controls.AddRange(new Control[] { start,pause,stop,showProgram,close });
            root.Controls.Add(title,0,0);root.Controls.Add(summary,0,1);root.Controls.Add(host,0,2);
            root.Controls.Add(hint,0,3);root.Controls.Add(actions,0,4);
            Controls.Add(root);
            Action fit = () =>
            {
                int width=Math.Max(160,root.ClientSize.Width-root.Padding.Horizontal-12);
                hint.MaximumSize=new Size(width,0);summary.MaximumSize=new Size(width,0);
                root.RowStyles[0].SizeType=SizeType.Absolute;
                root.RowStyles[0].Height=title.Font.Height+title.Margin.Vertical+6;
            };
            root.ClientSizeChanged+=(s,e)=>fit();fit();
            StudioTheme.Heading(title);StudioTheme.Apply(this);StudioTheme.Primary(start);
            title.FontChanged+=(s,e)=>fit();fit();
            PerformanceDialog3187.FitToScreen(this,null);
            start.Click += async (s,e) => await StartRun();
            pause.Click += (s,e) => TogglePause();
            stop.Click += (s,e) => CancelRun();
            showProgram.CheckedChanged += (s,e) => RefreshFrame();
            redraw.Tick += (s,e) => RefreshFrame();
            Shown += (s,e) => { target = Handle;PlaceRoll(host); RefreshFrame(); };
            Deactivate += (s,e) => Volatile.Read(ref transport)?.Pause("Фокус изменился. Продолжите вручную.");
            FormClosing += (s,e) =>
            {
                if (running) { closeRequested = true; e.Cancel = true;CancelRun(); }
            };
            FormClosed += (s,e) => { closed = true; Detach(); redraw.Stop(); };
            Disposed += (s,e) => { Detach(); redraw.Dispose(); };
        }

        private void PlaceRoll(Control host)
        {
            // Reserve the reference aspect ratio. At minimum width the renderer
            // still has a wide logical header and a full keyboard, no overlap.
            int width = Math.Max(0,host.ClientSize.Width);
            int height = Math.Min(Math.Max(0,host.ClientSize.Height),Math.Max(0,(int)(width*334.0/900)));
            var bounds = new Rectangle(0,Math.Max(0,(host.ClientSize.Height-height)/2),width,height);
            if(view.Bounds!=bounds)view.Bounds=bounds;
        }
        private static double ClockMs()
        { return Stopwatch.GetTimestamp()*1000.0/Stopwatch.Frequency; }
        private bool Foreground()
        { return target != IntPtr.Zero && foreground() == target; }
        private void Detach()
        { if (Interlocked.Exchange(ref subscribed,0) != 0) hook.PhysicalKeyChanged31710 -= PhysicalEdge; }

        private async Task StartRun()
        {
            if (running || closed || ownerToken.IsCancellationRequested || !hook.IsInstalled || !Foreground()) return;
            Volatile.Write(ref transport,null);
            running = true; start.Enabled = false; pause.Enabled = false; stop.Enabled = true;
            pulse3187.Reset();summary.Text="SCORE 0    COMBO 0    ×1    Точность —    Лучшее комбо 0"; RefreshFrame();
            closeRequested = false; hint.Text = "Подготовка локального пианино…";
            var tokenSource = CancellationTokenSource.CreateLinkedTokenSource(ownerToken);
            cancellation = tokenSource;
            IManualPianoAudio31710 audio = null; Task audioTask = null, worker = null;
            AssistLocalTransport3187 active = null;
            string failure = null, resultNotice = ""; AssistSnapshot3187 final = null;
            try
            {
                audio = createAudio();
                if (audio == null) throw new InvalidOperationException("Не удалось открыть локальное пианино.");
                audio.Volume = volume;
                CancellationToken token = tokenSource.Token;
                audioTask = audio.RunAsync(token);
                await audio.Ready;
                token.ThrowIfCancellationRequested();
                active = new AssistLocalTransport3187(chart,offset,clockMilliseconds,audio.NoteOn,audio.NoteOff,audio.Silence,3000,adaptivePlan);
                Volatile.Write(ref transport,active);
                if (!Foreground()) active.Pause("Фокус изменился. Продолжите вручную.");
                hook.PhysicalKeyChanged31710 += PhysicalEdge;Interlocked.Exchange(ref subscribed,1);
                pause.Enabled = true;redraw.Start();
                // Dedicated, bounded scheduler; UI repaint is never the audio
                // clock. The existing monotonic native wait can keep the worker
                // precise without a busy spin.
                var session = active;
                worker = Task.Factory.StartNew(() =>
                {
                    using (var wait = new MonotonicPlaybackClock())
                    {
                        wait.Restart();
                        while (true)
                        {
                            token.ThrowIfCancellationRequested();
                            if (!hook.IsInstalled) throw new InvalidOperationException("Наблюдение за клавиатурой отключилось.");
                            session.Tick(Foreground());
                            var current = session.Capture();
                            if (current.Completed || current.Stopped) return;
                            wait.DelayPreciselyAsync(current.Paused ? 20 : 4,token).GetAwaiter().GetResult();
                        }
                    }
                },CancellationToken.None,TaskCreationOptions.LongRunning,TaskScheduler.Default);
                sessionTask = worker;
                Task finished = await Task.WhenAny(worker,audioTask);
                await finished;
                if (ReferenceEquals(finished,audioTask) && !token.IsCancellationRequested)
                    throw new InvalidOperationException("Звуковой поток остановился до окончания композиции.");
                final = active.Capture();
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { failure = error.Message; }
            finally
            {
                Detach();
                if (active != null)
                {
                    try { active.Stop(); final = final ?? active.Capture(); }
                    catch (Exception error) { failure = failure ?? error.Message; }
                }
                tokenSource.Cancel();
                foreach (var task in new[] { worker,audioTask })
                {
                    if (task == null) continue;
                    try { await task; }
                    catch (OperationCanceledException) { }
                    catch (Exception error) { failure = failure ?? error.Message; }
                }
                try { audio?.Dispose(); } catch (Exception error) { failure = failure ?? error.Message; }
                // Persist only after the actual session and audio worker have
                // finished, never from a preview, cancellation or partial result.
                redraw.Stop();
                if (failure == null && final != null && final.Completed && !final.Stopped && adaptivePlan==null && trainingPercent==100)
                {
                    pause.Enabled = false; stop.Enabled = false;
                    hint.Text = "Сохранение результата…";
                    try
                    {
                        var result = PerformanceHistoryEntry3187.FromCompleted(chartIdentity,song,final,DateTime.UtcNow);
                        bool best = await Task.Run(() => historyStore.Append(result));
                        resultNotice = " · Ранг " + result.Rank() + (best ? " · Новый личный рекорд!" : " · Результат сохранён");
                    }
                    catch (Exception error) when (error is IOException || error is UnauthorizedAccessException || error is InvalidDataException ||
                        error is ArgumentException || error is InvalidOperationException)
                    { resultNotice = " · Не удалось сохранить результат: " + error.Message; }
                }
                cancellation = null;sessionTask = null;tokenSource.Dispose();running = false;
                if (!closed && !IsDisposed)
                {
                    RefreshFrame();start.Enabled = true;start.Text = "Повторить";
                    pause.Enabled = false;stop.Enabled = false;
                    if(final!=null&&final.Completed&&adaptivePlan!=null)resultNotice=" · Адаптивный сеанс: без рейтинга · смен уровня "+final.DifficultyChanges;
                    if(final!=null&&final.Completed&&trainingPercent!=100)resultNotice+=" · Тренировка "+trainingPercent+"%: без рейтинга, результат не записан";
                    if (failure != null) hint.Text = "Совместная игра остановлена: " + failure;
                    else if (final != null && final.Completed)
                        hint.Text = "Композиция завершена · Perfect " + final.Points.Perfect + " · Great " + final.Points.Great +
                            " · Good " + final.Points.Good + " · Miss " + final.Points.Miss + " · лишних " + final.Points.Wrong + resultNotice;
                    else hint.Text = "Исполнение остановлено. Незавершённый результат не является рекордом.";
                    if (closeRequested) Close();
                }
            }
        }
        private void CancelRun()
        {
            var active = Volatile.Read(ref transport);
            try { active?.Stop(); } finally { cancellation?.Cancel(); }
        }
        private void TogglePause()
        {
            var active = Volatile.Read(ref transport);
            if (!running || active == null) return;
            var state = active.Capture();
            if (state.Paused) active.Resume(Foreground());
            else active.Pause("Пауза. Продолжите вручную.");
            RefreshFrame();
        }
        protected override bool ProcessCmdKey(ref Message msg,Keys keyData)
        {
            bool repeat = (msg.LParam.ToInt64() & (1L << 30)) != 0;
            if (keyData == Keys.F3 && running) { if (!repeat) TogglePause();return true; }
            if (keyData == Keys.F4 && running) { if (!repeat) CancelRun();return true; }
            return base.ProcessCmdKey(ref msg,keyData);
        }
        private void PhysicalEdge(object sender,GlobalKeyboardHook.PhysicalKeyEventArgs31710 args)
        {
            var active = Volatile.Read(ref transport);
            if (active == null || Volatile.Read(ref subscribed) == 0) return;
            bool ownsForeground = Foreground();
            if (args.IsDown && !ownsForeground) return;
            int key = (int)args.Key,pitch;
            bool valid = PerformanceTimeline3187.TryPitch(key,args.Shift,out pitch);
            // Do not score F3/F4 or arbitrary non-piano shortcuts.
            if (args.IsDown && (!valid || args.OtherModifier)) return;
            try { active.Observe(key,pitch,args.IsDown,valid && !args.OtherModifier,ownsForeground); }
            catch (Exception)
            {
                // Leave the native hook quickly and report through the owned
                // cancellation path; do not allow a broken sink to continue.
                try { BeginInvoke((MethodInvoker)(() => { if (!IsDisposed) CancelRun(); })); }
                catch (InvalidOperationException) { }
            }
        }
        private void RefreshFrame()
        {
            if (closed || IsDisposed) return;
            var active = Volatile.Read(ref transport);
            var state = active?.Capture();
            double position = state == null ? -3000 : state.Position;
            bool dense;
            var notes = roll.Visible(position,4000,512,out dense);
            var visibleProgram=programIds;
            if(active!=null&&adaptivePlan!=null)
            {
                var selected=active.Owners(notes.Select(n=>n.SourceId));
                // No provisional or not-yet-committed notes on screen.
                notes=notes.Where(n=>selected.ContainsKey(n.SourceId)).ToArray();
                visibleProgram=new HashSet<int>(selected.Where(p=>p.Value==NoteOwner3187.Program).Select(p=>p.Key));
            }
            if (!showProgram.Checked) notes = notes.Where(n => !visibleProgram.Contains(n.SourceId)).ToArray();
            var frame = new PianoManualOverlayFrame31710
            {
                SongName = song,PositionMs = position,DurationMs = state == null ? chartDuration : state.Duration,
                Range = roll.CompositionRange,Notes = notes,PanelOpacity = 1,
                LookAheadMs = 4000,Paused = state != null && state.Paused,Idle = state == null,
                Dense = dense,PauseKey = "F3",StopKey = "F4",Assist3187 = true,
                Performance3187 = state?.Points,ProgramNotes3187 = visibleProgram,
                Pulse3187=pulse3187.Update(state?.Points,Stopwatch.GetTimestamp()*1000.0/Stopwatch.Frequency,
                    reducedMotion||state==null||state.Paused||state.Stopped||state.Completed),
                PerformanceCaption3187=adaptivePlan==null?"":"ASSIST · СЛЕД.: "+new[]{"НОВИЧОК","ЛЁГКИЙ","СРЕДНИЙ","СЛОЖНЫЙ","ЭКСПЕРТ"}[state==null?2:state.NextTier],
                Grades3187 = active == null ? new Dictionary<int,HitGrade3187>() : active.Grades(notes.Select(n=>n.SourceId)),
                Held = new HashSet<int>(state == null ? new int[0] : state.HeldPitches)
            };
            view.SetFrame(frame);
            if (state == null) return;
            var points = state.Points;
            string metrics = "SCORE " + points.Score + "    COMBO " + points.Combo + "    ×" + points.Multiplier +
                "    Точность " + (points.Accuracy*100).ToString("0.#") + "%    Лучшее комбо " + points.BestCombo;
            if (summary.Text != metrics) summary.Text = metrics;
            summary.ForeColor=frame.Pulse3187.Break>0?StudioTheme.Error:frame.Pulse3187.Milestone>0?StudioTheme.Warning:
                frame.Pulse3187.Gain>0?StudioTheme.Accent:StudioTheme.Text;
            pause.Text = state.Paused ? "Продолжить · F3" : "Пауза · F3";
            if (running) hint.Text = state.Paused ? state.PauseReason :
                (state.Adaptive ? "Назначено фраз "+state.CommittedPhrases+"/"+state.TotalPhrases+" · следующий уровень: "+
                    new[]{"Новичок","Лёгкий","Средний","Сложный","Эксперт"}[state.NextTier]+" · без рейтинга · " : "")+
                "Ваша партия: " + state.UserNotes + " · программа: " + state.ProgramNotes +
                " · голубые — ваши, фиолетовые — программа · золотые/зелёные — попадания, красные — пропуски";
        }

        private sealed class Roll3187 : Control
        {
            private PianoManualOverlayFrame31710 frame;
            private readonly PianoManualOverlayRenderer31710.FrameCache3181 cache = new PianoManualOverlayRenderer31710.FrameCache3181();
            internal Roll3187()
            {
                SetStyle(ControlStyles.AllPaintingInWmPaint|ControlStyles.UserPaint|ControlStyles.OptimizedDoubleBuffer|ControlStyles.ResizeRedraw,true);
                Disposed += (s,e) => cache.Dispose();
            }
            internal void SetFrame(PianoManualOverlayFrame31710 value) { frame = value;Invalidate(); }
            protected override void OnPaint(PaintEventArgs e)
            {
                base.OnPaint(e);
                if (frame == null || Width < 120 || Height < 100) return;
                PianoManualOverlayRenderer31710.Draw(e.Graphics,ClientSize,frame,cache);
            }
        }
    }
}
