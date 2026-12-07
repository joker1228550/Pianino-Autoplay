using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;

// Exercises the actual monitor buttons and the large-score parser boundary
// with controlled completion. No audio device, game input or network is used.
internal static class PreviewPreparation3163GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;

    internal static void Run(GraphicalUserInterface form, Action<bool, string> check)
    {
        RunOnSurface3180(form, false, (passed, message) => check(passed, "Preview: " + message));
        RunOnSurface3180(form, true, (passed, message) => check(passed, "Main-local: " + message));
    }

    // Each surface gets fresh parser requests, sessions and saved state. The
    // shared production start goes through its genuine Main/Preview controller.
    private static void RunOnSurface3180(GraphicalUserInterface form, bool main, Action<bool, string> check)
    {
        var saved = Autoplayer.CaptureDocument();
        var factory = form.PreviewSessionFactory;
        var preparer = Field<Func<SongDocument, CancellationToken, Task<PreparedSongDocument>>>(form, "editorDocumentPreparer");
        var requests = new List<Preparation>(); var sessions = new List<Session>(); var pending = new List<Task>();
        var editor = Field<NotationEditor>(form, "NoteTextBox");
        var play = Field<Button>(form, "neonStart3180");
        var stop = Field<Button>(form, "neonStop3180");
        try
        {
            Field<TabControl>(form, "tabControl1").SelectedTab = Field<TabPage>(form, main ? "MainTabPage" : "PianoOnlineTabPage");
            NeonUiTestRoutes3180.Pump(Field<Task>(form, "studioTabTransitionTask"));
            NeonUiTestRoutes3180.LocalAutomatic(form);
            Set(form, "editorDocumentPreparer", new Func<SongDocument, CancellationToken, Task<PreparedSongDocument>>((source, token) => {
                var request = new Preparation { Source = source, Token = token }; requests.Add(request); return request.Completion.Task;
            }));
            form.PreviewSessionFactory = () => { var session = new Session(); sessions.Add(session); return session; };
            Restore(form, new SongDocument { Notes = "123" });
            string large = string.Concat(Enumerable.Repeat("[adg] ", 1600));
            long revision = Autoplayer.CurrentDocumentRevision;
            editor.Text = large; play.PerformClick(); Wait(() => requests.Count == 1);
            bool dispatched = false; form.BeginInvoke((Action)(() => dispatched = true)); Wait(() => dispatched);
            Task duplicate = (Task)Call(form, "StartNeonPlayback3180Async"); pending.Add(duplicate);
            play.PerformClick();
            check(!play.Enabled && Field<StudioNeonNowPlaying3180>(form, "neonNowPlaying3180").DetailText3180 == "Подготовка…" && stop.Enabled && !editor.ReadOnly
                && requests.Count == 1 && sessions.Count == 0 && duplicate.IsCompleted
                && Autoplayer.CurrentDocumentRevision == revision && Autoplayer.CurrentNotation == "123",
                "3163 a large pasted score uses asynchronous preview preparation, keeps UI dispatch and editing responsive, exposes Stop, and coalesces duplicate starts");
            requests[0].Complete(); Wait(() => sessions.Count == 1 && sessions[0].Started);
            check(sessions[0].Notes == large && Autoplayer.CurrentNotation == large && !requests[0].Token.IsCancellationRequested
                && Field<int>(form, "neonPlaybackOrigin3180") == (main ? 0 : 7),
                "3163 preview starts the complete latest pasted score after its single background commit");
            stop.PerformClick(); Wait(() => sessions[0].Disposed && !stop.Enabled && play.Enabled);

            // A real parser failure must preserve both the user's draft and the
            // last valid document; it must never open an audio session.
            string valid = Autoplayer.CurrentNotation;
            editor.Text = large + "[";
            Task invalid = (Task)Call(form, "StartNeonPlayback3180Async"); pending.Add(invalid);
            Wait(() => requests.Count == 2); requests[1].Complete(); Pump(invalid);
            check(Field<bool>(form, "editorHasError") && editor.Text == large + "["
                && Autoplayer.CurrentNotation == valid && sessions.Count == 1
                && Field<object>(form, "localPreviewEditorRequest3163") == null && !stop.Enabled,
                "3163 invalid asynchronous preview preparation retains the invalid draft and last valid song without audio or stuck preparation controls");

            editor.Text = large + "2";
            Task stale = (Task)Call(form, "StartNeonPlayback3180Async"); pending.Add(stale);
            Wait(() => requests.Count == 3);
            editor.Text = "456"; Call(form, "MakeSong"); requests[2].Complete(); Pump(stale);
            check(requests[2].Token.IsCancellationRequested && editor.Text == "456"
                && Autoplayer.CurrentNotation == "456" && sessions.Count == 1 && play.Enabled && !stop.Enabled
                && !Field<Label>(form, "pianoModeLabel").Text.Contains("Проверяю ноты"),
                "3163 editing during preview preparation cancels the old source and prevents late audio from replacing the newer score");

            // This transition deliberately has the same source text and exactly
            // one revision/generation increment as a successful editor commit.
            // Its distinct parser generation must still invalidate the old Play.
            editor.Text = large + "3";
            Task replaced = (Task)Call(form, "StartNeonPlayback3180Async"); pending.Add(replaced);
            Wait(() => requests.Count == 4);
            string sameText = editor.Text;
            Restore(form, new SongDocument { Notes = sameText, NormalDelayMs = 200 });
            revision = Autoplayer.CurrentDocumentRevision;
            requests[3].Complete(); Pump(replaced);
            check(requests[3].Token.IsCancellationRequested && Autoplayer.CurrentNotation == sameText
                && Autoplayer.CurrentDocumentRevision == revision && sessions.Count == 1 && play.Enabled && !stop.Enabled
                && !Field<Label>(form, "pianoModeLabel").Text.Contains("Проверяю ноты"),
                "3163 opening another document with identical text cannot revive an earlier pending preview request");

            editor.Text = large + "4"; play.PerformClick(); Wait(() => requests.Count == 5);
            check(stop.Enabled && !play.Enabled && Field<object>(form, "localPreviewEditorRequest3163") != null,
                "3163 the real monitor Stop button is available before an audio cancellation owner exists");
            stop.PerformClick(); Application.DoEvents();
            check(Field<object>(form, "localPreviewEditorRequest3163") == null && !stop.Enabled
                && play.Enabled && play.Text != "Подготовка…" && !requests[4].Token.IsCancellationRequested
                && !Field<Label>(form, "pianoModeLabel").Text.Contains("Проверяю ноты"),
                "3163 clicking the real Stop button immediately retires pending preview intent while independent note validation continues");
            requests[4].Complete(); Pump(Field<Task>(form, "editorPreparationTask")); Application.DoEvents();
            check(Autoplayer.CurrentNotation == large + "4" && sessions.Count == 1
                && Field<CancellationTokenSource>(form, "localPreviewCancellation") == null && play.Enabled && !stop.Enabled,
                "3163 late completion after the user's Stop commits the checked score without starting sound or leaving transport controls busy");

            // Stop retires the first accepted epoch without waiting for its
            // parser. A subsequent start owns a different request; the old
            // shared transport's finally must not clear that new pending state.
            editor.Text = large + "5";
            Task oldStart = (Task)Call(form, "StartNeonPlayback3180Async"); pending.Add(oldStart);
            Wait(() => requests.Count == 6);
            object oldIntent = Field<object>(form, "localPreviewEditorRequest3163");
            long oldEpoch = Field<long>(form, "neonStartEpoch3180");
            stop.PerformClick(); Application.DoEvents();
            editor.Text = large + "6";
            Task newStart = (Task)Call(form, "StartNeonPlayback3180Async"); pending.Add(newStart);
            Wait(() => requests.Count == 7);
            object newIntent = Field<object>(form, "localPreviewEditorRequest3163");
            long newEpoch = Field<long>(form, "neonStartEpoch3180");
            requests[5].Complete(); Pump(oldStart);
            check(oldIntent != null && newIntent != null && !ReferenceEquals(oldIntent, newIntent)
                && newEpoch != oldEpoch && Field<long>(form, "neonStartEpoch3180") == newEpoch
                && ReferenceEquals(newIntent, Field<object>(form, "localPreviewEditorRequest3163"))
                && Field<bool>(form, "neonStartPending3180") && !play.Enabled && stop.Enabled
                && !requests[6].Token.IsCancellationRequested && sessions.Count == 1,
                "3180 old Stop/parser completion/finally cannot retire a newer shared start request or re-enable Play while it is pending");
            requests[6].Complete(); Wait(() => sessions.Count == 2 && sessions[1].Started);
            check(sessions[1].Notes == large + "6" && Autoplayer.CurrentNotation == large + "6"
                && Field<int>(form, "neonPlaybackOrigin3180") == (main ? 0 : 7)
                && Field<object>(form, "localPreviewEditorRequest3163") == null,
                "3180 the newer start alone opens its complete score with the original Main/Preview provenance");
            stop.PerformClick(); Wait(() => sessions[1].Disposed); Pump(newStart);
        }
        finally
        {
            Pump((Task)Call(form, "StopLocalPreviewAsync")); Call(form, "CancelEditorPreparation");
            foreach (var request in requests) request.Complete();
            foreach (var task in pending) Pump(task);
            foreach (var session in sessions) session.Release();
            Set(form, "editorDocumentPreparer", preparer); form.PreviewSessionFactory = factory;
            Restore(form, saved);
        }
    }

    private sealed class Preparation
    {
        internal SongDocument Source;
        internal CancellationToken Token;
        internal readonly TaskCompletionSource<PreparedSongDocument> Completion =
            new TaskCompletionSource<PreparedSongDocument>(TaskCreationOptions.RunContinuationsAsynchronously);
        internal void Complete()
        {
            if (Completion.Task.IsCompleted) return;
            try { Completion.TrySetResult(SongDocumentCodec.Prepare(Source)); }
            catch (Exception error) { Completion.TrySetException(error); }
        }
    }

    private sealed class Session : ILocalPreviewSession
    {
        private readonly TaskCompletionSource<bool> finished = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        private CancellationTokenRegistration cancellation;
        internal bool Started, Disposed;
        internal string Notes;
        public double PositionMs { get { return 0; } }
        public double DurationMs { get { return 1000; } }
        public int CurrentSongIndex { get { return -1; } }
        public IReadOnlyList<int> ActiveMidiNotes { get { return new int[0]; } }
        public float Volume { get; set; }
        public Task PlayAsync(PreparedSongDocument document, CancellationToken token)
        { Notes = document.Document.Notes; Started = true; cancellation = token.Register(() => finished.TrySetCanceled()); return finished.Task; }
        internal void Release() { finished.TrySetCanceled(); }
        public void Dispose() { Disposed = true; cancellation.Dispose(); }
    }

    private static void Restore(GraphicalUserInterface form, SongDocument document)
    {
        Autoplayer.RestoreDocument(document); Set(form, "documentGeneration", Field<int>(form, "documentGeneration") + 1);
        form.UpdateEverything(); Call(form, "SetDocumentBusyControls");
    }
    private static T Field<T>(object value, string name) { return (T)value.GetType().GetField(name, Private).GetValue(value); }
    private static void Set(object value, string name, object item) { value.GetType().GetField(name, Private).SetValue(value, item); }
    private static object Call(object value, string name, params object[] args)
    { try { return value.GetType().GetMethod(name, Private).Invoke(value, args); } catch (TargetInvocationException error) { throw error.InnerException ?? error; } }
    private static void Pump(Task task) { Wait(() => task.IsCompleted); task.GetAwaiter().GetResult(); }
    private static void Wait(Func<bool> done)
    { var clock = Stopwatch.StartNew(); while (!done()) { if (clock.Elapsed.TotalSeconds > 15) throw new TimeoutException("3163 preview preparation did not complete"); Application.DoEvents(); Thread.Sleep(1); } Application.DoEvents(); }
}
