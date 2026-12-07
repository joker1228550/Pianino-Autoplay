using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

/// <summary>
/// User-flow checks: real WinForms controls and event handlers, with an explicitly
/// controlled audio session and a recording keyboard sink. These tests never open
/// a sound device, contact a site or send input to another application.
/// </summary>
internal static class InterfaceAuditRegressionTests
{
    private sealed class RecordingKeyboard : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }

    private sealed class ControlledPreview : ILocalPreviewSession
    {
        private readonly TaskCompletionSource<object> finished =
            new TaskCompletionSource<object>(TaskCreationOptions.RunContinuationsAsynchronously);
        private CancellationTokenRegistration registration;
        internal PreparedSongDocument Document;
        internal bool Started, Canceled, Disposed;
        internal bool CompleteOnCancellation = true;
        public double PositionMs { get; set; }
        public double DurationMs { get; set; } = 12000;
        public int CurrentSongIndex { get; set; } = -1;
        public IReadOnlyList<int> ActiveMidiNotes { get; set; } = new int[0];
        public float Volume { get; set; }

        public Task PlayAsync(PreparedSongDocument prepared, CancellationToken cancellation)
        {
            Document = prepared;
            Started = true;
            registration = cancellation.Register(() =>
            {
                Canceled = true;
                if (CompleteOnCancellation) finished.TrySetCanceled();
            });
            return finished.Task;
        }

        internal void Complete()
        {
            PositionMs = DurationMs;
            ActiveMidiNotes = new int[0];
            finished.TrySetResult(null);
        }
        internal void FinishCancellation() { finished.TrySetCanceled(); }
        internal void Fail(string message) { finished.TrySetException(new InvalidOperationException(message)); }
        public void Dispose() { Disposed = true; registration.Dispose(); }
    }

    public static void Run(Action<bool, string> check)
    {
        string previousOfflineMetadata = Environment.GetEnvironmentVariable("PIANINO_OFFLINE_METADATA");
        Environment.SetEnvironmentVariable("PIANINO_OFFLINE_METADATA", "1");
        SongDocument savedDocument = Autoplayer.CaptureDocument();
        IKeyboardSink savedSink = Autoplayer.KeyboardSink;
        bool savedAutomatic = Autoplayer.AutoTuneKeyboard;
        KeyboardPlaybackMode savedMode = Autoplayer.KeyboardMode;
        bool savedLoop = Autoplayer.Loop;
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var savedSettings = settings.GetType().GetProperties(BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly)
            .Where(property => property.CanRead && property.CanWrite && property.GetIndexParameters().Length == 0)
            .ToDictionary(property => property, property => property.GetValue(settings, null));
        var keyboard = new RecordingKeyboard();
        Autoplayer.KeyboardSink = keyboard;
        settings.DraftNotation = "";
        settings.StartHotkey = "F2";
        settings.PauseHotkey = "F3"; settings.StopHotkey = "F4"; settings.PauseHotkeyMigrationVersion31710 = 1;
        try
        {
            using (var form = NewForm())
            {
                try
                {
                    LoadManual(form, "[1!]2 3"); NeonUiTestRoutes3180.LocalAutomatic(form);
                    CheckNavigationAndLayout(form, check);
                    CheckInvalidActionsAndEdits(form, check);
                    CheckImportCancellation(form, check);
                    CheckLocalPreview(form, keyboard, check);
                    PreviewTransport315GuiRegressionTests.Run(form, check);
                }
                finally
                {
                    StopAndDetach(form);
                }
            }
            CheckClosing(keyboard, check);
            check(keyboard.Calls == 0, "every audited UI flow leaves external keyboard output completely unused");
        }
        finally
        {
            Autoplayer.RestoreDocument(savedDocument);
            Autoplayer.KeyboardSink = savedSink;
            Autoplayer.AutoTuneKeyboard = savedAutomatic;
            Autoplayer.KeyboardMode = savedMode;
            Autoplayer.Loop = savedLoop;
            foreach (var setting in savedSettings) setting.Key.SetValue(settings, setting.Value, null);
            Environment.SetEnvironmentVariable("PIANINO_OFFLINE_METADATA", previousOfflineMetadata);
        }
    }

    private static GraphicalUserInterface NewForm()
    {
        var form = new GraphicalUserInterface();
        Set(form, "onlineAutomaticEnabled", false);
        Field<IDisposable>(form, "automaticUpdates").Dispose();
        // The hook itself is covered separately. This test drives UI events directly.
        Field<IDisposable>(form, "gkh").Dispose();
        form.Show();
        form.Location = Point.Empty;
        Application.DoEvents();
        return form;
    }

    private static void CheckNavigationAndLayout(GraphicalUserInterface form, Action<bool, string> check)
    {
        var tabs = Field<TabControl>(form, "tabControl1");
        var navigation = Field<StudioNavigationButton[]>(form, "studioNavigation");
        // The 3.11+ settings page keeps legacy values in an invisible parking
        // panel. Keyboard navigation must reach its actual visible search field.
        string[] primary = { "NeonStart3180", "settingsSearch311", "CustomDelayCharacterBox",
            "VPSearchTextBox", "GenreComboBox", "sheetSourcesSearch3170", "onlineSearch", "NeonStart3180", "songRecognitionSource3170" };
        check(navigation.Length == 9 && tabs.TabCount == 9, "the eight existing pages and song recognition have named navigation actions");
        for (int page = 0; page < navigation.Length; page++)
        {
            NeonUiTestRoutes3180.Navigate(form, page);
            Application.DoEvents();
            check(tabs.SelectedIndex == page && navigation.Count(button => button.Selected) == 1
                && navigation[page].Selected && (page == 2
                    ? Field<Button>(form, "workbenchMenuButton").CanFocus : navigation[page].TabStop && navigation[page].CanFocus),
                "navigation selects exactly one page and keeps keyboard focus available: " + tabs.TabPages[page].Text);
            Control target = primary[page].StartsWith("Neon", StringComparison.Ordinal)
                ? NeonUiTestRoutes3180.Named<Control>(form, primary[page]) : Field<Control>(form, primary[page]);
            check(ReachByTab(form, page == 2 ? (Control)Field<Button>(form, "workbenchMenuButton") : navigation[page], target),
                "Tab navigation reaches the primary control on " + tabs.TabPages[page].Text);
        }

        // At 100% Windows scaling an outer 1024x640 window typically has this
        // 1008x601 client area. The second case is the default-sized workspace.
        Size productionMinimum = form.MinimumSize;
        form.MinimumSize = Size.Empty; // Mono otherwise clamps the requested client area.
        try
        {
        foreach (Size size in new[] { new Size(1008, 601), new Size(1180, 720) })
        {
            form.ClientSize = size;
            var outside = new List<string>();
            for (int page = 0; page < tabs.TabCount; page++)
            {
                NeonUiTestRoutes3180.Navigate(form, page);
                form.PerformLayout();
                Application.DoEvents();
                InspectControlBounds(tabs.TabPages[page], tabs.TabPages[page].Text, outside);
            }
            check(form.ClientSize == size && outside.Count == 0, "all pages keep actionable controls inside their non-scrolling parents at "
                + form.ClientSize.Width + "x" + form.ClientSize.Height
                + (outside.Count == 0 ? "" : ": " + string.Join("; ", outside.Take(8))));

            NeonUiTestRoutes3180.Navigate(form, 7);
            Application.DoEvents();
            var monitorControls = new Control[] { NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180"),
                NeonUiTestRoutes3180.Named<Button>(form, "NeonStop3180"), NeonUiTestRoutes3180.Named<StudioSeekBar315>(form, "NeonVolume3180"),
                Field<Button>(form, "previewChooseSongButton"), NeonUiTestRoutes3180.Named<StudioSeekBar315>(form, "NeonSeek3180") };
            bool visible = monitorControls.All(NeonUiTestRoutes3180.FullyVisible);
            bool enoughText = monitorControls.OfType<Button>().All(ButtonCaptionFits);
            check(visible && enoughText && Field<NotationEditor>(form, "PianoOnlineNoteTextBox").Height >= 40,
                "monitor transport, volume and progress remain reachable with readable button captions at "
                + form.ClientSize.Width + "x" + form.ClientSize.Height);
        }
        }
        finally { form.MinimumSize = productionMinimum; }

        CheckNativeInputLayout3170(form, check);

        string longTitle = string.Concat(Enumerable.Repeat("Очень длинное название композиции — часть 12 / ", 8));
        var songLabel = Field<Control>(form, "neonNowPlaying3180"); Rectangle songBounds = songLabel.Bounds;
        Set(form, "lastLoadedSongTitle", longTitle);
        Call(form, "RefreshPreviewIdleState");
        Call(form, "RefreshNeonPlayback3180");
        check(Field<ToolTip>(form, "toolTip1").GetToolTip(songLabel).Contains(longTitle)
            && songLabel.AccessibleName.Contains(longTitle) && songLabel.Bounds == songBounds
            && NeonUiTestRoutes3180.FullyVisible(songLabel),
            "long monitor song names retain their complete tooltip without moving the transport controls");
        Set(form, "lastLoadedSongTitle", "");
        Call(form, "RefreshPreviewIdleState");
        Call(form, "RefreshNeonPlayback3180");
    }

    private static void CheckNativeInputLayout3170(GraphicalUserInterface form, Action<bool, string> check)
    {
        var tabs = Field<TabControl>(form, "tabControl1");
        TabPage previousPage = tabs.SelectedTab;
        int previousScale = StudioTheme.TextScalePercent;
        Size previousSize = form.ClientSize, previousMinimum = form.MinimumSize;
        var octave = Field<NumericUpDown>(form, "MidiOctaveOffsetBox");
        var automatic = Field<CheckBox>(form, "AutoMidiOctaveCheckBox");
        decimal previousOctave = octave.Value; bool previousAutomatic = automatic.Checked;
        bool nativeWindows = Environment.OSVersion.Platform == PlatformID.Win32NT && Type.GetType("Mono.Runtime") == null;
        try
        {
            form.MinimumSize = Size.Empty;
            foreach (int percent in new[] { 100, 125 })
            {
                StudioTheme.SetTextScale(percent); StudioTheme.Apply(form); Call(form, "ApplyStudioDensity39");
                foreach (Size size in new[] { new Size(1008, 601), new Size(1180, 720) })
                {
                    form.ClientSize = size; tabs.SelectedTab = Field<TabPage>(form, "MidiFilesTabPage");
                    form.PerformLayout(); Application.DoEvents();
                    bool filtersFit = true;
                    var filters = CatalogUi3180Fixture.OpenFilters(form);
                    string[] names = { "onlineSort", "onlinePeriod", "onlineFilter" };
                    string[] menuNames = { "catalog.filter.sort", "catalog.filter.period", "catalog.filter.authors" };
                    for (int index = 0; index < names.Length; index++)
                    {
                        ComboBox model = Field<ComboBox>(form, names[index]);
                        var group = CatalogUi3180Fixture.ShowItem(filters, menuNames[index]);
                        group.ShowDropDown(); Application.DoEvents();
                        CatalogUi3180Fixture.RecordPopup(group.DropDown, "filter-" + percent + "-" + size.Width + "-" + index);
                        var choices = group.DropDownItems.OfType<ToolStripMenuItem>().ToArray();
                        filtersFit &= group.DropDown.Visible && choices.Length == model.Items.Count
                            && choices.Count(item => item.Checked) == 1 && choices[model.SelectedIndex].Checked
                            && choices.All(item => item.Visible && item.Bounds.Height >= item.Font.Height
                                && group.DropDown.ClientRectangle.Contains(item.Bounds));
                        group.HideDropDown();
                    }
                    filters.Close();
                    check(StudioTheme.TextScalePercent == percent && filtersFit,
                        "catalog native filter popup rows fit their owners and retain every model choice/check state at " + percent + "% text and " + size.Width + "px");
                }
                if (!nativeWindows)
                {
                    Console.WriteLine("OCTAVE_RANGE3170 NOT_TESTED: native Windows edit margins require Windows .NET Framework.");
                    continue;
                }
                tabs.SelectedTab = Field<TabPage>(form, "VirtualPianoTabPage");
                automatic.Checked = false; octave.Focus();
                tabs.SelectedTab.ScrollControlIntoView(octave);
                form.PerformLayout(); Application.DoEvents();
                bool rangeFits = octave.Minimum == -3 && octave.Maximum == 3;
                foreach (int value in new[] { -3, 0, 3 })
                {
                    string detail;
                    bool fits = NativeOctaveValueFits3170(form, octave, value, out detail);
                    rangeFits &= fits;
                    Console.WriteLine("OCTAVE_RANGE3170 text=" + percent + " value=" + value + " " + detail + " fits=" + fits);
                }
                check(StudioTheme.TextScalePercent == percent && rangeFits,
                    "native octave values -3, 0 and 3 fit the real edit margins with both arrow halves visible at " + percent + "% text");
            }
        }
        finally
        {
            octave.Value = previousOctave; automatic.Checked = previousAutomatic;
            StudioTheme.SetTextScale(previousScale); StudioTheme.Apply(form); Call(form, "ApplyStudioDensity39");
            form.ClientSize = previousSize; form.MinimumSize = previousMinimum; tabs.SelectedTab = previousPage;
            form.PerformLayout(); Application.DoEvents();
        }
    }

    [DllImport("user32.dll", EntryPoint = "SendMessageW", ExactSpelling = true)]
    private static extern IntPtr ReadEditMessage3170(IntPtr window, int message, IntPtr wParam, IntPtr lParam);

    private static bool NativeOctaveValueFits3170(Form form, NumericUpDown octave, int value, out string detail)
    {
        // Read native EDIT margins and scroll position, not a standalone-widget
        // minimum applied to UpDownBase's private child TextBox. EM_GETRECT is
        // a multiline-edit contract and is deliberately not used here.
        const int GetMargins = 0x00D4, GetFirstVisibleCharacter = 0x00CE;
        TextBoxBase edit = octave.Controls.OfType<TextBoxBase>().SingleOrDefault();
        Control[] arrows = octave.Controls.Cast<Control>().Where(child => !(child is TextBoxBase)).ToArray();
        if (edit == null || arrows.Length != 1 || !edit.IsHandleCreated || !arrows[0].IsHandleCreated)
        { detail = "native editor/arrow structure unavailable"; return false; }
        octave.Value = value;
        edit.Select(edit.TextLength, 0); Application.DoEvents();
        string expected = value.ToString(System.Globalization.CultureInfo.CurrentCulture);
        long margins = ReadEditMessage3170(edit.Handle, GetMargins, IntPtr.Zero, IntPtr.Zero).ToInt64();
        int leftMargin = (int)(margins & 0xffff), rightMargin = (int)((margins >> 16) & 0xffff);
        int first = ReadEditMessage3170(edit.Handle, GetFirstVisibleCharacter, IntPtr.Zero, IntPtr.Zero).ToInt32();
        Point origin = edit.GetPositionFromCharIndex(0);
        Size required;
        using (Graphics graphics = edit.CreateGraphics())
            required = TextRenderer.MeasureText(graphics, expected, edit.Font, new Size(int.MaxValue, int.MaxValue),
                TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix | TextFormatFlags.NoPadding);
        Control arrow = arrows[0];
        int half = arrow.ClientSize.Height / 2;
        Rectangle up = new Rectangle(0, 0, arrow.ClientSize.Width, half);
        Rectangle down = new Rectangle(0, half, arrow.ClientSize.Width, arrow.ClientSize.Height - half);
        bool arrowFits = arrow.ClientSize.Width > 0 && up.Height > 0 && down.Height > 0
            && arrow.ClientRectangle.Contains(up) && arrow.ClientRectangle.Contains(down)
            && octave.ClientRectangle.Contains(arrow.Bounds) && VisibleThroughAncestors3170(arrow, form);
        int available = edit.ClientSize.Width - leftMargin - rightMargin;
        bool textFits = edit.Text == expected && first == 0 && required.Width <= available
            && origin.X >= leftMargin && origin.X + required.Width <= edit.ClientSize.Width - rightMargin
            && origin.Y >= 0 && origin.Y + required.Height <= edit.ClientSize.Height;
        detail = "outer=" + octave.Bounds + " editor=" + edit.ClientSize + " margins=" + leftMargin + "/" + rightMargin
            + " available=" + available + " actual_text=" + edit.Text + " first=" + first + " origin=" + origin + " measured=" + required
            + " arrows=" + arrow.Bounds + " arrow_fits=" + arrowFits;
        return octave.Enabled && edit.Enabled && !edit.ReadOnly && octave.Width >= 20 && octave.Height >= 14
            && octave.ClientRectangle.Contains(edit.Bounds) && VisibleThroughAncestors3170(octave, form)
            && VisibleThroughAncestors3170(edit, form) && textFits && arrowFits;
    }

    private static bool VisibleThroughAncestors3170(Control control, Form form)
    {
        if (!control.Visible || !control.IsHandleCreated || control.Parent == null || control.Width <= 0 || control.Height <= 0) return false;
        Rectangle screen = new Rectangle(control.Parent.PointToScreen(control.Location), control.Size);
        for (Control parent = control.Parent; parent != null; parent = parent.Parent)
        {
            if (!parent.Visible || !parent.IsHandleCreated || !parent.RectangleToScreen(parent.ClientRectangle).Contains(screen)) return false;
            if (parent == form) return true;
        }
        return false;
    }

    private static void CheckInvalidActionsAndEdits(GraphicalUserInterface form, Action<bool, string> check)
    {
        var tabs = Field<TabControl>(form, "tabControl1");
        tabs.SelectedTab = Field<TabPage>(form, "MainTabPage");
        string unchanged = DocumentJson();
        Field<NotationEditor>(form, "NoteTextBox").Text = "[";
        bool valid = (bool)Call(form, "FlushEditor");
        int factories = 0;
        form.PreviewSessionFactory = () => { factories++; return new ControlledPreview(); };
        AwaitUi((Task)Call(form, "StartLocalPreviewAsync"));
        check(!valid && Field<bool>(form, "editorHasError") && !NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180").Enabled
            && !Field<Button>(form, "SaveButton").Enabled && !NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180").Enabled
            && factories == 0 && DocumentJson() == unchanged,
            "invalid notation disables play/save/preview while keeping the previous valid composition intact");
        tabs.SelectedTab = Field<TabPage>(form, "VirtualPianoTabPage");
        bool replacementEntered = false, queryEntered = false;
        Action<string, bool> reportImport = (message, error) => Call(form, "SetVpStatus", message, error);
        AwaitUi((Task)Call(form, "RunImportActionAsync", (Func<CancellationToken, Task>)(token =>
        { replacementEntered = true; return Task.FromResult(0); }), reportImport));
        check(!replacementEntered && Field<Label>(form, "VPStatusLabel").Visible
            && Field<Label>(form, "VPStatusLabel").Text.Contains("ошибка") && DocumentJson() == unchanged,
            "a replacement blocked by invalid notation explains the reason on the current import page");
        AwaitUi((Task)Call(form, "RunReadOnlyOperationAsync", (Func<CancellationToken, Task>)(token =>
        { queryEntered = true; return Task.FromResult(0); }), reportImport));
        check(queryEntered && Field<NotationEditor>(form, "NoteTextBox").Text == "["
            && Field<bool>(form, "editorHasError") && DocumentJson() == unchanged,
            "read-only catalog work remains available with an invalid draft and cannot modify that draft or the committed score");
        tabs.SelectedTab = Field<TabPage>(form, "MainTabPage");
        Field<NotationEditor>(form, "NoteTextBox").Text = "123";
        check((bool)Call(form, "FlushEditor") && NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180").Enabled,
            "correcting an invalid draft restores the normal actions without reopening the app");

        tabs.SelectedTab = Field<TabPage>(form, "SettingsTabPage");
        Call(form, "CaptureHotkey", new KeyEventArgs(Keys.F8), true);
        Call(form, "CaptureHotkey", new KeyEventArgs(Keys.F9), false);
        Call(form, "CaptureHotkey", new KeyEventArgs(Keys.F9), true);
        Call(form, "CaptureHotkey", new KeyEventArgs(Keys.Control | Keys.F7), false);
        WaitFor(() => NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180").Text.Contains("F8"), "visible updated shortcuts");
        check(Field<Keys>(form, "startKey") == Keys.F8 && Field<Keys>(form, "stopKey") == Keys.F9
            && NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180").Text.Contains("F8")
            && NeonUiTestRoutes3180.Named<Button>(form, "NeonStop3180").Text.Contains("F9")
            && NeonUiTestRoutes3180.FullyVisible(NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180"))
            && Field<Label>(form, "studioSetupLabel").Text.Contains("F8")
            && Field<Label>(form, "studioSetupLabel").Text.Contains("F9"),
            "shortcut edits update the actual shared transport and help; duplicate/modifier shortcuts cannot replace valid bindings");
        Field<TextBox>(form, "GetSongBpmApiKeyBox").Text = "";
        Call(form, "CheckApiKeyButton_Click", form, EventArgs.Empty);
        Call(form, "FindBpmButton_Click", form, EventArgs.Empty);
        check(!Field<bool>(form, "apiKeyCheckBusy") && !Field<bool>(form, "bpmLookupBusy")
            && Field<Label>(form, "ApiKeyStatusLabel").Text.Contains("ключ")
            && Field<Label>(form, "BpmLookupStatusLabel").Text.Contains("ключ"),
            "empty BPM credentials produce local guidance without entering a network operation");

        tabs.SelectedTab = Field<TabPage>(form, "CustomizeTabButton");
        int mappingCount = Autoplayer.CustomNotes.Count;
        var oldNote = Field<TextBox>(form, "CustomNoteCharacterBox");
        var newNote = Field<TextBox>(form, "CustomNoteNewCharacterBox");
        oldNote.Text = "ф"; newNote.Text = "1";
        Field<Button>(form, "AddNoteButton").PerformClick();
        var customizationStatus = Field<Label>(form, "customizationStatusLabel");
        check(Autoplayer.CustomNotes.Count == mappingCount && customizationStatus.Text.Length > 0
            && customizationStatus.ForeColor == StudioTheme.Error && customizationStatus.Visible && oldNote.Focused,
            "an unsupported note mapping shows an inline error and focuses the invalid character");
        oldNote.Text = "1"; newNote.Text = "2";
        Field<Button>(form, "AddNoteButton").PerformClick();
        newNote.Text = "3";
        Field<Button>(form, "AddNoteButton").PerformClick();
        check(Autoplayer.ResolveNote(SongNotationParser.CreateNote('1')).Character == '3'
            && Autoplayer.CustomNotes.Count == mappingCount + 1,
            "editing an existing note substitution updates one mapping instead of duplicating it");
        Field<ListBox>(form, "CustomNoteListBox").SelectedIndex = 0;
        Field<Button>(form, "RemoveNoteButton").PerformClick();
        check(Autoplayer.CustomNotes.Count == mappingCount,
            "removing the selected note substitution removes exactly the selected mapping");

        Field<TextBox>(form, "CustomDelayCharacterBox").Text = ";";
        Field<NumericUpDown>(form, "CustomDelayTimeBox").Value = 200;
        Field<Button>(form, "AddDelayButton").PerformClick();
        Field<NumericUpDown>(form, "CustomDelayTimeBox").Value = 350;
        check(Autoplayer.Delays.Single(delay => delay.Character == ';').Time == 350,
            "changing an existing pause duration applies the displayed value immediately");

        tabs.SelectedTab = Field<TabPage>(form, "VirtualPianoTabPage");
        Field<TextBox>(form, "VPSearchTextBox").Text = "";
        Field<Button>(form, "VPSearchButton").PerformClick();
        bool searchFeedback = Field<Label>(form, "VPStatusLabel").Text.Contains("Введите");
        Field<ListBox>(form, "VPResultsListBox").SelectedIndex = -1;
        Field<Button>(form, "VPLoadSelectedButton").PerformClick();
        bool selectionFeedback = Field<Label>(form, "VPStatusLabel").Text.Contains("выберите");
        Field<TextBox>(form, "VPPasteTextBox").Text = "";
        Field<Button>(form, "VPPasteLoadButton").PerformClick();
        check(searchFeedback && selectionFeedback && Field<Label>(form, "VPStatusLabel").Text.Contains("Вставьте")
            && !Field<bool>(form, "importBusy"),
            "empty search, missing selection and empty pasted notes show feedback without starting an import");
    }

    private static void CheckImportCancellation(GraphicalUserInterface form, Action<bool, string> check)
    {
        LoadManual(form, "123");
        string previous = DocumentJson();
        bool entered = false, canceled = false;
        var status = new List<string>();
        Func<CancellationToken, Task> work = async token =>
        {
            entered = true;
            try { await Task.Delay(Timeout.Infinite, token); }
            catch (OperationCanceledException) { canceled = true; throw; }
        };
        Task importing = (Task)Call(form, "RunImportActionAsync", work,
            (Action<string, bool>)((message, error) => status.Add(message)));
        string[] blocked = { "LoadButton", "ClearNotesButton", "SaveButton", "PlayButton", "PlayPlaylistButton",
            "SaveToPlaylistButton", "AddNoteButton", "AddDelayButton", "AutoTimingButton", "VPSearchButton",
            "LoadGenreButton", "onlineSearchButton", "onlineOpenFile", "PianoOnlineStartButton" };
        check(entered && Field<bool>(form, "importBusy") && blocked.All(name => !Field<Control>(form, name).Enabled)
            && NeonUiTestRoutes3180.Named<Button>(form, "NeonStop3180").Enabled
            && Field<Button>(form, "studioOperationCancelButton").Enabled
            && NeonUiTestRoutes3180.FullyVisible(Field<Button>(form, "studioOperationCancelButton")),
            "an in-flight import blocks conflicting actions across all pages but keeps cancellation reachable; blocked="
            + string.Join(",", blocked.Where(name => Field<Control>(form, name).Enabled))
            + ", cancel=" + Field<Button>(form, "studioOperationCancelButton").Visible + "/"
            + Field<Button>(form, "studioOperationCancelButton").Enabled + "/"
            + Field<Button>(form, "studioOperationCancelButton").Bounds);
        int factories = 0;
        form.PreviewSessionFactory = () => { factories++; return new ControlledPreview(); };
        AwaitUi((Task)Call(form, "StartLocalPreviewAsync"));
        Field<Button>(form, "studioOperationCancelButton").PerformClick();
        WaitFor(() => canceled, "visible global import cancellation");
        AwaitUi(importing);
        check(canceled && !Field<bool>(form, "importBusy") && factories == 0 && DocumentJson() == previous
            && Field<Button>(form, "LoadButton").Enabled && status.Any(message => message.Contains("отмен")),
            "Stop cancels a pending import, restores controls and preserves the current score; preview cannot overlap it");
    }

    private static void CheckLocalPreview(GraphicalUserInterface form, RecordingKeyboard keyboard, Action<bool, string> check)
    {
        LoadManual(form, "[1!]2 3");
        Set(form, "lastLoadedSongTitle", "Проверка завершения — 12 секунд");
        Call(form, "RefreshPreviewIdleState"); Call(form, "RefreshNeonPlayback3180");
        string original = DocumentJson();
        var tabs = Field<TabControl>(form, "tabControl1");
        tabs.SelectedTab = Field<TabPage>(form, "PianoOnlineTabPage");
        NeonUiTestRoutes3180.LocalAutomatic(form);
        var sessions = new List<ControlledPreview>();
        form.PreviewSessionFactory = () =>
        {
            var value = new ControlledPreview();
            sessions.Add(value);
            return value;
        };
        NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180").PerformClick();
        WaitFor(() => sessions.Count == 1 && sessions[0].Started, "local preview start");
        Task firstTask = Field<Task>(form, "localPreviewTask");
        ControlledPreview first = sessions[0];
        first.CompleteOnCancellation = false;
        check(tabs.SelectedTab == Field<TabPage>(form, "PianoOnlineTabPage")
            && !Autoplayer.IsPlaying && keyboard.Calls == 0
            && Autoplayer.OutputRoute == PlaybackOutputRoute.Keyboard && Autoplayer.MidiOutputDeviceId == -1,
            "the monitor's actual Start button previews locally without a countdown, tab change, MIDI port or keyboard playback");
        check(!NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180").Enabled
            && NeonUiTestRoutes3180.Named<Button>(form, "NeonStop3180").Enabled && NeonUiTestRoutes3180.Named<StudioSeekBar315>(form, "NeonVolume3180").Enabled
            && !Field<Button>(form, "LoadButton").Enabled && !Field<Button>(form, "previewChooseSongButton").Enabled,
            "active preview keeps Stop and volume usable while blocking score replacement and concurrent starts");
        bool responsive = false;
        form.BeginInvoke((MethodInvoker)(() => responsive = !firstTask.IsCompleted));
        WaitFor(() => responsive, "UI heartbeat during preview");
        AwaitUi((Task)Call(form, "StartLocalPreviewAsync"));
        check(responsive && sessions.Count == 1 && !firstTask.IsCompleted,
            "the UI remains responsive during preview and repeated start commands cannot create a second audio session");

        first.PositionMs = 3000;
        first.CurrentSongIndex = 0;
        first.ActiveMidiNotes = new[] { PianoKeyboardLayout.GetMidiNote(0, false), PianoKeyboardLayout.GetMidiNote(0, true) };
        Call(form, "UpdateLocalPreviewDisplay");
        var piano = Field<PianoKeyboardControl>(form, "PianoKeyboardPreview");
        check(Field<StudioSeekBar315>(form, "previewProgress").Value == 250
            && Field<Label>(form, "previewTimeLabel").Text == "0:03 / 0:12"
            && Field<HashSet<char>>(piano, "activeLowKeys").SetEquals(new[] { '1' })
            && Field<HashSet<char>>(piano, "activeHighKeys").SetEquals(new[] { '1' })
            && Field<int>(form, "pianoOnlineHighlightedLength") > 0,
            "audio position drives progress, elapsed time, both chord keys and the monitor notation highlight");
        var volume = NeonUiTestRoutes3180.Named<StudioSeekBar315>(form, "NeonVolume3180");
        Call(volume, "OnKeyDown", new KeyEventArgs(Keys.Home));
        for (int step = 0; step < 5; step++) Call(volume, "OnKeyDown", new KeyEventArgs(Keys.Right));
        check(Math.Abs(first.Volume - 0.25f) < 0.00001f && Field<Label>(form, "previewVolumeLabel").Text.Contains("25%"),
            "volume changes reach the active local session immediately");
        tabs.SelectedTab = Field<TabPage>(form, "SettingsTabPage");
        first.PositionMs = 6000;
        Call(form, "UpdateLocalPreviewDisplay");
        tabs.SelectedTab = Field<TabPage>(form, "PianoOnlineTabPage");
        Call(form, "UpdateLocalPreviewDisplay");
        check(Field<StudioSeekBar315>(form, "previewProgress").Value == 500 && sessions.Count == 1 && !firstTask.IsCompleted,
            "changing pages does not restart preview, and returning to the monitor shows the current position");

        NeonUiTestRoutes3180.Named<Button>(form, "NeonStop3180").PerformClick();
        WaitFor(() => first.Canceled, "preview Stop cancellation");
        check(!first.Disposed && (bool)Call(form, "IsAnythingPlaying") && !Field<Button>(form, "LoadButton").Enabled,
            "Stop keeps the document locked until the audio session has actually finished its cleanup");
        first.FinishCancellation();
        AwaitUi(firstTask);
        WaitFor(() => !(bool)Call(form, "IsAnythingPlaying"), "preview Stop completion");
        check(first.Disposed && NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180").Enabled
            && !NeonUiTestRoutes3180.Named<Button>(form, "NeonStop3180").Enabled
            && NeonUiTestRoutes3180.Named<StudioSeekBar315>(form, "NeonSeek3180").Value == 0
            && NeonUiTestRoutes3180.Named<Label>(form, "NeonPlaybackTime3180").Text.StartsWith("0:00 /", StringComparison.Ordinal)
            && Field<HashSet<char>>(piano, "activeLowKeys").Count == 0 && Field<HashSet<char>>(piano, "activeHighKeys").Count == 0
            && Field<Label>(form, "pianoModeLabel").Text.Contains("остановлен") && DocumentJson() == original,
            "completed Stop releases the preview, clears held visual keys and preserves the exact score and keyboard settings");

        NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180").PerformClick();
        WaitFor(() => sessions.Count == 2 && sessions[1].Started, "preview restart");
        ControlledPreview second = sessions[1];
        string completedTitle = form.NeonPlaybackTitle3180;
        second.Complete();
        AwaitUi(Field<Task>(form, "localPreviewTask"));
        Call(form, "RefreshNeonPlayback3180");
        var sharedProgress = NeonUiTestRoutes3180.Named<StudioSeekBar315>(form, "NeonSeek3180");
        var sharedTime = NeonUiTestRoutes3180.Named<Label>(form, "NeonPlaybackTime3180");
        var sharedTitle = Field<Control>(form, "neonNowPlaying3180");
        bool naturalCompletionCorrect = second.Disposed && Field<StudioSeekBar315>(form, "previewProgress").Value == 1000
            && Field<Label>(form, "previewTimeLabel").Text == "0:12 / 0:12"
            && sharedProgress.Value == 1000 && sharedTime.Text == "0:12 / 0:12"
            && !sharedProgress.Enabled && completedTitle.Length > 0 && sharedTitle.AccessibleName.Contains(completedTitle)
            && NeonUiTestRoutes3180.FullyVisible(sharedProgress) && NeonUiTestRoutes3180.FullyVisible(sharedTime)
            && Field<Label>(form, "pianoModeLabel").Text.Contains("завершён") && DocumentJson() == original;
        if (!naturalCompletionCorrect)
            Console.WriteLine("PREVIEW RESTART DIAGNOSTIC disposed=" + second.Disposed
                + "; progress=" + Field<StudioSeekBar315>(form, "previewProgress").Value
                + "; time=" + Field<Label>(form, "previewTimeLabel").Text
                + "; status=" + Field<Label>(form, "pianoModeLabel").Text
                + "; shared_progress=" + sharedProgress.Value + "; shared_time=" + sharedTime.Text
                + "; shared_title=" + sharedTitle.AccessibleName
                + "; document_exact=" + (DocumentJson() == original)
                + "; song_index=" + second.CurrentSongIndex
                + "; task=" + Field<Task>(form, "localPreviewTask").Status);
        check(naturalCompletionCorrect,
            "preview can restart after Stop and natural completion reports the full duration without modifying the score");
        NeonUiTestRoutes3180.Navigate(form, 1); NeonUiTestRoutes3180.Navigate(form, 7);
        Call(form, "RefreshNeonPlayback3180");
        check(sharedProgress.Value == 1000 && sharedTime.Text == "0:12 / 0:12"
            && sharedTitle.AccessibleName.Contains(completedTitle) && sessions.Count == 2 && DocumentJson() == original,
            "3180 the completed source title and its actual 12-second duration survive page navigation without starting another session");

        tabs.SelectedTab = Field<TabPage>(form, "MainTabPage");
        var partMenu = NeonUiTestRoutes3180.OpenPartMenu(form);
        partMenu.Items.Cast<ToolStripItem>().Single(item => item.Text.StartsWith("Очистить открытую партию", StringComparison.Ordinal)).PerformClick();
        partMenu.Close();
        AwaitUi(Field<Task>(form, "importTask"));
        tabs.SelectedTab = Field<TabPage>(form, "PianoOnlineTabPage");
        check(Field<StudioSeekBar315>(form, "previewProgress").Value == 0
            && Field<Label>(form, "previewTimeLabel").Text == "0:00 / 0:00"
            && sharedProgress.Value == 0 && sharedTime.Text == "0:00 / 0:00"
            && !sharedTitle.AccessibleName.Contains(completedTitle)
            && !NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180").Enabled,
            "clearing/replacing the score clears the previous song's preview time and progress");
        AwaitUi((Task)Call(form, "StartLocalPreviewAsync"));
        check(sessions.Count == 2 && Field<Label>(form, "pianoModeLabel").Text.Contains("Сначала"),
            "empty-score preview is rejected locally without opening an audio session");
        Field<Button>(form, "previewChooseSongButton").PerformClick();
        check(tabs.SelectedTab == Field<TabPage>(form, "MainTabPage"),
            "only the explicit Choose in Studio action navigates away from the monitor");

        LoadManual(form, "123");
        tabs.SelectedTab = Field<TabPage>(form, "PianoOnlineTabPage");
        string beforeError = DocumentJson();
        form.PreviewSessionFactory = () => { throw new InvalidOperationException("AUDIT audio unavailable"); };
        AwaitUi((Task)Call(form, "StartLocalPreviewAsync"));
        check(!(bool)Call(form, "IsAnythingPlaying") && NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180").Enabled
            && PreviewIssueExposed(form, "AUDIT audio unavailable")
            && !Field<Label>(form, "previewTimeLabel").Text.Contains("Подготовка") && DocumentJson() == beforeError,
            "audio-device creation failure appears on the monitor and restores the controls without changing the document");
        var failure = new ControlledPreview();
        form.PreviewSessionFactory = () => failure;
        Task failedTask = (Task)Call(form, "StartLocalPreviewAsync");
        WaitFor(() => failure.Started, "asynchronous audio error start");
        failure.Fail("AUDIT audio worker failed");
        AwaitUi(failedTask);
        check(failure.Disposed && !(bool)Call(form, "IsAnythingPlaying")
            && PreviewIssueExposed(form, "AUDIT audio worker failed") && keyboard.Calls == 0,
            "an asynchronous audio failure is observed, disposes its session and cannot fall back to external input");

        int earlyFactories = 0;
        form.PreviewSessionFactory = () => { earlyFactories++; return new ControlledPreview(); };
        Task early = (Task)Call(form, "StartLocalPreviewAsync");
        check(!early.IsCompleted && !Field<Task>(form, "localPreviewTask").IsCompleted
            && Field<CancellationTokenSource>(form, "localPreviewCancellation") != null && earlyFactories == 0,
            "preview publishes its pending task and cancellation owner before a short preparation can open audio");
        Task stopping = (Task)Call(form, "StopManagedPlaybackAsync");
        AwaitUi(stopping); AwaitUi(early);
        check(earlyFactories == 0 && !(bool)Call(form, "IsAnythingPlaying") && Field<Button>(form, "LoadButton").Enabled
            && !Field<Label>(form, "previewTimeLabel").Text.Contains("Подготовка"),
            "immediate Stop cancels preview preparation before an audio session is opened");

        Autoplayer.RestoreDocument(new SongDocument());
        int firstPitch = PianoKeyboardLayout.GetMidiNote(0, false);
        int secondPitch = PianoKeyboardLayout.GetMidiNote(0, true);
        Autoplayer.LoadTimedSong(new[] {
            new TimedNoteEvent { StartMs = 600, DurationMs = 120, MidiNoteNumber = firstPitch, Character = '1', Velocity = 81 },
            new TimedNoteEvent { StartMs = 900, DurationMs = 200, MidiNoteNumber = secondPitch, Character = '!', Velocity = 93 }
        }, durationMs: 1200, midiEvents: new[] {
            new TimedMidiEvent { TimeMs = 600, Status = 0x90, Data1 = firstPitch, Data2 = 81 },
            new TimedMidiEvent { TimeMs = 720, Status = 0x80, Data1 = firstPitch },
            new TimedMidiEvent { TimeMs = 900, Status = 0x90, Data1 = secondPitch, Data2 = 93 },
            new TimedMidiEvent { TimeMs = 1100, Status = 0x80, Data1 = secondPitch }
        });
        Set(form, "documentGeneration", Field<int>(form, "documentGeneration") + 1);
        form.UpdateEverything();
        string exactDocument = DocumentJson();
        var shortcutPreview = new ControlledPreview(); int shortcutFactories = 0;
        form.PreviewSessionFactory = () => { shortcutFactories++; return shortcutPreview; };
        tabs.SelectedTab = Field<TabPage>(form, "PianoOnlineTabPage");
        form.Activate();
        NeonUiTestRoutes3180.Named<StudioSeekBar315>(form, "NeonVolume3180").Focus();
        var startKey = new KeyEventArgs(Field<Keys>(form, "startKey"));
        Call(form, "GKS_KeyDown", form, startKey);
        Application.DoEvents();
        WaitFor(() => shortcutPreview.Started, "shared preview shortcut start");
        object shortcutOwner = Field<CancellationTokenSource>(form, "localPreviewCancellation");
        check(startKey.Handled && shortcutPreview.Started && keyboard.Calls == 0
            && tabs.SelectedTab == Field<TabPage>(form, "PianoOnlineTabPage"),
            "the configured Start shortcut uses the selected local destination on Preview without switching pages or sending game input");
        NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180").PerformClick();
        WaitFor(() => shortcutPreview.Started, "monitor manual start");
        check(tabs.SelectedTab == Field<TabPage>(form, "PianoOnlineTabPage")
            && shortcutPreview.Document.Document.MidiEvents.Count == 4
            && shortcutPreview.Document.Document.TimedNotes.Count == 2
            && Field<NotationEditor>(form, "NoteTextBox").ReadOnly && keyboard.Calls == 0
            && shortcutFactories == 1 && shortcutOwner != null
            && ReferenceEquals(shortcutOwner, Field<CancellationTokenSource>(form, "localPreviewCancellation")),
            "F2 previews the full exact MIDI; the disabled duplicate Start creates no new factory/owner and notation stays protected");
        var stopKey = new KeyEventArgs(Field<Keys>(form, "stopKey"));
        Call(form, "GKS_KeyDown", form, stopKey);
        Application.DoEvents();
        AwaitUi(Field<Task>(form, "localPreviewTask"));
        check(stopKey.Handled && shortcutPreview.Canceled && shortcutPreview.Disposed && keyboard.Calls == 0,
            "the configured Stop shortcut cancels and disposes the captured local preview owner without game input");
        NeonUiTestRoutes3180.Named<Button>(form, "NeonStop3180").PerformClick();
        AwaitUi(Field<Task>(form, "localPreviewTask"));
        check(shortcutPreview.Canceled && shortcutPreview.Disposed
            && DocumentJson() == exactDocument && Field<NotationEditor>(form, "NoteTextBox").ReadOnly
            && shortcutFactories == 1 && Field<CancellationTokenSource>(form, "localPreviewCancellation") == null,
            "F4 cleanup and an inactive Stop leave exact MIDI source times, velocity, pitch and keyboard mode unchanged");
    }

    private static void CheckClosing(RecordingKeyboard keyboard, Action<bool, string> check)
    {
        GraphicalUserInterface form = NewForm();
        string sessionPath = (string)Call(form, "GetLastSessionPath");
        byte[] originalSession = File.Exists(sessionPath) ? File.ReadAllBytes(sessionPath) : null;
        try
        {
            LoadManual(form, "[12]34");
            Field<TabControl>(form, "tabControl1").SelectedTab = Field<TabPage>(form, "PianoOnlineTabPage");
            var session = new ControlledPreview { CompleteOnCancellation = false };
            form.PreviewSessionFactory = () => session;
            Task playing = (Task)Call(form, "StartLocalPreviewAsync");
            WaitFor(() => session.Started, "preview before closing");
            form.Close();
            check(session.Canceled && Field<bool>(form, "isClosing") && !form.IsDisposed
                && !NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180").Enabled
                && !Field<Button>(form, "LoadButton").Enabled,
                "FormClosing immediately cancels preview and waits with all new work disabled");
            session.FinishCancellation();
            AwaitUi(playing);
            WaitFor(() => form.IsDisposed, "asynchronous FormClosing");
            check(session.Disposed && Field<bool>(form, "closeReady") && keyboard.Calls == 0
                && File.Exists(sessionPath) && SongDocumentCodec.Load(sessionPath).Notes == "[12]34",
                "closing awaits audio cleanup before disposing the window and saving the current session");
        }
        finally
        {
            if (!form.IsDisposed) { StopAndDetach(form); form.Dispose(); }
            if (originalSession == null) { if (File.Exists(sessionPath)) File.Delete(sessionPath); }
            else File.WriteAllBytes(sessionPath, originalSession);
        }
    }

    private static bool PreviewIssueExposed(GraphicalUserInterface form, string detail)
    {
        // Since 3.13 the visible message is concise, with the complete error in
        // the accessible details action and status tooltip. Verify both layers.
        var issue = Field<UserFacingIssue3130>(form, "previewIssue3130");
        var label = Field<Label>(form, "pianoModeLabel");
        var details = Field<Button>(form, "monitorIssueDetails3130");
        return issue != null && label.Visible && label.Text == issue.DisplayText && label.ForeColor == StudioTheme.Error
            && issue.Details.Contains(detail) && Field<ToolTip>(form, "toolTip1").GetToolTip(label) == issue.Details
            && details.Visible && details.Enabled;
    }

    private static void LoadManual(GraphicalUserInterface form, string notation)
    {
        Autoplayer.RestoreDocument(new SongDocument { Notes = notation });
        Set(form, "documentGeneration", Field<int>(form, "documentGeneration") + 1);
        form.UpdateEverything();
        Call(form, "SetDocumentBusyControls");
    }
    private static string DocumentJson() { return new JavaScriptSerializer().Serialize(Autoplayer.CaptureDocument()); }

    private static bool ReachByTab(Form form, Control start, Control target)
    {
        if (!target.Enabled || !target.Visible || !target.TabStop) return false;
        start.Focus();
        for (int step = 0; step < 200; step++)
        {
            Control focused = Descendants(form).FirstOrDefault(control => control.Focused);
            if (focused == target || target.ContainsFocus) return true;
            if (!form.SelectNextControl(focused, true, true, true, true)) return false;
        }
        return false;
    }
    private static IEnumerable<Control> Descendants(Control parent)
    {
        foreach (Control child in parent.Controls)
        {
            yield return child;
            foreach (Control grandchild in Descendants(child)) yield return grandchild;
        }
    }
    private static void InspectControlBounds(Control parent, string location, List<string> errors)
    {
        foreach (Control child in parent.Controls)
        {
            if (!child.Visible) continue;
            bool actionable = child is Button || child is TextBoxBase || child is ComboBox || child is ListBox
                || child is ListView || child is NumericUpDown || child is TrackBar;
            var scrollingParent = parent as ScrollableControl;
            // UpDownBase owns an internal edit and arrow surface. Their native
            // widths are not standalone target sizes; the outer numeric control
            // keeps the same minimum/bounds checks, with range fit checked above.
            if (actionable && !(parent is UpDownBase) && (child.Width < 20 || child.Height < 14))
                errors.Add(location + "/" + child.Name + " too small " + child.Bounds);
            if (actionable && !(parent is UpDownBase) && (scrollingParent == null || !scrollingParent.AutoScroll)
                && (child.Left < -2 || child.Top < -2 || child.Right > parent.ClientSize.Width + 2 || child.Bottom > parent.ClientSize.Height + 2))
                errors.Add(location + "/" + child.Name + " outside " + child.Bounds);
            InspectControlBounds(child, location + "/" + (child.Name.Length == 0 ? child.GetType().Name : child.Name), errors);
        }
    }
    private static bool FullyVisibleInsidePage(Control child, TabPage page)
    {
        if (!child.Visible || child.Width <= 0 || child.Height <= 0) return false;
        Rectangle onPage = page.RectangleToClient(child.RectangleToScreen(child.ClientRectangle));
        return page.ClientRectangle.Contains(onPage);
    }
    private static bool ButtonCaptionFits(Button button)
    {
        Size measured = TextRenderer.MeasureText(button.Text, button.Font,
            new Size(Math.Max(1, button.ClientSize.Width - button.Padding.Horizontal - 4), int.MaxValue),
            TextFormatFlags.WordBreak | TextFormatFlags.NoPrefix | TextFormatFlags.NoPadding);
        return measured.Height <= button.ClientSize.Height - button.Padding.Vertical - 2;
    }
    private static void StopAndDetach(GraphicalUserInterface form)
    {
        var session = Field<ILocalPreviewSession>(form, "localPreviewSession") as ControlledPreview;
        if (session != null) { session.CompleteOnCancellation = true; session.FinishCancellation(); }
        AwaitUi((Task)Call(form, "StopManagedPlaybackAsync"));
        Autoplayer.SongWasInteruptedByException -= (AutoplayerExceptionEvent)Delegate.CreateDelegate(typeof(AutoplayerExceptionEvent), form, "ExceptionHandler");
        Autoplayer.NotePlaying -= (AutoplayerNoteIndexEvent)Delegate.CreateDelegate(typeof(AutoplayerNoteIndexEvent), form, "OnNotePlaying");
        Field<IDisposable>(form, "gkh").Dispose();
        Field<System.Windows.Forms.Timer>(form, "editorParseTimer").Dispose();
        try { Field<CancellationTokenSource>(form, "lifetimeCancellation").Cancel(); }
        catch (ObjectDisposedException) { }
    }
    private static void AwaitUi(Task task)
    {
        WaitFor(() => task.IsCompleted, "UI task");
        task.GetAwaiter().GetResult();
    }
    private static void WaitFor(Func<bool> condition, string name)
    {
        Stopwatch elapsed = Stopwatch.StartNew();
        while (!condition())
        {
            if (elapsed.Elapsed.TotalSeconds > 15) throw new TimeoutException("Interface audit timed out: " + name);
            Application.DoEvents(); Thread.Sleep(1);
        }
    }
    private static object Call(object value, string name, params object[] arguments)
    {
        MethodInfo method = value.GetType().GetMethods(BindingFlags.Instance | BindingFlags.NonPublic)
            .SingleOrDefault(candidate => candidate.Name == name && candidate.GetParameters().Length == arguments.Length);
        if (method == null) throw new MissingMethodException(value.GetType().Name, name);
        try { return method.Invoke(value, arguments); }
        catch (TargetInvocationException error) { throw error.InnerException ?? error; }
    }
    private static T Field<T>(object value, string name)
    {
        FieldInfo field = value.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic);
        if (field == null) throw new MissingFieldException(value.GetType().Name, name);
        return (T)field.GetValue(value);
    }
    private static void Set(object value, string name, object field)
    { value.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic).SetValue(value, field); }
}
