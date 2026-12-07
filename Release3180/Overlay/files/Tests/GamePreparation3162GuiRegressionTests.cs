using System;
using System.Collections.Generic;
using System.Configuration;
using System.Diagnostics;
using System.Drawing;
using System.Linq;
using System.IO;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

// Explicit slowdown opt-in, read-only preparation, source preservation and actual
// scaled controls. The outer GUI harness supplies a fresh isolated profile.
internal static class GamePreparation3162GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;
    private sealed class NoInput : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Preparation cannot inject keys."); }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }

    internal static void Run(Action<bool, string> check)
    {
        int ownerThread = Thread.CurrentThread.ManagedThreadId;
        RequireNativeUiContext3173(ownerThread, "entry");
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var savedSettings = settings.GetType().GetProperties(BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly)
            .Where(p => p.CanRead && p.CanWrite && p.GetIndexParameters().Length == 0)
            .ToDictionary(p => p, p => p.GetValue(settings, null));
        var document = Autoplayer.CaptureDocument(); var sink = Autoplayer.KeyboardSink;
        bool automatic = Autoplayer.AutoTuneKeyboard, compact = StudioTheme.Compact;
        var mode = Autoplayer.KeyboardMode; int scale = StudioTheme.TextScalePercent;
        bool prefetch = GraphicalUserInterface.BackgroundPrefetchDefault, persistence = GraphicalUserInterface.CatalogPersistenceDefault;
        string offline = Environment.GetEnvironmentVariable("PIANINO_OFFLINE_METADATA");
        var input = new NoInput(); int audioCalls = 0;
        try
        {
            GraphicalUserInterface.BackgroundPrefetchDefault = GraphicalUserInterface.CatalogPersistenceDefault = false;
            Environment.SetEnvironmentVariable("PIANINO_OFFLINE_METADATA", "1");
            settings.AutoTuneKeyboard = false; settings.KeyboardMode = "ReliableInput";
            settings.TempoChangesExplicitlyAllowed = false; settings.DraftNotation = ""; settings.Save();
            Autoplayer.RestoreDocument(new SongDocument()); Autoplayer.KeyboardSink = input;
            var form = new GraphicalUserInterface();
            try
            {
                Field<IDisposable>(form, "gkh").Dispose();
                Field<IDisposable>(form, "automaticUpdates").Dispose(); Set(form, "onlineAutomaticEnabled", false);
                Field<System.Windows.Forms.Timer>(form, "diagnosticTimer").Stop();
                form.PreviewSessionFactory = () => { audioCalls++; throw new InvalidOperationException("Preparation cannot start audio."); };
                form.Show(); Application.DoEvents();
                RequireNativeUiContext3173(ownerThread, "after first window pump");
                var auto = Field<CheckBox>(form, "AutoTuneKeyboardCheckBox");
                var modes = Field<ComboBox>(form, "KeyboardModeComboBox");
                check(!auto.Checked && modes.SelectedIndex == 0 && !Autoplayer.AutoTuneKeyboard
                    && Autoplayer.KeyboardMode == KeyboardPlaybackMode.PreserveTempo
                    && settings.KeyboardMode == "PreserveTempo" && !settings.AutoTuneKeyboard
                    && !settings.TempoChangesExplicitlyAllowed && !Field<bool>(form, "explicitTempoChangesSelected3162"),
                    "3162 startup removes legacy forced slowdown without changing the manual-timing preference or granting consent");
                check(modes.Items.Count == 2 && (string)modes.Items[0] == "Сохранить темп"
                    && (string)modes.Items[1] == "Разрешить замедление",
                    "the interface offers exactly two plainly named tempo choices");
                Call(form, "SaveUserSettings"); settings.Reload();
                check(settings.KeyboardMode == "PreserveTempo" && !settings.TempoChangesExplicitlyAllowed && !settings.AutoTuneKeyboard,
                    "an ordinary close/save after initialization cannot restore legacy forced slowdown");
                Set(form, "updatingPlaybackOptions", true); modes.SelectedIndex = 1; Set(form, "updatingPlaybackOptions", false);
                Call(form, "SaveUserSettings"); settings.Reload();
                check(!settings.TempoChangesExplicitlyAllowed && settings.KeyboardMode == "PreserveTempo",
                    "programmatic hidden-combo initialization does not grant slowdown consent on save");
                Set(form, "updatingPlaybackOptions", true); modes.SelectedIndex = 0; Set(form, "updatingPlaybackOptions", false);

                var source = DenseSong(); Autoplayer.RestoreDocument(source); form.UpdateEverything();
                string before = Serialize(Autoplayer.CaptureDocument());
                var report = Autoplayer.LastPlaybackReport;
                var prepared = SongDocumentCodec.Prepare(source);
                var analysis = KeyboardPlaybackPlan.Create(PlaybackTimeline.Create(prepared), prepared.Document, false,
                    KeyboardPlaybackMode.PreserveTempo).Analysis;
                var pending = new TaskCompletionSource<KeyboardTimingAnalysis>(TaskCreationOptions.RunContinuationsAsynchronously);
                int analyses = 0;
                var productionAnalyzer = Field<Func<CancellationToken, Task<KeyboardTimingAnalysis>>>(form, "stableGameInputAnalyzer3161");
                Set(form, "stableGameInputAnalyzer3161", (Func<CancellationToken, Task<KeyboardTimingAnalysis>>)(token => { analyses++; return pending.Task; }));
                Call(form, "OpenSettingsSection311", "execution"); Application.DoEvents();
                var action = Find<StudioButton>(form, "SettingsStableInput3161");
                check(action.Text == "Подготовить к игре", "the main preparation action does not advertise or require optional slowdown");
                var execution = Find<FlowLayoutPanel>(form, "SettingsSection_execution");
                string preferencesBefore = Preferences(), storedBefore = StoredPreferences();
                execution.ScrollControlIntoView(action); action.PerformClick();
                Wait(() => analyses == 1);
                action.PerformClick(); Pump((Task)Call(form, "PrepareStableGameInput3161Async"));
                check(!auto.Checked && modes.SelectedIndex == 0 && !Autoplayer.AutoTuneKeyboard
                    && Autoplayer.KeyboardMode == KeyboardPlaybackMode.PreserveTempo
                    && preferencesBefore == Preferences() && storedBefore == StoredPreferences(),
                    "the visible preparation action preserves current mode, manual/auto choice and all durable settings while pending");
                check(analyses == 1 && !action.Enabled && !Autoplayer.IsPlaying && input.Calls == 0 && audioCalls == 0,
                    "pending preparation blocks duplicate actions and starts neither external keys nor local audio");
                check(Field<Label>(form, "TimingAnalysisLabel").Text.Contains("Проверяю партию")
                    && Field<KeyboardTimingAnalysis>(form, "displayedTimingAnalysis") == null,
                    "pending preparation displays its actual pending state without publishing an unfinished plan");
                RequireNativeUiContext3173(ownerThread, "before asynchronous preparation completes");
                KeepProposedArrangement(form, () => {
                    pending.SetResult(analysis);
                    Wait(() => !Field<bool>(form, "preparingStableGameInput3161") && action.Enabled);
                }, check, "manual dense preparation");
                RequireNativeUiContext3173(ownerThread, "after asynchronous preparation completes");
                string percent = analysis.EffectiveTempoPercent.ToString("0.##") + "%";
                check(analysis.AutomaticTempoScale == 1 && Field<Label>(form, "OutputStatusLabel").Text.Contains(percent)
                    && !Field<Label>(form, "OutputStatusLabel").Text.Contains("снижен")
                    && Field<Label>(form, "OutputStatusLabel").AccessibleDescription.Contains("Заданный темп сохраняется"),
                    "dense MIDI preparation in PreserveTempo reports the chosen tempo without silently allowing a longer song");
                check(!Field<bool>(form, "studioGuideExpanded39")
                    && !Field<StudioLayoutPreference>(form, "studioLayoutPreference").GuideDismissed
                    && !Field<StudioLayoutPreference>(form, "studioLayoutPreference").FirstPlaybackCompleted,
                    "successful first-run preparation reveals the tempo card without permanently dismissing guidance or claiming playback");
                check(Field<Label>(form, "TimingAnalysisLabel").Text.Contains("приём нот игрой не измерены")
                    && Field<Label>(form, "OutputStatusLabel").AccessibleDescription.Contains("Пинг и приём нот игрой не измерены"),
                    "visible and accessible preparation details do not claim game acceptance or ping measurement");
                const string registration = "Длительность нажатия влияет на регистрацию клавиши; длительность звука задаёт игра.";
                check(Field<Label>(form, "TimingAnalysisLabel").Text.Contains(registration)
                    && Field<Label>(form, "OutputStatusLabel").AccessibleDescription.Contains(registration)
                    && Field<ToolTip>(form, "toolTip1").GetToolTip(modes).Contains(registration),
                    "the preparation result and mode tooltips distinguish input registration from game-controlled sound duration");
                check(before == Serialize(Autoplayer.CaptureDocument()) && ReferenceEquals(report, Autoplayer.LastPlaybackReport)
                    && input.Calls == 0 && audioCalls == 0 && preferencesBefore == Preferences() && storedBefore == StoredPreferences(),
                    "preflight preserves the complete source, settings bytes, execution profile and playback history without sending anything");
                settings.Reload();
                check(!settings.AutoTuneKeyboard && settings.KeyboardMode == "PreserveTempo" && !settings.TempoChangesExplicitlyAllowed,
                    "read-only preparation does not change any mode or consent value across a durable settings reload");
                check(GraphicalUserInterface.CreateQuickActions3140().Any(a => a.Id == "stable-input")
                    && QuickActionSearch3140.Find(GraphicalUserInterface.CreateQuickActions3140(), "пропуски").Any(a => a.Id == "stable-input"),
                    "command search exposes read-only preparation from the user's missing-notes symptom");

                Call(form, "OpenSettingsSection311", "execution");
                var hold = Field<NumericUpDown>(form, "settingsHold311"); decimal draftHold = hold.Value + 1;
                hold.Value = draftHold;
                int priorAnalyses = analyses;
                preferencesBefore = Preferences(); storedBefore = StoredPreferences(); before = Serialize(Autoplayer.CaptureDocument());
                Pump((Task)Call(form, "PrepareStableGameInput3161Async"));
                check(hold.Value == draftHold && Field<Button>(form, "settingsApply311").Enabled && analyses == priorAnalyses
                    && before == Serialize(Autoplayer.CaptureDocument()) && preferencesBefore == Preferences() && storedBefore == StoredPreferences(),
                    "the global action preserves an unapplied execution-settings draft instead of silently replacing it");
                Field<Button>(form, "settingsCancel311").PerformClick();

                var draftMode = Field<ComboBox>(form, "settingsKeyboardMode311");
                draftMode.SelectedIndex = 1;
                check(!settings.TempoChangesExplicitlyAllowed && modes.SelectedIndex == 0 && !Field<bool>(form, "explicitTempoChangesSelected3162"),
                    "selecting optional slowdown in an unapplied settings draft does not grant consent or change live playback");
                Field<Button>(form, "settingsCancel311").PerformClick();
                Call(form, "SaveUserSettings"); settings.Reload();
                check(!settings.TempoChangesExplicitlyAllowed && settings.KeyboardMode == "PreserveTempo",
                    "cancelling an optional-slowdown draft followed by close/save does not persist that discarded choice");
                draftMode.SelectedIndex = 1; Field<CheckBox>(form, "settingsAutoTune311").Checked = true;
                Pump((Task)Call(form, "ApplySettingsSection311Async")); settings.Reload();
                check(auto.Checked && modes.SelectedIndex == 1 && Autoplayer.AutoTuneKeyboard
                    && Autoplayer.KeyboardMode == KeyboardPlaybackMode.ReliableInput && settings.TempoChangesExplicitlyAllowed
                    && settings.KeyboardMode == "ReliableInput" && Field<bool>(form, "explicitTempoChangesSelected3162"),
                    "only explicit selection followed by Apply persists optional slowdown with its independent auto/manual preference");
                var optionalAnalysis = KeyboardPlaybackPlan.Create(PlaybackTimeline.Create(prepared), prepared.Document, true,
                    KeyboardPlaybackMode.ReliableInput).Analysis;
                Set(form, "stableGameInputAnalyzer3161", (Func<CancellationToken, Task<KeyboardTimingAnalysis>>)(token => Task.FromResult(optionalAnalysis)));
                preferencesBefore = Preferences(); storedBefore = StoredPreferences(); before = Serialize(Autoplayer.CaptureDocument());
                KeepProposedArrangement(form, () => Pump((Task)Call(form, "PrepareStableGameInput3161Async")),
                    check, "explicit optional-tempo preparation");
                check(optionalAnalysis.AutomaticTempoScale > 1
                    && Field<Label>(form, "OutputStatusLabel").Text.Contains(optionalAnalysis.EffectiveTempoPercent.ToString("0.##") + "%")
                    && Field<Label>(form, "OutputStatusLabel").Text.Contains("снижен")
                    && Field<Label>(form, "OutputStatusLabel").AccessibleDescription.Contains("автоматически снижен")
                    && before == Serialize(Autoplayer.CaptureDocument()) && preferencesBefore == Preferences() && storedBefore == StoredPreferences(),
                    "explicit optional mode reports its calculated initial slowdown without writing the source or preferences during preparation");
                CheckGeometry(form, action, check);

                auto.Checked = false; Call(form, "SetDocumentBusyControls");
                check(modes.Enabled && Field<NumericUpDown>(form, "SingleKeyHoldBox").Enabled
                    && Autoplayer.KeyboardMode == KeyboardPlaybackMode.ReliableInput && !Autoplayer.AutoTuneKeyboard
                    && Field<Label>(form, "TimingAnalysisLabel").Text.Contains("Автоподбор выключен")
                    && Field<Label>(form, "TimingAnalysisLabel").Text.Contains("дополнительные паузы")
                    && Field<Label>(form, "TimingAnalysisLabel").Text.Contains("100%")
                    && Field<ToolTip>(form, "toolTip1").GetToolTip(modes).Contains("более длинное исполнение"),
                    "manual optional mode honestly discloses runtime pauses and a longer performance even at initial 100 percent");
                modes.SelectedIndex = 0;
                check(!Autoplayer.AutoTuneKeyboard && Autoplayer.KeyboardMode == KeyboardPlaybackMode.PreserveTempo
                    && Field<KeyboardTimingAnalysis>(form, "displayedTimingAnalysis") == null,
                    "the user can return to PreserveTempo without an implicit switch back to automatic timing");
                Call(form, "SaveUserSettings"); settings.Reload();
                check(!settings.TempoChangesExplicitlyAllowed && settings.KeyboardMode == "PreserveTempo" && !settings.AutoTuneKeyboard,
                    "the legacy live mode handler withdraws optional slowdown consent on the next explicit Save");

                // The readiness path formerly called Apply in PreserveTempo and
                // changed manual-text hold durations after an accurate preflight.
                Set(form, "stableGameInputAnalyzer3161", productionAnalyzer);
                auto.Checked = true;
                foreach (int selectedMode in new[] { 0, 1 })
                {
                    modes.SelectedIndex = selectedMode;
                    Autoplayer.RestoreDocument(new SongDocument { Notes = string.Join(" ", Enumerable.Repeat("t", 48)),
                        NormalDelayMs = 40, FastDelayMs = 20 }); form.UpdateEverything();
                    before = Serialize(Autoplayer.CaptureDocument()); preferencesBefore = Preferences(); storedBefore = StoredPreferences();
                    Pump((Task)Call(form, "PrepareStableGameInput3161Async"));
                    var textAnalysis = Field<KeyboardTimingAnalysis>(form, "displayedTimingAnalysis");
                    check(textAnalysis != null && !textAnalysis.IsOverloaded
                        && (selectedMode == 1 || textAnalysis.AutomaticTempoScale == 1)
                        && Field<Label>(form, "OutputStatusLabel").Text.Contains(textAnalysis.EffectiveTempoPercent.ToString("0.##") + "%")
                        && before == Serialize(Autoplayer.CaptureDocument()) && preferencesBefore == Preferences() && storedBefore == StoredPreferences(),
                        "real text preparation preserves source and preferences in mode " + selectedMode);
                    var cached = CachedPlan();
                    string sourceHash = Hash(Serialize(Autoplayer.CaptureDocument())), planHash = HashPlan(cached);
                    Pump((Task)Call(form, "PreparePlaybackOutputAsync", true, CancellationToken.None));
                    check(sourceHash == Hash(Serialize(Autoplayer.CaptureDocument())) && planHash == HashPlan(CachedPlan())
                        && ReferenceEquals(cached, CachedPlan()) && ReferenceEquals(textAnalysis, Field<KeyboardTimingAnalysis>(form, "displayedTimingAnalysis"))
                        && preferencesBefore == Preferences() && storedBefore == StoredPreferences(),
                        "game readiness uses Analyze and reuses the exact preflight plan and source hash in mode " + selectedMode);
                }

                var impossible = DenseSong();
                for (int i = 0; i < impossible.TimedNotes.Count; i++)
                { impossible.TimedNotes[i].StartMs = i * .5; impossible.TimedNotes[i].DurationMs = .25; }
                impossible.DurationMs = impossible.TimedNotes.Last().StartMs + .25;
                impossible.ExecutionProfile = new KeyboardExecutionProfile { Name = "Impossible preparation fixture",
                    MinimumHoldMs = 200, MinimumKeyGapMs = 100 };
                Autoplayer.RestoreDocument(impossible); form.UpdateEverything();
                before = Serialize(Autoplayer.CaptureDocument()); bool refused = false;
                preferencesBefore = Preferences(); storedBefore = StoredPreferences();
                KeepProposedArrangement(form, () => Pump((Task)Call(form, "PrepareStableGameInput3161Async")),
                    check, "unrealizable preparation");
                check(Field<KeyboardTimingAnalysis>(form, "displayedTimingAnalysis")?.IsOverloaded == true
                    && before == Serialize(Autoplayer.CaptureDocument()) && preferencesBefore == Preferences() && storedBefore == StoredPreferences(),
                    "an overloaded preparation warns without mutating the composition, settings or consent");
                try { Pump((Task)Call(form, "PreparePlaybackOutputAsync", true, CancellationToken.None)); }
                catch (AutoplayerException) { refused = true; }
                check(refused && Field<KeyboardTimingAnalysis>(form, "displayedTimingAnalysis")?.IsOverloaded == true
                    && before == Serialize(Autoplayer.CaptureDocument()) && !Autoplayer.IsPlaying && input.Calls == 0 && audioCalls == 0,
                    "unrealizable optional auto input is refused during readiness before a caller can select or focus the game window");

                CheckCancellationAndFailure(form, analysis, check);
                check(input.Calls == 0 && audioCalls == 0 && !Autoplayer.IsPlaying,
                    "every preparation GUI flow remains read-only with zero external keyboard or audio attempts");
            }
            catch (Exception error)
            {
                // Dispose can itself fail when a broken harness creates an HWND
                // on another thread. Preserve the primary failure in the log.
                Console.Error.WriteLine("GAME_PREPARATION3162 body exception: " + error);
                Console.Error.Flush();
                throw;
            }
            finally { form.Dispose(); }
        }
        finally
        {
            Autoplayer.RestoreDocument(document); Autoplayer.KeyboardSink = sink;
            Autoplayer.AutoTuneKeyboard = automatic; Autoplayer.KeyboardMode = mode;
            foreach (var setting in savedSettings) setting.Key.SetValue(settings, setting.Value, null);
            settings.Save();
            StudioTheme.SetTextScale(scale); StudioTheme.Compact = compact;
            GraphicalUserInterface.BackgroundPrefetchDefault = prefetch; GraphicalUserInterface.CatalogPersistenceDefault = persistence;
            Environment.SetEnvironmentVariable("PIANINO_OFFLINE_METADATA", offline);
        }
    }

    private static void KeepProposedArrangement(GraphicalUserInterface owner, Action prepare, Action<bool, string> check, string context)
    {
        string before = Serialize(Autoplayer.CaptureDocument()), preferences = Preferences(), stored = StoredPreferences();
        int reviews = 0; Exception failure = null;
        using (var timer = new System.Windows.Forms.Timer { Interval = 10 })
        {
            timer.Tick += (sender, args) =>
            {
                var dialog = Application.OpenForms.OfType<KeyboardArrangementForm3175>().FirstOrDefault();
                if (dialog == null) return;
                try
                {
                    reviews++;
                    if (reviews != 1 || dialog.Owner != owner)
                        throw new InvalidOperationException("Unexpected preparation review: " + context);
                    var keep = Find<Button>(dialog, "KeyboardArrangementKeep3175");
                    if (keep == null || !keep.Visible || !keep.Enabled)
                        throw new InvalidOperationException("The review cannot preserve the original: " + context);
                    check(before == Serialize(Autoplayer.CaptureDocument()) && preferences == Preferences() && stored == StoredPreferences(),
                        "3178 " + context + " opens a proposal without applying it or changing durable preferences");
                    keep.PerformClick();
                }
                catch (Exception error) { failure = error; dialog.Close(); }
            };
            timer.Start(); prepare();
        }
        if (failure != null) throw failure;
        check(reviews == 1 && before == Serialize(Autoplayer.CaptureDocument())
            && preferences == Preferences() && stored == StoredPreferences(),
            "3178 " + context + " explicitly keeps the original and completes without unattended modal input");
    }

    private static void CheckCancellationAndFailure(GraphicalUserInterface form, KeyboardTimingAnalysis obsolete, Action<bool, string> check)
    {
        string before = Serialize(Autoplayer.CaptureDocument()), preferences = Preferences(), stored = StoredPreferences();
        var pending = new TaskCompletionSource<KeyboardTimingAnalysis>(TaskCreationOptions.RunContinuationsAsynchronously);
        CancellationToken captured = default(CancellationToken);
        Set(form, "stableGameInputAnalyzer3161", (Func<CancellationToken, Task<KeyboardTimingAnalysis>>)(token => { captured = token; return pending.Task; }));
        Task task = (Task)Call(form, "PrepareStableGameInput3161Async");
        Wait(() => captured.CanBeCanceled);
        Field<CancellationTokenSource>(form, "importCancellation").Cancel();
        pending.SetResult(obsolete); Pump(task);
        check(captured.IsCancellationRequested && Field<KeyboardTimingAnalysis>(form, "displayedTimingAnalysis") == null
            && !Field<bool>(form, "preparingStableGameInput3161") && before == Serialize(Autoplayer.CaptureDocument())
            && preferences == Preferences() && stored == StoredPreferences(),
            "cancelled preparation cannot publish a late plan or mutate the document, preferences or consent");

        Set(form, "stableGameInputAnalyzer3161", (Func<CancellationToken, Task<KeyboardTimingAnalysis>>)(token =>
            Task.FromException<KeyboardTimingAnalysis>(new InvalidOperationException("fixture preparation failure"))));
        Pump((Task)Call(form, "PrepareStableGameInput3161Async"));
        check(Field<KeyboardTimingAnalysis>(form, "displayedTimingAnalysis") == null
            && Field<Label>(form, "TimingAnalysisLabel").Text.Contains("fixture preparation failure")
            && before == Serialize(Autoplayer.CaptureDocument()) && preferences == Preferences() && stored == StoredPreferences(),
            "failed preparation reports its error without mutating the document, preferences or consent");

        pending = new TaskCompletionSource<KeyboardTimingAnalysis>(TaskCreationOptions.RunContinuationsAsynchronously);
        bool entered = false;
        Set(form, "stableGameInputAnalyzer3161", (Func<CancellationToken, Task<KeyboardTimingAnalysis>>)(token => { entered = true; return pending.Task; }));
        task = (Task)Call(form, "PrepareStableGameInput3161Async"); Wait(() => entered);
        Autoplayer.RestoreDocument(new SongDocument { Notes = "135" }); form.UpdateEverything();
        string replacement = Serialize(Autoplayer.CaptureDocument());
        Call(form, "RefreshTimingModeHint"); string hint = Field<Label>(form, "TimingAnalysisLabel").Text;
        pending.SetResult(obsolete); Pump(task);
        check(Field<KeyboardTimingAnalysis>(form, "displayedTimingAnalysis") == null
            && Field<Label>(form, "TimingAnalysisLabel").Text == hint && replacement == Serialize(Autoplayer.CaptureDocument())
            && preferences == Preferences() && stored == StoredPreferences(),
            "stale preparation cannot overwrite the replacement document, its preparation state, preferences or consent");
    }

    private static void CheckGeometry(GraphicalUserInterface form, StudioButton action, Action<bool, string> check)
    {
        int scale = StudioTheme.TextScalePercent; bool compact = StudioTheme.Compact;
        Size size = form.ClientSize, minimum = form.MinimumSize;
        try
        {
            form.MinimumSize = Size.Empty;
            foreach (int percent in new[] { 100, 110, 125 })
                foreach (bool dense in new[] { false, true })
                {
                    StudioTheme.SetTextScale(percent); StudioTheme.Compact = dense;
                    StudioTheme.Apply(form); Call(form, "ApplyStudioDensity39");
                    form.ClientSize = new Size(1008, 601);
                    Field<TabControl>(form, "tabControl1").SelectedTab = Field<TabPage>(form, "MainTabPage");
                    form.PerformLayout(); Application.DoEvents(); form.PerformLayout();
                    Call(form, "RefreshNeonPlayback3180");
                    var output = Field<StudioNeonNowPlaying3180>(form, "neonNowPlaying3180");
                    var detail = output.DetailBounds3180;
                    Size measured;
                    using (var font = StudioFonts3180.Regular(11 * StudioTheme.DpiScale(output)))
                        measured = TextRenderer.MeasureText(output.DetailText3180, font, Size.Empty,
                            TextFormatFlags.SingleLine | TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix);
                    string expected = Field<Label>(form, "OutputStatusLabel").Text.Replace("\r", "").Replace("\n", " · ");
                    string label = percent + "% " + (dense ? "compact" : "comfortable");
                    check(output.Visible && output.Parent.ClientRectangle.Contains(output.Bounds)
                        && !Field<bool>(form, "studioGuideExpanded39") && FullyVisibleInAncestors(output)
                        && output.DetailText3180 == expected && output.ClientRectangle.Contains(detail)
                        && measured.Width <= detail.Width && measured.Height <= detail.Height,
                        label + ": the full optional-mode percentage and slowdown notice fit the visible Studio summary; measured="
                        + measured + ", bounds=" + output.Bounds + ", visible=" + output.Visible
                            + ", detail=" + detail + ", text=" + output.DetailText3180
                            + ", parent=" + output.Parent.ClientRectangle + ", guide=" + Field<bool>(form, "studioGuideExpanded39"));
                    Call(form, "OpenSettingsSection311", "execution"); Call(form, "ArrangeSettings311"); Application.DoEvents();
                    Find<FlowLayoutPanel>(form, "SettingsSection_execution").ScrollControlIntoView(action);
                    using (var graphics = action.CreateGraphics())
                    {
                        var layout = action.GetContentLayout3151(graphics);
                        Size caption = TextRenderer.MeasureText(graphics, action.Text, action.Font,
                            new Size(layout.TextBounds.Width, int.MaxValue), TextFormatFlags.WordBreak | TextFormatFlags.NoPrefix);
                        check(action.Visible && action.TabStop && caption.Width <= layout.TextBounds.Width
                            && caption.Height <= layout.TextBounds.Height && action.Parent.ClientRectangle.Contains(action.Bounds),
                            label + ": the complete preparation action fits its settings card with native padding; text="
                            + caption + ", rectangle=" + layout.TextBounds);
                    }
                }
        }
        finally
        {
            StudioTheme.SetTextScale(scale); StudioTheme.Compact = compact; StudioTheme.Apply(form); Call(form, "ApplyStudioDensity39");
            form.MinimumSize = minimum; form.ClientSize = size;
        }
    }

    private static SongDocument DenseSong()
    {
        char character; PianoKeyboardLayout.TryGetCharacter(60, out character);
        var notes = Enumerable.Range(0, 64).Select(i => new TimedNoteEvent {
            MidiNoteNumber = 60, Character = character, StartMs = i * 8, DurationMs = 4, Velocity = 90 }).ToList();
        return new SongDocument { Notes = SongDocumentCodec.BuildTimedNotation(notes), TimedNotes = notes,
            NormalDelayMs = 200, FastDelayMs = 100, TimingReferenceNormalMs = 200, DurationMs = notes.Last().StartMs + 4 };
    }

    private static string Serialize(SongDocument value) { return new JavaScriptSerializer { MaxJsonLength = int.MaxValue }.Serialize(value); }
    private static string Preferences()
    {
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        return new JavaScriptSerializer { MaxJsonLength = int.MaxValue }.Serialize(settings.Properties.Cast<SettingsProperty>()
            .OrderBy(p => p.Name).ToDictionary(p => p.Name, p => settings[p.Name]));
    }
    private static string StoredPreferences()
    {
        string file = Tower_Unite_Instrument_Autoplayer.Properties.IsolatedProfileSettingsProvider.SelectedFile();
        return file != null && File.Exists(file) ? Convert.ToBase64String(File.ReadAllBytes(file)) : "no-isolated-snapshot";
    }
    private static bool FullyVisibleInAncestors(Control control)
    {
        Rectangle bounds = control.RectangleToScreen(control.ClientRectangle);
        for (Control parent = control.Parent; parent != null; parent = parent.Parent)
            if (!parent.Visible || !parent.RectangleToScreen(parent.ClientRectangle).Contains(bounds)) return false;
        return true;
    }
    private static KeyboardPlaybackPlan CachedPlan()
    { return (KeyboardPlaybackPlan)typeof(Autoplayer).GetField("cachedPlaybackPlan", BindingFlags.Static | BindingFlags.NonPublic).GetValue(null); }
    private static string HashPlan(KeyboardPlaybackPlan plan)
    {
        if (plan == null) return "no-plan";
        return Hash(new JavaScriptSerializer { MaxJsonLength = int.MaxValue }.Serialize(new {
            analysis = plan.Analysis, duration = plan.Timeline.DurationMs,
            actions = plan.Actions.Select(a => new { a.TimeMs, a.IntendedOnsetMs, a.Down, Key = (int)a.Key, a.Sequence }).ToArray(),
            voices = plan.Timeline.Voices.Select(v => new { v.Id, v.SongIndex, Event = v.Event }).ToArray(),
            markers = plan.Timeline.Markers.Select(m => new { m.SongIndex, m.TimeMs }).ToArray(),
            midi = plan.Timeline.MidiEvents.ToArray()
        }));
    }
    private static string Hash(string text)
    { using (var hash = SHA256.Create()) return BitConverter.ToString(hash.ComputeHash(Encoding.UTF8.GetBytes(text))).Replace("-", "").ToLowerInvariant(); }
    private static T Field<T>(object target, string name) { return (T)target.GetType().GetField(name, Private).GetValue(target); }
    private static void Set(object target, string name, object value) { target.GetType().GetField(name, Private).SetValue(target, value); }
    private static object Call(object target, string name, params object[] args)
    {
        try
        {
            return target.GetType().GetMethods(Private).Single(method => method.Name == name
                && method.GetParameters().Length == args.Length
                && method.GetParameters().Select((parameter, index) => args[index] == null
                    ? !parameter.ParameterType.IsValueType || Nullable.GetUnderlyingType(parameter.ParameterType) != null
                    : parameter.ParameterType.IsInstanceOfType(args[index])).All(matches => matches)).Invoke(target, args);
        }
        catch (TargetInvocationException error) { throw error.InnerException ?? error; }
    }
    private static T Find<T>(Control root, string name) where T : Control
    {
        if (root.Name == name) return root as T;
        foreach (Control child in root.Controls) { T found = Find<T>(child, name); if (found != null) return found; }
        return null;
    }
    private static void Pump(Task task) { Wait(() => task.IsCompleted); task.GetAwaiter().GetResult(); Application.DoEvents(); }
    private static void RequireNativeUiContext3173(int ownerThread, string phase)
    {
        if (Environment.OSVersion.Platform != PlatformID.Win32NT || Type.GetType("Mono.Runtime") != null) return;
        var context = SynchronizationContext.Current;
        if (Thread.CurrentThread.ManagedThreadId != ownerThread
            || Thread.CurrentThread.GetApartmentState() != ApartmentState.STA
            || !Application.MessageLoop || !(context is WindowsFormsSynchronizationContext))
            throw new InvalidOperationException("Game preparation fixture lost its owning native UI context at " + phase
                + ": thread=" + Thread.CurrentThread.ManagedThreadId + ", owner=" + ownerThread
                + ", apartment=" + Thread.CurrentThread.GetApartmentState() + ", message_loop=" + Application.MessageLoop
                + ", context=" + (context == null ? "null" : context.GetType().FullName) + ".");
    }
    private static void Wait(Func<bool> done)
    {
        var watch = Stopwatch.StartNew();
        while (!done()) { Application.DoEvents(); Thread.Sleep(5); if (watch.ElapsedMilliseconds > 15000) throw new TimeoutException("Game preparation UI did not settle."); }
        Application.DoEvents();
    }
}
