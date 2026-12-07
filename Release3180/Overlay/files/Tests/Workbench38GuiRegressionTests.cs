using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.Core.Updates;
using Tower_Unite_Instrument_Autoplayer.GUI;

internal static class Workbench38GuiRegressionTests
{
    private const BindingFlags Flags = BindingFlags.Instance | BindingFlags.NonPublic;
    public static void Run(Action<bool, string> check)
    {
        using (var form = new GraphicalUserInterface())
        {
            Set(form, "onlineAutomaticEnabled", false); form.Show(); Pump();
            Autoplayer.RestoreDocument(new SongDocument { Notes = "abc" }); form.UpdateEverything();
            var view = (Control)Get(form, "NoteTextBox");
            var requests = new List<Tuple<SongDocument, CancellationToken, TaskCompletionSource<PreparedSongDocument>>>();
            var originalPreparer = Get(form, "editorDocumentPreparer");
            Set(form, "editorDocumentPreparer", new Func<SongDocument, CancellationToken, Task<PreparedSongDocument>>((source, token) =>
            { var completion = new TaskCompletionSource<PreparedSongDocument>(); requests.Add(Tuple.Create(source, token, completion)); return completion.Task; }));
            string first = string.Concat(Enumerable.Repeat("[adg]", 2200));
            string second = string.Concat(Enumerable.Repeat("[qet]", 2300));
            view.Text = first; Call(form, "BeginEditorPreparation");
            WaitFor(() => requests.Count == 1);
            Task old = (Task)Get(form, "editorPreparationTask");
            check(!(bool)view.GetType().GetProperty("ReadOnly").GetValue(view) && (bool)Get(form, "editorPreparationPending")
                && Autoplayer.CurrentNotation == "abc", "large manual preparation keeps the editor usable and leaves the committed document intact until completion");
            view.Text = second; Call(form, "BeginEditorPreparation"); WaitFor(() => requests.Count == 2);
            check(requests[0].Item2.IsCancellationRequested, "a newer edit cancels the previous preparation owner immediately");
            requests[1].Item3.SetResult(SongDocumentCodec.Prepare(requests[1].Item1));
            WaitFor(() => !(bool)Get(form, "editorPreparationPending") && Autoplayer.CurrentNotation == second);
            requests[0].Item3.SetResult(SongDocumentCodec.Prepare(requests[0].Item1)); WaitFor(() => old.IsCompleted);
            check(Autoplayer.CurrentNotation == second && view.Text == second, "a stale older parse completing last cannot replace the newer score or visible draft");
            Set(form, "editorDocumentPreparer", originalPreparer);
            view.Text = second + "["; Call(form, "BeginEditorPreparation");
            WaitFor(() => !(bool)Get(form, "editorPreparationPending"));
            check((bool)Get(form, "editorHasError") && view.Text == second + "[" && Autoplayer.CurrentNotation == second,
                "background validation preserves invalid manual text and the last valid document separately");
            view.Text = "abc"; Call(form, "MakeSong");
            check(!(bool)Get(form, "editorHasError") && Autoplayer.CurrentNotation == "abc", "a corrected short draft recovers from a failed large asynchronous parse");
            var music = (Control)Get(form, "musicWorkspaceButton"); var tools = (Control)Get(form, "workbenchMenuButton");
            // Other real-window scenarios can save a compact workspace. Direct
            // secondary actions deliberately move into Tools in that layout, so
            // exercise both actual viewports without depending on prior fixtures.
            Rectangle previousBounds = form.Bounds;
            FormWindowState previousWindowState = form.WindowState;
            try
            {
                form.WindowState = FormWindowState.Normal;
                form.ClientSize = new Size(1720, 1000); Pump();
                check(NeonUiTestRoutes3180.FullyVisible(music) && NeonUiTestRoutes3180.FullyVisible(tools)
                    && music.FindForm() == form && tools.FindForm() == form,
                    "music workspace and diagnostic/update tools are reachable from the actual studio window");
                form.Size = form.MinimumSize; Pump();
                check(NeonUiTestRoutes3180.FullyVisible(music) && NeonUiTestRoutes3180.FullyVisible(tools) && tools.Enabled
                    && tools.FindForm() == form && music.Parent.Name == "NeonScore3180",
                    "compact studio preserves both the real Tracks action and complete Tools entry point in their visible owners");
            }
            finally { form.Bounds = previousBounds; form.WindowState = previousWindowState; Pump(); }
            var tabs = (TabControl)Get(form, "tabControl1"); tabs.SelectedIndex = 7; Pump();
            check(((Control)Get(form, "previewSourceMode")).Visible && ((Control)Get(form, "previewWorkspaceButton")).Visible,
                "monitor exposes both A/B source choice and the fragment workspace without a hidden control");
            var transportKeys = ((Utilities.GlobalKeyboardHook)Get(form, "gkh")).HookedKeys;
            check((bool)Get(form, "studioTransportAllowed") && transportKeys.Count == 3 && transportKeys.Distinct().Count() == 3
                && transportKeys.Contains((Keys)Get(form, "startKey")) && transportKeys.Contains((Keys)Get(form, "pauseKey"))
                && transportKeys.Contains((Keys)Get(form, "stopKey")) && Get(form, "playbackCancellation") == null
                && Get(form, "localPreviewCancellation") == null,
                "3180 opening Preview registers the shared Play/Pause/Stop bindings without starting any session");
            form.Hide();
        }

        var profile = new KeyboardExecutionProfile { Name = "Saved game", GameWindowTitle = "Chosen window" };
        using (var form = new ExecutionProfileForm(new KeyboardProfileCollection(), profile))
        {
            form.Show(); Pump();
            Task task = (Task)Call(form, "MeasureAsync"); Set(form, "measuring", task); form.Close();
            WaitFor(() => task.IsCompleted && form.IsDisposed);
            check(task.IsCompleted && !task.IsFaulted && string.IsNullOrEmpty(form.SelectedProfile.MeasuredUtc),
                "closing timer calibration immediately after start cancels before a measurement can be published");
        }
        foreach (string method in new[] { "RunStudioAsync", "RunPlaybackAsync" })
            using (var form = new DiagnosticsForm(null, null))
            {
                form.Show(); Pump(); Task task = (Task)Call(form, method); Set(form, "operation", task); form.Close();
                WaitFor(() => task.IsCompleted && form.IsDisposed);
                check(!task.IsFaulted && Get(form, "report") == null,
                    "immediate close cancels queued diagnostic " + method + " without starting external input or publishing a success");
            }
        using (var form = new ExecutionProfileForm(new KeyboardProfileCollection(), profile))
        {
            form.Show(); Pump();
            check(form.SelectedProfile.GameWindowTitle == "Chosen window", "opening a saved profile preserves its previously selected game window title");
            Task task = (Task)Call(form, "MeasureAsync"); Set(form, "measuring", task);
            WaitFor(() => task.IsCompleted);
            check(!task.IsFaulted && !string.IsNullOrEmpty(form.SelectedProfile.MeasuredUtc)
                && form.SelectedProfile.MeasuredTimerMaxMs >= form.SelectedProfile.MeasuredTimerP99Ms
                && !form.SelectedProfile.HasGameConfirmation,
                "successful timer measurement publishes real timing evidence without claiming that the game heard notes");
            form.Close(); Pump();
        }
        using (var form = new DiagnosticsForm(null, null))
        {
            form.Show(); Pump();
            string notation = Autoplayer.CurrentNotation;
            Task task = (Task)Call(form, "RunStudioAsync"); Set(form, "operation", task); WaitFor(() => task.IsCompleted);
            object report = Get(form, "report");
            check(report != null && (bool)report.GetType().GetProperty("FullTextPreserved").GetValue(report)
                && (bool)report.GetType().GetProperty("EditPassed").GetValue(report)
                && (bool)report.GetType().GetProperty("UndoPassed").GetValue(report)
                && Autoplayer.CurrentNotation == notation,
                "built-in Studio diagnostic exercises a real 100000-character editor and undo without changing the loaded song");
            task = (Task)Call(form, "RunPlaybackAsync"); Set(form, "operation", task); WaitFor(() => task.IsCompleted);
            var probe = Get(form, "report") as PlaybackDiagnosticProbe;
            check(probe != null && probe.Passed && probe.RecordedAttacks == probe.ExpectedAttacks && probe.AllKeysReleased
                && Autoplayer.CurrentNotation == notation,
                "built-in playback diagnostic completes its real-clock sequence with every recorded attack and every key released");
            form.Close(); Pump();
        }
        using (var form = new UpdateForm(AppDomain.CurrentDomain.BaseDirectory))
        {
            form.Show(); Pump();
            check(form.Controls.Count > 0 && form.PreparedUpdate == null && !form.IsRollbackRequested,
                "update manager opens without automatically downloading, replacing or rolling back installed files");
            var channel = (Control)Get(form, "channelPanel");
            var explanation = (TextBox)Get(form, "details");
            var install = (Button)Get(form, "installButton");
            var coordinator = (AutomaticUpdateCoordinator)Get(form, "coordinator");
            check(!channel.Visible && !install.Enabled && !install.Visible
                && !((Button)Get(form, "downloadButton")).Visible
                && coordinator.Settings.HasTrustedChannel && OfficialUpdateChannel313.Matches(coordinator.Settings)
                && ((TextBox)Get(form, "feedUrl")).Text == coordinator.Settings.GetFeedUrl()
                && ((ComboBox)Get(form, "updateMode")).SelectedIndex == (int)coordinator.Settings.Mode
                && explanation.Text.Contains("После проверки") && explanation.Text.Contains("сохраняются")
                && explanation.Text.Contains("Одна копия сохраняется для отката")
                && Get(form, "operation") == null && !coordinator.IsBusy,
                "current update view uses the embedded trusted channel, explains preserved work and rollback retention, and starts no check or installation on opening");
            form.Size = form.MinimumSize; Pump();
            var actionButtons = new[] { "checkButton", "cancelButton" }
                .Select(name => (Button)Get(form, name)).ToArray();
            check(actionButtons.All(button => button.Visible && button.Parent.ClientRectangle.Contains(button.Bounds) && CaptionFits(button))
                && actionButtons.Select(button => 2 * button.Top + button.Height).Distinct().Count() == 1
                && !actionButtons[0].Bounds.IntersectsWith(actionButtons[1].Bounds)
                && !((Button)Get(form, "localButton")).Visible && !((Button)Get(form, "rollbackButton")).Visible,
                "current update actions align their measured centers and retain full captions and hit targets at minimum size while optional ZIP and rollback actions stay collapsed");
            ((Button)Get(form, "channelToggle")).PerformClick(); Pump();
            var advanced = new[] { "localButton", "rollbackButton" }.Select(name => (Button)Get(form, name)).ToArray();
            check(channel.Visible && ((Control)Get(form, "feedUrl")).Visible
                && channel.ClientRectangle.Contains(((Control)Get(form, "feedUrl")).Bounds)
                && channel.ClientRectangle.Contains(((Control)Get(form, "channelImportButton")).Bounds)
                && advanced.All(button => button.Visible && button.Parent.ClientRectangle.Contains(button.Bounds)
                    && channel.ClientRectangle.Contains(button.Parent.Bounds) && CaptionFits(button))
                && advanced.Select(button => 2 * button.Top + button.Height).Distinct().Count() == 1
                && !advanced[0].Bounds.IntersectsWith(advanced[1].Bounds)
                && Get(form, "operation") == null && !coordinator.IsBusy && form.PreparedUpdate == null,
                "expanding advanced update actions reveals unclipped channel, ZIP and rollback controls without starting a check or installation");
            form.Close(); Pump(); check(form.IsDisposed, "idle update manager closes cleanly");
        }
    }
    private static bool CaptionFits(Button button)
    {
        var studio = button as StudioButton;
        if (studio == null) return false;
        using (var graphics = studio.CreateGraphics())
        {
            var layout = studio.GetContentLayout3151(graphics);
            bool wrap = studio.WrapCaption || studio.Text.IndexOfAny(new[] { '\r', '\n' }) >= 0;
            var measured = TextRenderer.MeasureText(graphics, studio.Text, studio.Font,
                new Size(wrap ? Math.Max(1, layout.TextBounds.Width) : int.MaxValue, int.MaxValue),
                TextFormatFlags.NoPrefix | (wrap ? TextFormatFlags.WordBreak : TextFormatFlags.SingleLine));
            return measured.Width <= layout.TextBounds.Width && measured.Height <= layout.TextBounds.Height;
        }
    }
    private static object Get(object target, string name) { return target.GetType().GetField(name, Flags).GetValue(target); }
    private static void Set(object target, string name, object value) { target.GetType().GetField(name, Flags).SetValue(target, value); }
    private static object Call(object target, string name) { return target.GetType().GetMethod(name, Flags).Invoke(target, null); }
    private static void Pump() { Application.DoEvents(); Application.DoEvents(); }
    private static void WaitFor(Func<bool> ready)
    { var timer = Stopwatch.StartNew(); while (!ready()) { Pump(); Thread.Sleep(2); if (timer.ElapsedMilliseconds > 10000) throw new TimeoutException("Workbench GUI operation did not finish."); } Pump(); }
}
