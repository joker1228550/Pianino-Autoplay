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
using Tower_Unite_Instrument_Autoplayer.Core.Updates;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

// Native shown controls and real Studio lifecycle; the keyboard sink, capture
// source and recognizer are controlled fixtures. This test sends no OS input,
// opens no audio device and makes no network or model-download request.
internal static class GameAudioDiagnostics3173GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;
    private sealed class NoInput : IKeyboardSink
    {
        internal int Downs, Ups;
        public void KeyDown(VirtualKeyCode key) { Interlocked.Increment(ref Downs); }
        public void KeyUp(VirtualKeyCode key) { Interlocked.Increment(ref Ups); }
    }
    private sealed class Capture : IGameAudioCapture
    {
        private readonly TaskCompletionSource<GameAudioCaptureResult3173> ended = new TaskCompletionSource<GameAudioCaptureResult3173>(TaskCreationOptions.RunContinuationsAsynchronously);
        private readonly GameAudioCaptureResult3173 result;
        internal bool Disposed;
        internal Capture(string path, int process, GameAudioCaptureScope3173 scope)
        { StartTimestamp = Stopwatch.GetTimestamp(); result = WriteFixtureWave(path, StartTimestamp, process, scope); }
        public long StartTimestamp { get; private set; }
        public Task Ready { get { return Task.CompletedTask; } }
        public Task<GameAudioCaptureResult3173> Completion { get { return ended.Task; } }
        public Task<GameAudioCaptureResult3173> StopAsync() { ended.TrySetResult(result); return ended.Task; }
        public void Dispose() { Disposed = true; ended.TrySetResult(result); }
    }

    internal static void Run(Action<bool, string> check)
    {
        SongDocument previous = Autoplayer.CaptureDocument(); IKeyboardSink previousSink = Autoplayer.KeyboardSink;
        Func<bool> previousFocus = Autoplayer.FocusValidator; bool previousLoop = Autoplayer.Loop;
        int previousScale = StudioTheme.TextScalePercent; bool compact = StudioTheme.Compact;
        bool prefetch = GraphicalUserInterface.BackgroundPrefetchDefault, persistence = GraphicalUserInterface.CatalogPersistenceDefault;
        string[] names = { "PIANINO_PROFILE_ROOT", "PIANINO_SETTINGS_PROFILE", "PIANINO_PLAYLIST_PROFILE", "PIANINO_BROWSER_PROFILE", "PIANINO_LOGS_PROFILE", "PIANINO_OFFLINE_METADATA" };
        var environment = names.ToDictionary(name => name, Environment.GetEnvironmentVariable);
        var storageField = typeof(WorkspaceStorage).GetField("current", BindingFlags.Static | BindingFlags.NonPublic);
        object previousStorage = storageField.GetValue(null);
        string root = Path.Combine(Path.GetTempPath(), "piano-audio-gui3173-" + Guid.NewGuid().ToString("N"));
        GraphicalUserInterface main = null;
        var analysisGate = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        try
        {
            Directory.CreateDirectory(root);
            Environment.SetEnvironmentVariable(names[0], root);
            Environment.SetEnvironmentVariable(names[1], Path.Combine(root, "settings"));
            Environment.SetEnvironmentVariable(names[2], Path.Combine(root, "library"));
            Environment.SetEnvironmentVariable(names[3], Path.Combine(root, "browser"));
            Environment.SetEnvironmentVariable(names[4], Path.Combine(root, "logs"));
            Environment.SetEnvironmentVariable(names[5], "1"); storageField.SetValue(null, null);
            GraphicalUserInterface.BackgroundPrefetchDefault = GraphicalUserInterface.CatalogPersistenceDefault = false;
            AutomaticUpdateSettings.CreateOfficial(AutomaticUpdateMode.Off).Save(UpdateLauncher.WorkDirectory);
            StudioTheme.Compact = false;
            string visualFolder = Path.Combine(root, "visual"); Directory.CreateDirectory(visualFolder);
            WriteFixtureWave(Path.Combine(visualFolder, "capture.wav"), Stopwatch.GetTimestamp(), 123, GameAudioCaptureScope3173.ProcessTree);
            foreach (int scale in new[] { 100, 150, 125 }) CheckDialogs(check, scale, visualFolder);

            StudioTheme.SetTextScale(100);
            main = new GraphicalUserInterface();
            Field<IDisposable>(main, "gkh").Dispose(); Field<IDisposable>(main, "automaticUpdates").Dispose();
            Set(main, "onlineAutomaticEnabled", false); Field<System.Windows.Forms.Timer>(main, "diagnosticTimer").Stop();
            main.Show(); Settle(main);
            var sink = new NoInput(); Autoplayer.KeyboardSink = sink; Autoplayer.FocusValidator = () => true; Autoplayer.Loop = false;
            Set(main, "selectedKeyboardTarget", IntPtr.Zero); // Internal injected capture has no external target.
            Autoplayer.RestoreDocument(new SongDocument { Notes = "135", NormalDelayMs = 120, FastDelayMs = 60 }); main.UpdateEverything();
            int opened = 0, analysisStarts = 0; Capture capture = null; CancellationToken analysisToken = default(CancellationToken);
            main.GameAudioCaptureFactory3173 = (process, path, token, scope, seconds) =>
            { Interlocked.Increment(ref opened); return capture = new Capture(path, process, scope); };
            main.GameAudioAnalyzer3173 = async (take, store, progress, token) =>
            {
                analysisToken = token; analysisStarts++; progress("Контролируемое распознавание", 50);
                await analysisGate.Task; token.ThrowIfCancellationRequested();
                var result = GameAudioEvidenceAnalyzer3173.Analyze(take.SentNotes,
                    take.SentNotes.Select(note => new GameAudioObservedNote3173 { StartMs = note.CaptureTimeMs + 100, MidiNote = note.MidiNote, Velocity = 90 }), take.Capture, token);
                take.Playback.AudioEvidence = result; take.State = "completed"; store.Save(take); return result;
            };
            Pump(main.ArmGameAudioDiagnostic3173Async(123, "Controlled fixture", GameAudioCaptureScope3173.ProcessTree, 30, SongRecognitionEngines3171.BasicPitch));
            Pump(Autoplayer.StartPlaybackAsync()); Wait(() => analysisStarts == 1);
            var current = Field<GameAudioTake3173>(main, "gameAudioTake3173");
            var storeForTake = new GameAudioDiagnosticStore3173(WorkspaceStorage.Current.GameAudioRecordings);
            var persisted = storeForTake.LoadLatest();
            check(opened == 1 && sink.Downs == 3 && sink.Ups >= 3 && capture.Disposed && current.SentNotes.Count == 3
                && persisted.Id == current.Id && File.Exists(storeForTake.AudioPath(current.Id)),
                "3173 real Studio dispatch completes three controlled keys and persists its owned PCM and sender trace before recognition");
            Pump((Task)Call(main, "StopManagedPlaybackAsync"));
            check(!analysisToken.IsCancellationRequested && !Field<Task>(main, "gameAudioOperation3173").IsCompleted && analysisStarts == 1,
                "3173 ordinary Studio Stop does not cancel or restart the separate pending acoustic analysis");
            analysisGate.TrySetResult(true); Pump(Field<Task>(main, "gameAudioOperation3173"));
            persisted = storeForTake.LoadLatest();
            check(persisted.State == "completed" && persisted.Playback.AudioEvidence != null
                && persisted.Playback.AudioEvidence.SentTraceNotes == 3 && !persisted.Playback.AudioEvidence.GameConfirmed,
                "3173 the original acoustic analysis completes once and its final non-confirming evidence is available in the saved take");

            Pump(main.ArmGameAudioDiagnostic3173Async(123, "Controlled fixture", GameAudioCaptureScope3173.ProcessTree, 30, SongRecognitionEngines3171.BasicPitch));
            Task armed = Field<Task>(main, "gameAudioOperation3173"); Call(main, "CancelGameAudioDiagnostic3173"); Pump(armed);
            check(opened == 1 && analysisStarts == 1 && !Autoplayer.IsPlaying && Field<GameAudioPlaybackRecording3173>(main, "gameAudioRecording3173") == null,
                "3173 cancelling an armed check completes without opening a capture device or starting a second recognizer");
        }
        finally
        {
            analysisGate.TrySetCanceled();
            if (main != null)
            {
                try { Pump(Autoplayer.StopPlaybackAsync()); Pump((Task)Call(main, "StopGameAudioDiagnostic3173Async")); } catch { }
                Set(main, "closeReady", true); main.Close(); main.Dispose();
            }
            Autoplayer.RestoreDocument(previous); Autoplayer.KeyboardSink = previousSink; Autoplayer.FocusValidator = previousFocus; Autoplayer.Loop = previousLoop;
            StudioTheme.SetTextScale(previousScale); StudioTheme.Compact = compact;
            GraphicalUserInterface.BackgroundPrefetchDefault = prefetch; GraphicalUserInterface.CatalogPersistenceDefault = persistence;
            storageField.SetValue(null, previousStorage); foreach (var item in environment) Environment.SetEnvironmentVariable(item.Key, item.Value);
            try { Directory.Delete(root, true); } catch (IOException) { }
        }
    }

    private static void CheckDialogs(Action<bool, string> check, int scale, string directory)
    {
        StudioTheme.SetTextScale(scale == 125 ? 125 : 100);
        using (var options = new GameAudioOptionsForm3173("Синтетическое окно пианино · проверка интерфейса"))
        {
            ShowScaled(options, scale);
            var length = Find<NumericUpDown>(options, "GameAudioDuration3173"); var source = Find<ComboBox>(options, "GameAudioSource3173");
            check(options.Scope == GameAudioCaptureScope3173.ProcessTree && options.AnalysisEngine == SongRecognitionEngines3171.BasicPitch
                && options.DurationSeconds == 30 && length.Maximum == 90,
                "3173 audio options " + scale + "% default to selected-process capture, Basic Pitch and a bounded 30-second sample");
            Find<Button>(options, "GameAudioOptionsDetails3174").PerformClick();
            source.SelectedIndex = 1; Settle(options);
            check(options.Scope == GameAudioCaptureScope3173.SystemMix && Find<Label>(options, "GameAudioSourceHelp3173").Text.Contains("другие приложения"),
                "3173 audio options " + scale + "% expose system mix only as an explicit selection with visible attribution limits");
            source.SelectedIndex = 0;
            Find<Button>(options, "GameAudioOptionsDetails3174").PerformClick(); Settle(options); CheckButtons(options, scale, check);
            var scroll = Descendants(options).OfType<Panel>().First(panel => panel.AutoScroll);
            var last = Descendants(options).OfType<Label>().First(label => label.Text.StartsWith("Результат покажет", StringComparison.Ordinal));
            scroll.ScrollControlIntoView(last); Settle(options);
            check(scroll.RectangleToScreen(scroll.ClientRectangle).Contains(last.RectangleToScreen(last.ClientRectangle)),
                "3173 audio options " + scale + "% keep the complete interpretation text reachable through scrolling");
            scroll.AutoScrollPosition = Point.Empty; Settle(options); CaptureWindow(options, "game-audio-options3173-" + scale);
            options.Close();
        }
        var take = VisualTake();
        using (var report = new GameAudioResultForm3173(take, directory, true))
        {
            ShowScaled(report, scale); CheckButtons(report, scale, check);
            Find<Button>(report, "GameAudioDetailsToggle3174").PerformClick(); Settle(report);
            var grid = Find<DataGridView>(report, "GameAudioNotes3173"); var explanation = Find<RichTextBox>(report, "GameAudioExplanation3173");
            int harmonicStart = explanation.Text.IndexOf("Модель может принять гармонику", StringComparison.Ordinal);
            int harmonicEnd = explanation.Text.IndexOf("октаву в игре.", StringComparison.Ordinal);
            bool harmonicVisible = harmonicStart >= 0 && harmonicEnd > harmonicStart
                && explanation.GetPositionFromCharIndex(harmonicEnd + "октаву в игре.".Length - 1).Y + explanation.Font.Height <= explanation.ClientSize.Height;
            check(grid.Rows.Count == 4 && grid.Height > grid.ColumnHeadersHeight + grid.RowTemplate.Height
                && explanation.ReadOnly && explanation.Text.Contains("а не ответ игры") && harmonicVisible && !take.Playback.AudioEvidence.GameConfirmed,
                "3173 acoustic result " + scale + "% shows readable note rows, a visible harmonic warning and explicitly distinguishes audio inference from game acknowledgement");
            bool completeStatuses = grid.Rows.Cast<DataGridViewRow>().All(row =>
                TextRenderer.MeasureText(Convert.ToString(row.Cells[2].Value), row.Cells[2].InheritedStyle.Font,
                    new Size(int.MaxValue, int.MaxValue), TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix).Width + 4 <= grid.Columns[2].Width);
            bool reasonWidth = grid.Columns[3].Width >= grid.Columns[1].Width * 2;
            bool tooltips = grid.ShowCellToolTips && grid.Rows.Cast<DataGridViewRow>().All(row => row.Cells[2].ToolTipText == Convert.ToString(row.Cells[3].Value)
                && row.Cells[3].ToolTipText == Convert.ToString(row.Cells[3].Value));
            check(completeStatuses && reasonWidth && tooltips,
                "3173 acoustic result " + scale + "% keeps short statuses complete, gives details useful width and explicitly exposes full reasons as cell tooltips"
                + (completeStatuses && reasonWidth && tooltips ? "" : "; statuses=" + completeStatuses + "; tooltips=" + tooltips
                    + "; widths=" + string.Join(",", grid.Columns.Cast<DataGridViewColumn>().Select(column => column.Width.ToString()))));
            var filter = Find<CheckBox>(report, "GameAudioOnlyIssues3173"); filter.Checked = true; Settle(report);
            check(grid.Rows.Count == 3 && grid.Rows.Cast<DataGridViewRow>().Any(row => Convert.ToString(row.Cells[3].Value).Contains("MIDI 76")),
                "3173 result filtering " + scale + "% retains wrong-octave, ambiguous and outside-recording rows without altering the complete report");
            filter.Checked = false; Settle(report); CaptureWindow(report, "game-audio-report3173-" + scale); report.Close();
        }
    }

    private static GameAudioTake3173 VisualTake()
    {
        var evidence = new GameAudioEvidenceReport3173 { Status = "partial", Reason = "Сравнён только захваченный фрагмент. Остальная композиция не проверена.",
            SynchronizationAvailable = true, EstimatedAudioOffsetMs = 180, SentTraceNotes = 4, ComparedSentNotes = 3, HeardMatches = 1,
            NotDetectedNotes = 1, UncertainNotes = 1, OutsideCaptureNotes = 1, RecognizedNotes = 3, UnmatchedRecognizedNotes = 1, AmbiguousRecognizedNotes = 1 };
        evidence.Notes.Add(new GameAudioNoteComparison3173 { Sequence = 1, SongTimeMs = 1000, MidiNote = 60, Outcome = "heard_match", Reason = "В аудио распознана нота той же высоты рядом с отправкой." });
        evidence.Notes.Add(new GameAudioNoteComparison3173 { Sequence = 2, SongTimeMs = 2000, MidiNote = 64, Outcome = "not_detected", Reason = "Ожидалась E4 · MIDI 64. Рядом распознана E5 · MIDI 76; это не доказывает потерю ноты игрой." });
        evidence.Notes.Add(new GameAudioNoteComparison3173 { Sequence = 3, SongTimeMs = 3000, MidiNote = 67, Outcome = "uncertain", Reason = "Близкие повторы допускают несколько соответствий; одна атака не подтверждает две отправки." });
        evidence.Notes.Add(new GameAudioNoteComparison3173 { Sequence = 4, SongTimeMs = 10000, MidiNote = 72, Outcome = "outside_capture", Reason = "Нота находится вне записанного фрагмента и не входит в число сравниваемых нот." });
        return new GameAudioTake3173 { Id = Guid.NewGuid().ToString("N"), State = "completed", AnalysisEngine = SongRecognitionEngines3171.BasicPitch,
            Capture = new GameAudioCaptureInfo3173 { Source = "Синтетическое окно пианино и дочерние процессы; пример отчёта", CapturedDurationMs = 10000, ProcessIsolated = true },
            SentNotes = evidence.Notes.Select(note => new GameAudioSentNote3173 { Sequence = note.Sequence, SongTimeMs = note.SongTimeMs,
                CaptureTimeMs = note.SongTimeMs, MidiNote = note.MidiNote, PhysicalKey = 65, Pass = 1 }).ToList(),
            Playback = new PlaybackRunReport { AudioEvidence = evidence } };
    }
    private static GameAudioCaptureResult3173 WriteFixtureWave(string path, long origin, int process, GameAudioCaptureScope3173 scope)
    {
        byte[] pcm = new byte[44100 * 4];
        for (int i = 0; i < 44100; i++) { short value = (short)(2000 * Math.Sin(2 * Math.PI * 440 * i / 44100)); for (int c = 0; c < 2; c++) { pcm[i * 4 + c * 2] = (byte)value; pcm[i * 4 + c * 2 + 1] = (byte)(value >> 8); } }
        using (var writer = new GameAudioWaveWriter3173(path, origin, Stopwatch.Frequency, 1, scope, process))
        { long end = origin + Stopwatch.Frequency; writer.AddPacket(pcm, 44100, 0, 0, (ulong)Math.Round(origin * (10000000.0 / Stopwatch.Frequency)), end, end); return writer.Complete(end, false); }
    }
    private static void ShowScaled(Form form, int scale)
    {
        if (scale == 150)
        {
            var fonts = Descendants(form).Concat(new[] { form }).Select(control => new { Control = control, Font = control.Font }).ToArray();
            form.AutoScaleMode = AutoScaleMode.None; form.Scale(new SizeF(1.5f, 1.5f));
            foreach (var item in fonts) item.Control.Font = new Font(item.Font.FontFamily, item.Font.SizeInPoints * 1.5f, item.Font.Style);
            Console.WriteLine("GUI_SCALE simulated150=true; fonts_and_geometry=1.5; native_monitor_dpi_unchanged");
        }
        Rectangle area = Screen.PrimaryScreen.WorkingArea;
        form.Size = new Size(Math.Min(form.Width, area.Width - 60), Math.Min(form.Height, area.Height - 60));
        form.StartPosition = FormStartPosition.Manual; form.Location = new Point(area.Left + 20, area.Top + 20); form.Show(); Settle(form);
    }
    private static void CheckButtons(Form form, int scale, Action<bool, string> check)
    {
        bool visible = true, readable = true;
        Rectangle client = form.RectangleToScreen(form.ClientRectangle);
        foreach (StudioButton button in Descendants(form).OfType<StudioButton>().Where(button => button.Visible))
        {
            visible &= client.Contains(button.RectangleToScreen(button.ClientRectangle)) && button.Parent.ClientRectangle.Contains(button.Bounds);
            using (var graphics = button.CreateGraphics())
            { var layout = button.GetContentLayout3151(graphics); Size text = TextRenderer.MeasureText(graphics, button.Text, button.Font, new Size(int.MaxValue, int.MaxValue), TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine); readable &= text.Width <= layout.TextBounds.Width && text.Height <= layout.TextBounds.Height; }
        }
        check(visible && readable, "3173 " + form.Name + " " + scale + "% keeps all action hit targets and complete captions visible");
    }
    private static void CaptureWindow(Form form, string name)
    {
        if (name.EndsWith("-125", StringComparison.Ordinal)) return;
        string directory = Environment.GetEnvironmentVariable("PIANINO_AUDIO3173_SCREENSHOTS"); if (string.IsNullOrWhiteSpace(directory)) return;
        Directory.CreateDirectory(directory); form.BringToFront(); Settle(form);
        using (var bitmap = new Bitmap(form.Width, form.Height))
        { form.DrawToBitmap(bitmap, new Rectangle(Point.Empty, bitmap.Size)); bitmap.Save(Path.Combine(directory, name + ".png"), ImageFormat.Png); }
        Console.WriteLine("GUI_CAPTURE method=shown-native-form.DrawToBitmap; file=" + name + ".png");
    }
    private static IEnumerable<Control> Descendants(Control parent)
    { foreach (Control child in parent.Controls) { yield return child; foreach (Control nested in Descendants(child)) yield return nested; } }
    private static T Find<T>(Control parent, string name) where T : Control { return parent.Controls.Find(name, true).OfType<T>().Single(); }
    private static T Field<T>(object target, string name) { return (T)target.GetType().GetField(name, Private).GetValue(target); }
    private static void Set(object target, string name, object value) { target.GetType().GetField(name, Private).SetValue(target, value); }
    private static object Call(object target, string name, params object[] values) { return target.GetType().GetMethod(name, Private).Invoke(target, values); }
    private static void Settle(Form form) { for (int i = 0; i < 4; i++) { form.PerformLayout(); Application.DoEvents(); } }
    private static void Pump(Task task) { Wait(() => task.IsCompleted); task.GetAwaiter().GetResult(); }
    private static void Wait(Func<bool> done)
    { var clock = Stopwatch.StartNew(); while (!done()) { if (clock.ElapsedMilliseconds > 15000) throw new TimeoutException("3173 acoustic GUI fixture did not complete."); Application.DoEvents(); Thread.Sleep(5); } Application.DoEvents(); }
}
