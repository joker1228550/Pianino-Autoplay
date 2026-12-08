using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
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

internal static class PlaybackPause31710GuiRegressionTests
{
    private sealed class Preview : ILocalPreviewTransport
    {
        private readonly TaskCompletionSource<bool> finished = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        private CancellationTokenRegistration registration;
        internal int Pauses, Resumes;
        internal bool Started, Disposed;
        public double PositionMs { get; set; } = 1234;
        public double DurationMs { get { return 10000; } }
        public bool IsPaused { get; private set; }
        public int CurrentSongIndex { get { return -1; } }
        public IReadOnlyList<int> ActiveMidiNotes { get { return new int[0]; } }
        public float Volume { get; set; }
        public Task PlayAsync(PreparedSongDocument prepared, CancellationToken token)
        { Started = true; registration = token.Register(() => finished.TrySetCanceled()); return finished.Task; }
        public Task PlayFromAsync(PreparedSongDocument prepared, double position, CancellationToken token)
        { return PlayFromAsync(prepared, position, false, token); }
        public Task PlayFromAsync(PreparedSongDocument prepared, double position, bool paused, CancellationToken token)
        { PositionMs = position; IsPaused = paused; return PlayAsync(prepared, token); }
        public Task PauseAsync() { Pauses++; IsPaused = true; return Task.CompletedTask; }
        public Task ResumeAsync() { Resumes++; IsPaused = false; return Task.CompletedTask; }
        public Task SeekAsync(double position) { PositionMs = position; return Task.CompletedTask; }
        public void Dispose() { Disposed = true; registration.Dispose(); }
    }
    private sealed class Keyboard : IKeyboardSink, IKeyboardBatchSink
    {
        private readonly object gate = new object();
        private readonly HashSet<VirtualKeyCode> held = new HashSet<VirtualKeyCode>();
        internal int Calls;
        internal int Held { get { lock (gate) return held.Count; } }
        public void KeyDown(VirtualKeyCode key) { lock (gate) { Calls++; held.Add(key); } }
        public void KeyUp(VirtualKeyCode key) { lock (gate) { Calls++; held.Remove(key); } }
        public void SendBatch(IReadOnlyList<KeyboardInput> inputs)
        { foreach (var input in inputs) if (input.Down) KeyDown(input.Key); else KeyUp(input.Key); }
    }

    internal static void Run(Action<bool, string> check)
    {
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var savedSettings = settings.GetType().GetProperties(BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly)
            .Where(p => p.CanRead && p.CanWrite && p.GetIndexParameters().Length == 0).ToDictionary(p => p, p => p.GetValue(settings, null));
        var savedDocument = Autoplayer.CaptureDocument(); var savedSink = Autoplayer.KeyboardSink;
        bool savedLoop = Autoplayer.Loop, savedAutomatic = Autoplayer.AutoTuneKeyboard; var savedMode = Autoplayer.KeyboardMode;
        var keyboard = new Keyboard(); var sessions = new List<Preview>();
        GraphicalUserInterface form = null;
        settings.DraftNotation = ""; settings.StartHotkey = "F2"; settings.StopHotkey = "F3";
        settings.PauseHotkey = "F3"; settings.PauseHotkeyMigrationVersion31710 = 0;
        Autoplayer.KeyboardSink = keyboard; Autoplayer.Loop = false;
        try
        {
            form = new GraphicalUserInterface(); Set(form, "onlineAutomaticEnabled", false);
            Field<GlobalKeyboardHook>(form, "gkh").Dispose(); form.Show(); Application.DoEvents();
            var windows = new ShortcutTestWindows { Main = form.Handle, ForegroundWindow = form.Handle };
            form.PlaybackWindows = windows;
            form.ShortcutNativeState = new ShortcutTestNativeState { Owner = form.Handle, Focus = form.Handle };
            form.PreviewSessionFactory = () => { var preview = new Preview(); sessions.Add(preview); return preview; };
            // R2 exposes the single production transport; hidden legacy controls are
            // deliberately not actionable test proxies for the visible UI.
            var pause = Field<Button>(form, "neonPause3180");
            var start = Field<Button>(form, "neonStart3180");
            var stop = Field<Button>(form, "neonStop3180");
            var destination = Field<StudioSegment3180>(form, "neonDestination3180");
            var method = Field<StudioSegment3180>(form, "neonMode3180");
            var tabs = Field<TabControl>(form, "tabControl1");
            tabs.SelectedTab = Field<TabPage>(form, "MainTabPage");
            check(Field<Keys>(form, "pauseKey") == Keys.F3 && Field<Keys>(form, "stopKey") == Keys.F4 && pause.Visible && stop.Visible && pause.Parent != null,
                "31710 the ordinary existing installation exposes main Pause with F3 and separate F4 Stop");
            Press(form, Keys.F3); Application.DoEvents();
            check(!Autoplayer.IsPlaying && sessions.Count == 0 && !pause.Enabled,
                "31710 F3 while idle neither starts a song nor creates a preview session");

            Autoplayer.RestoreDocument(new SongDocument { Notes = "123" }); form.UpdateEverything();
            destination.SelectItem(1, true); method.SelectItem(0, true);
            Call(form, "RefreshNeonPlayback3180"); start.PerformClick();
            Wait(() => sessions.Count == 1 && sessions[0].Started);
            var first = sessions[0];
            first.PositionMs = 1234;
            Press(form, Keys.F3); Wait(() => first.IsPaused && pause.Text == "Продолжить · F3");
            check(first.Pauses == 1 && first.PositionMs == 1234 && keyboard.Calls == 0,
                "31710 F3 pauses the active main local preview at its existing position without game input");
            pause.PerformClick(); Wait(() => !first.IsPaused);
            check(first.Resumes == 1 && sessions.Count == 1 && first.PositionMs == 1234,
                "31710 the main Continue button resumes the same preview session and position");

            tabs.SelectedTab = Field<TabPage>(form, "PianoOnlineTabPage");
            Pump(Field<Task>(form, "studioTabTransitionTask"));
            pause.Focus();
            Press(form, Keys.F3); Wait(() => first.IsPaused);
            check(first.Pauses == 2 && ReferenceEquals(first, Field<ILocalPreviewSession>(form, "localPreviewSession")),
                "3180 switching to Preview keeps the same active owner and F3 pauses it");
            tabs.SelectedTab = Field<TabPage>(form, "SettingsTabPage");
            Pump(Field<Task>(form, "studioTabTransitionTask"));
            pause.Focus();
            Press(form, Keys.F3); Wait(() => !first.IsPaused);
            Press(form, Keys.F3); Wait(() => first.IsPaused);
            check(first.Pauses == 3 && first.PositionMs == 1234,
                "3180 F3 in another application section resumes and pauses the same local preview position");
            windows.ForegroundWindow = windows.Other;
            check(!Press(form, Keys.F3).Handled && first.IsPaused,
                "31710 an unrelated foreground application cannot trigger local or game pause");
            windows.ForegroundWindow = windows.Main;
            tabs.SelectedTab = Field<TabPage>(form, "MainTabPage");
            object oldOwner = Call(form, "CapturePauseOwner31710");
            Pump((Task)Call(form, "StopManagedPlaybackAsync"));
            Wait(() => first.Disposed);
            destination.SelectItem(1, true); method.SelectItem(0, true);
            Call(form, "RefreshNeonPlayback3180"); start.PerformClick();
            Wait(() => sessions.Count == 2 && sessions[1].Started);
            Pump((Task)Call(form, "ToggleActivePause31710Async", oldOwner));
            check(!sessions[1].IsPaused && sessions[1].Pauses == 0,
                "31710 a queued pause for an earlier local session cannot pause its replacement");
            stop.PerformClick(); Wait(() => sessions[1].Disposed);

            var notes = new List<TimedNoteEvent>();
            for (int i = 0; i < 3; i++)
            { char character; PianoKeyboardLayout.TryGetCharacter(60 + i * 2, out character);
                notes.Add(new TimedNoteEvent { StartMs = i * 3000, DurationMs = 1000, MidiNoteNumber = 60 + i * 2, Character = character, Velocity = 90 }); }
            Autoplayer.RestoreDocument(new SongDocument { Notes = SongDocumentCodec.BuildTimedNotation(notes), TimedNotes = notes,
                DurationMs = 8000, TimingReferenceNormalMs = 200 }); form.UpdateEverything();
            Call(form, "RememberKeyboardTarget", windows.Game);
            int countdown = 0;
            form.StudioCountdownDelay = (milliseconds, token) =>
            { token.ThrowIfCancellationRequested(); if (++countdown % 3 == 0) windows.ForegroundWindow = windows.Game; return Task.CompletedTask; };
            destination.SelectItem(0, true); method.SelectItem(0, true);
            Call(form, "RefreshNeonPlayback3180"); start.PerformClick();
            Wait(() => Autoplayer.ActiveTransport31710 != null && keyboard.Calls > 0);
            PlaybackEngine engine = Autoplayer.ActiveTransport31710;
            Press(form, Keys.F3); Wait(() => engine.IsPauseAcknowledged31710);
            double position = engine.PositionMs;
            check(keyboard.Held == 0 && Autoplayer.IsPlaying && ReferenceEquals(engine, Autoplayer.ActiveTransport31710),
                "31710 F3 pauses the active game engine without completing or replacing its task");
            int callsBeforeBackground = keyboard.Calls;
            windows.ForegroundWindow = windows.Other;
            PumpMilliseconds3183(150);
            check(engine.IsPauseAcknowledged31710 && engine.IsPaused31710 && engine.PositionMs == position
                && keyboard.Calls == callsBeforeBackground && ReferenceEquals(engine, Autoplayer.ActiveTransport31710)
                && Field<string>(form, "lastPlaybackError") == null,
                "3183 F3 followed by Alt+Tab preserves the same paused game owner and does not report an error");
            check(!Press(form, Keys.F3).Handled && engine.IsPaused31710,
                "3183 unrelated foreground cannot consume or execute a Pianino resume shortcut");
            windows.ForegroundWindow = windows.Game; PumpMilliseconds3183(80);
            check(engine.IsPaused31710 && engine.PositionMs == position,
                "3183 returning to the game does not automatically resume a manually paused score");
            Press(form, Keys.F3); Wait(() => !engine.IsPaused31710);
            check(engine.PositionMs >= position && ReferenceEquals(engine, Autoplayer.ActiveTransport31710),
                "31710 a second physical F3 resumes the same game transport");
            windows.ForegroundWindow = windows.Other;
            Wait(() => engine.IsPauseAcknowledged31710);
            double backgroundPosition = engine.PositionMs; int backgroundCalls = keyboard.Calls;
            PumpMilliseconds3183(120);
            check(engine.IsPaused31710 && engine.PositionMs == backgroundPosition && keyboard.Calls == backgroundCalls && keyboard.Held == 0,
                "3183 Alt+Tab during active playback pauses at a safe boundary and releases held keys");
            windows.ForegroundWindow = windows.Game; PumpMilliseconds3183(50);
            Press(form, Keys.F3); Wait(() => !engine.IsPaused31710);
            windows.ForegroundWindow = windows.Main;
            Wait(() => engine.IsPauseAcknowledged31710 && pause.Text == "Продолжить · F3");
            check(keyboard.Held == 0, "31710 returning to Pianino safely releases game input for the main Pause control");
            SaveScreenshot(form, "main-pause31710.png");
            int beforeCountdown = countdown;
            pause.PerformClick(); Wait(() => !engine.IsPaused31710);
            check(countdown == beforeCountdown + 3 && windows.ForegroundWindow == windows.Game,
                "31710 Continue from the main page uses the existing three-step return-to-game countdown");
            Press(form, Keys.F3); Wait(() => engine.IsPauseAcknowledged31710);
            Press(form, Keys.F4); Wait(() => !Autoplayer.IsPlaying && Field<CancellationTokenSource>(form, "playbackCancellation") == null);
            check(keyboard.Held == 0 && Autoplayer.ActiveTransport31710 == null,
                "31710 the distinct F4 Stop cancels and cleans up a paused game session");
            windows.ForegroundWindow = windows.Game; start.PerformClick();
            Wait(() => Autoplayer.ActiveTransport31710 != null && !ReferenceEquals(engine, Autoplayer.ActiveTransport31710));
            engine = Autoplayer.ActiveTransport31710;
            Press(form, Keys.F3); Wait(() => engine.IsPauseAcknowledged31710);
            var reporter = Field<DiagnosticOperationErrorReporter>(form, "operationErrorReporter");
            Pump(reporter.FlushAsync());
            var recent = reporter.GetType().GetField("recent", BindingFlags.NonPublic | BindingFlags.Instance);
            int beforeReports = ((System.Collections.IDictionary)recent.GetValue(reporter)).Count;
            windows.GameOpen = false;
            Wait(() => !Autoplayer.IsPlaying && Field<CancellationTokenSource>(form, "playbackCancellation") == null);
            Pump(reporter.FlushAsync());
            check(keyboard.Held == 0 && Field<bool>(form, "lastPlaybackFocusLost3183")
                && Field<Label>(form, "PlaylistStatusLabel").ForeColor != StudioTheme.Error
                && ((System.Collections.IDictionary)recent.GetValue(reporter)).Count == beforeReports,
                "3183 closing the captured window ends the paused owner without creating duplicate critical error records");
            windows.GameOpen = true; windows.ForegroundWindow = windows.Main;
        }
        finally
        {
            if (form != null)
            {
                Pump((Task)Call(form, "StopManagedPlaybackAsync"));
                Autoplayer.SongWasInteruptedByException -= (AutoplayerExceptionEvent)Delegate.CreateDelegate(typeof(AutoplayerExceptionEvent), form, "ExceptionHandler");
                Autoplayer.NotePlaying -= (AutoplayerNoteIndexEvent)Delegate.CreateDelegate(typeof(AutoplayerNoteIndexEvent), form, "OnNotePlaying");
                Field<CancellationTokenSource>(form, "lifetimeCancellation").Cancel();
                Field<System.Windows.Forms.Timer>(form, "editorParseTimer").Dispose(); form.Hide(); form.Dispose();
            }
            Autoplayer.FocusValidator = null; Autoplayer.PauseForOwnerFocus31710 = null;
            Autoplayer.KeyboardSink = savedSink; Autoplayer.RestoreDocument(savedDocument); Autoplayer.Loop = savedLoop;
            Autoplayer.KeyboardMode = savedMode; Autoplayer.AutoTuneKeyboard = savedAutomatic;
            foreach (var setting in savedSettings) setting.Key.SetValue(settings, setting.Value, null);
        }
    }
    private static void SaveScreenshot(Form form, string name)
    {
        string directory = Environment.GetEnvironmentVariable("PIANINO_MANUAL31710_SCREENSHOTS");
        if (string.IsNullOrEmpty(directory)) return;
        Directory.CreateDirectory(directory);
        using (var bitmap = new Bitmap(form.Width, form.Height))
        { form.DrawToBitmap(bitmap, new Rectangle(0, 0, bitmap.Width, bitmap.Height)); bitmap.Save(Path.Combine(directory, name)); }
    }
    private static KeyEventArgs Press(GraphicalUserInterface form, Keys key)
    { var args = new KeyEventArgs(key); Call(form, "GKS_KeyDown", null, args); return args; }
    private static T Field<T>(object target, string name)
    { return (T)target.GetType().GetField(name, BindingFlags.NonPublic | BindingFlags.Instance).GetValue(target); }
    private static void Set(object target, string name, object value)
    { target.GetType().GetField(name, BindingFlags.NonPublic | BindingFlags.Instance).SetValue(target, value); }
    private static object Call(object target, string name, params object[] arguments)
    {
        var method = target.GetType().GetMethods(BindingFlags.NonPublic | BindingFlags.Instance)
            .Single(candidate => candidate.Name == name && candidate.GetParameters().Length == arguments.Length
                && candidate.GetParameters().Select((parameter, index) => arguments[index] == null
                    || parameter.ParameterType.IsInstanceOfType(arguments[index])).All(match => match));
        try { return method.Invoke(target, arguments); }
        catch (TargetInvocationException error) { throw error.InnerException ?? error; }
    }
    private static void Pump(Task task) { Wait(() => task.IsCompleted); task.GetAwaiter().GetResult(); }
    private static void PumpMilliseconds3183(int milliseconds)
    {
        var clock = Stopwatch.StartNew();
        while (clock.ElapsedMilliseconds < milliseconds) { Application.DoEvents(); Thread.Sleep(2); }
    }
    private static void Wait(Func<bool> condition)
    {
        var clock = Stopwatch.StartNew();
        while (!condition()) { Application.DoEvents(); Thread.Sleep(2); if (clock.ElapsedMilliseconds > 10000) throw new TimeoutException("Pause GUI operation timed out."); }
        Application.DoEvents();
    }
}
