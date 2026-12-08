using System;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using DarkUI.Config;
using DarkUI.Controls;
using DarkUI.Renderers;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

/// <summary>Interactive-layout regression harness. Uses a fresh profile and never injects input or plays audio.</summary>
internal static class Settings311GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;
    private sealed class NoInput : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Settings tests cannot inject keys."); }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }

    internal static int RunPreview(string output)
    {
        Directory.CreateDirectory(output);
        string priorProfile = Environment.GetEnvironmentVariable("PIANINO_SETTINGS_PROFILE");
        string profile = Path.Combine(Path.GetFullPath(output), "settings-test-profile-" + Guid.NewGuid().ToString("N"));
        Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", profile);
        NativeGuiTestHost3170.Initialize();
        GraphicalUserInterface.BackgroundPrefetchDefault = false;
        GraphicalUserInterface.CatalogPersistenceDefault = false;
        var document = Autoplayer.CaptureDocument(); var sink = Autoplayer.KeyboardSink; var input = new NoInput();
        Autoplayer.RestoreDocument(new SongDocument()); Autoplayer.KeyboardSink = input;
        int checks = 0, failures = 0;
        Action<bool, string> check = (ok, message) => { checks++; if (!ok) failures++; Console.WriteLine((ok ? "PASS " : "FAIL ") + message); };
        try
        {
            using (var form = new GraphicalUserInterface())
            {
                Field<IDisposable>(form, "gkh").Dispose();
                form.Show(); Application.DoEvents(); form.MinimumSize = Size.Empty; form.ClientSize = new Size(1008, 660);
                UiPreview.LoadPreviewMidi(); form.UpdateEverything();
                string notation = Autoplayer.CurrentNotation; long revision = Autoplayer.CurrentDocumentRevision;
                Call(form, "OpenSettingsSection311", "interface"); Application.DoEvents();
                var navigation = Field<FlowLayoutPanel>(form, "settingsNavigation311");
                check(navigation.Controls.Count == 7 && navigation.Controls[0].Text == "Интерфейс"
                    && Field<Label>(form, "settingsHeading311").Text == "Интерфейс",
                    "settings opens on Interface with seven named sections");
                check(Field<Button>(form, "compositionSettingsButton311").Parent != null,
                    "current composition parameters have a separate Studio action");

                var density = Field<ComboBox>(form, "settingsDensity311");
                var scale = Field<ComboBox>(form, "settingsTextSize311");
                var apply = Field<Button>(form, "settingsApply311");
                var search = Field<TextBox>(form, "settingsSearch311");
                bool compactBefore = StudioTheme.Compact; int scaleBefore = StudioTheme.TextScalePercent;
                density.SelectedIndex = compactBefore ? 0 : 1; scale.SelectedIndex = 2;
                check(apply.Enabled && StudioTheme.Compact == compactBefore && StudioTheme.TextScalePercent == scaleBefore,
                    "Interface edits remain a draft until Apply");
                Field<Button>(form, "settingsCancel311").PerformClick();
                check(!apply.Enabled && density.SelectedIndex == (compactBefore ? 1 : 0) && StudioTheme.TextScalePercent == scaleBefore,
                    "Cancel restores the visible draft without changing the active font or density");

                density.SelectedIndex = 1; scale.SelectedIndex = 2;
                Pump(Field<Task>(form, "layoutPreferenceWrite"));
                var saveGate = new TaskCompletionSource<bool>();
                form.GetType().GetField("layoutPreferenceWrite", Private).SetValue(form, saveGate.Task);
                var savingInterface = (Task)Call(form, "ApplySettingsSection311Async");
                check(!savingInterface.IsCompleted && !search.Enabled && !navigation.Enabled,
                    "an asynchronous settings save cannot race search or section navigation");
                saveGate.SetResult(true); Pump(savingInterface); Application.DoEvents();
                string interfacePath = (string)form.GetType().GetProperty("StudioLayoutPreferencePath", Private).GetValue(form, null);
                check(StudioTheme.Compact && StudioTheme.TextScalePercent == 125 && !apply.Enabled && search.Enabled && navigation.Enabled
                    && File.Exists(interfacePath) && File.ReadAllText(interfacePath).Contains("\"TextScalePercent\":125"),
                    "Apply saves density and text size in the isolated durable profile and restores settings navigation");
                CheckSettingsLayout(form, check, "minimum width at 125%");
                Save(form, output, "settings-interface-125-minimum");

                search.Text = "интерфейс текст";
                check(Field<Label>(form, "settingsHeading311").Text == "Интерфейс"
                    && scale.Parent.Visible && !density.Parent.Visible,
                    "search combines a section keyword with a setting label instead of showing an empty section");
                search.Text = "нажатие группами";
                var execution = Field<Panel>(form, "settingsBody311").Controls.OfType<FlowLayoutPanel>().Single(c => c.Name == "SettingsSection_execution");
                check(Field<Label>(form, "settingsHeading311").Text == "Исполнение и клавиши"
                    && execution.Controls.Cast<Control>().All(row => row.Visible),
                    "search terms spread across settings rows keep the matching section visible");
                search.Text = "громкость";
                check(navigation.Controls.Cast<Control>().Count(c => c.Visible) == 1
                    && Field<Label>(form, "settingsHeading311").Text == "Предпросмотр",
                    "settings search exposes the matching audio section");
                search.Text = "несуществующийпараметр";
                check(!apply.Enabled && navigation.Controls.Cast<Control>().All(c => !c.Visible)
                    && Field<Label>(form, "settingsHeading311").Text == "Настройка не найдена",
                    "search has an explicit empty state and cannot apply a hidden section");
                search.Clear(); Call(form, "SelectSettingsSection311", "interface");
                Field<Button>(form, "settingsReset311").PerformClick();
                check(StudioTheme.TextScalePercent == 125 && apply.Enabled,
                    "reset prepares defaults without silently changing the running interface");
                Pump((Task)Call(form, "ApplySettingsSection311Async"));
                check(StudioTheme.TextScalePercent == 100 && !StudioTheme.Compact,
                    "applying defaults restores the standard scale and density");

                var body = Field<Panel>(form, "settingsBody311");
                var library = body.Controls.OfType<FlowLayoutPanel>().Single(c => c.Name == "SettingsSection_library");
                var actionGate = new TaskCompletionSource<bool>();
                var actionDone = new TaskCompletionSource<bool>();
                int actionCalls = 0;
                Func<Task> delayedAction = async () => { actionCalls++; await actionGate.Task; actionDone.SetResult(true); };
                Call(form, "AddSettingsAction311", library, "Тест фонового действия", "Без ввода и записи данных", delayedAction, true, false);
                Call(form, "SelectSettingsSection311", "library");
                var delayedRow = library.Controls[library.Controls.Count - 1];
                var delayedButton = delayedRow.Controls.OfType<Button>().Single();
                library.ScrollControlIntoView(delayedButton); delayedButton.PerformClick();
                delayedButton.PerformClick();
                check(actionCalls == 1 && !delayedButton.Enabled,
                    "a pending settings action cannot be launched a second time by another click");
                Call(form, "SelectSettingsSection311", "interface"); scale.SelectedIndex = 1;
                actionGate.SetResult(true); Pump(actionDone.Task); Application.DoEvents();
                check(scale.SelectedIndex == 1 && apply.Enabled && delayedButton.Enabled,
                    "a delayed library action restores its button and cannot overwrite a newer Interface draft after navigation");
                Field<Button>(form, "settingsCancel311").PerformClick();
                library.Controls.Remove(delayedRow); delayedRow.Dispose();

                var toggleGate = new TaskCompletionSource<bool>();
                int toggleCalls = 0;
                Func<Task> toggleAction = () => {
                    if (++toggleCalls > 1) toggleGate.TrySetResult(true);
                    return toggleGate.Task;
                };
                Call(form, "AddSettingsAction311", library, "Тест запуска и остановки", "Без воспроизведения звука", toggleAction, false, true);
                Call(form, "SelectSettingsSection311", "library");
                var toggleRow = library.Controls[library.Controls.Count - 1];
                var toggleButton = toggleRow.Controls.OfType<Button>().Single();
                library.ScrollControlIntoView(toggleButton); toggleButton.PerformClick();
                bool stopAvailable = toggleButton.Enabled && !toggleGate.Task.IsCompleted;
                toggleButton.PerformClick(); Pump(toggleGate.Task);
                check(stopAvailable && toggleCalls == 2 && toggleButton.Enabled,
                    "a start/stop settings action accepts its second click while the first call is pending without playing audio");
                library.Controls.Remove(toggleRow); toggleRow.Dispose();

                Call(form, "SelectSettingsSection311", "execution");
                var hold = Field<NumericUpDown>(form, "settingsHold311");
                var originalHold = hold.Value;
                var start = Field<TextBox>(form, "settingsStartKey311"); var stop = Field<TextBox>(form, "settingsStopKey311");
                var pause = Field<TextBox>(form, "settingsPauseKey31710");
                string oldStart = start.Text, oldPause = pause.Text, oldStop = stop.Text;
                var activeStart = Field<Keys>(form, "startKey"); var activePause = Field<Keys>(form, "pauseKey");
                var activeStop = Field<Keys>(form, "stopKey"); int activeHold = Field<int>(form, "manualHoldMs");
                var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
                string savedStart = settings.StartHotkey, savedPause = settings.PauseHotkey, savedStop = settings.StopHotkey;
                int savedHold = settings.SingleKeyHoldMs;
                foreach (string conflict in new[] { "Start/Stop", "Start/Pause", "Pause/Stop" })
                {
                    hold.Value = originalHold + 1;
                    if (conflict == "Start/Stop") stop.Text = start.Text;
                    else if (conflict == "Start/Pause") pause.Text = start.Text;
                    else stop.Text = pause.Text;
                    string draftStart = start.Text, draftPause = pause.Text, draftStop = stop.Text;
                    Pump((Task)Call(form, "ApplySettingsSection311Async"));
                    check(apply.Enabled && Field<Label>(form, "settingsStatus311").Text.Contains("три разные клавиши")
                        && start.Text == draftStart && pause.Text == draftPause && stop.Text == draftStop
                        && hold.Value == originalHold + 1
                        && Field<Keys>(form, "startKey") == activeStart && Field<Keys>(form, "pauseKey") == activePause
                        && Field<Keys>(form, "stopKey") == activeStop && Field<int>(form, "manualHoldMs") == activeHold
                        && settings.StartHotkey == savedStart && settings.PauseHotkey == savedPause
                        && settings.StopHotkey == savedStop && settings.SingleKeyHoldMs == savedHold,
                        "invalid duplicate shortcuts keep the draft and preserve active settings (" + conflict + ")");
                    Field<Button>(form, "settingsCancel311").PerformClick();
                    check(!apply.Enabled && hold.Value == originalHold && start.Text == oldStart
                        && pause.Text == oldPause && stop.Text == oldStop,
                        "Cancel restores all execution fields after failed " + conflict + " validation");
                }
                hold.Value = originalHold + 1;
                Pump((Task)Call(form, "ApplySettingsSection311Async"));
                check(Field<int>(form, "manualHoldMs") == (int)hold.Value
                    && Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default.SingleKeyHoldMs == (int)hold.Value,
                    "execution Apply updates the existing profile and active manual timing together");

                Call(form, "SelectSettingsSection311", "preview");
                var volume = Field<NumericUpDown>(form, "audioVolumeDraft311");
                var actualVolume = Field<TrackBar>(form, "previewVolume"); decimal initialVolume = volume.Value;
                volume.Value = initialVolume == 63 ? 64 : 63;
                check(actualVolume.Value == (int)initialVolume, "preview volume draft does not change active audio");
                Field<Button>(form, "settingsCancel311").PerformClick();
                check(volume.Value == initialVolume && !apply.Enabled, "preview Cancel restores volume without playback");
                Save(form, output, "settings-preview");

                Call(form, "SelectSettingsSection311", "interface");
                ComboStates(form, density, check, output);
                NestedMenu(form, check, output);
                SheetMusicCard(form, check, output);
                check(Autoplayer.CurrentNotation == notation && Autoplayer.CurrentDocumentRevision == revision
                    && !Autoplayer.IsPlaying && input.Calls == 0,
                    "settings, themes and covers preserve the composition and send no external keys");
                form.Close(); Wait(() => form.IsDisposed);
            }
            Storage311GuiRegressionTests.Run(check, output);
        }
        catch (Exception error) { failures++; Console.WriteLine("GUI TEST ERROR " + error); }
        finally
        {
            Autoplayer.RestoreDocument(document); Autoplayer.KeyboardSink = sink;
            Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", priorProfile);
        }
        Console.WriteLine("RESULT settings311: " + checks + " checks, " + failures + " failures");
        return failures == 0 ? 0 : 1;
    }

    private static void CheckSettingsLayout(GraphicalUserInterface form, Action<bool, string> check, string scenario)
    {
        Application.DoEvents(); Call(form, "ArrangeSettings311"); Application.DoEvents();
        var nav = Field<FlowLayoutPanel>(form, "settingsNavigation311");
        var panel = Field<Panel>(form, "settingsBody311");
        var content = panel.Controls.Cast<Control>().Single(c => c.Visible);
        check(!nav.HorizontalScroll.Visible && nav.Controls.Cast<Control>().Where(c => c.Visible).All(c => c.Left >= 0 && c.Right <= nav.ClientSize.Width),
            scenario + ": section navigation fits without horizontal scrolling");
        check(!((ScrollableControl)content).HorizontalScroll.Visible
            && content.Controls.Cast<Control>().Where(c => c.Visible).All(c => c.Right <= content.ClientSize.Width),
            scenario + ": settings rows stay inside the scrolling pane");
        var page = Field<TabPage>(form, "SettingsTabPage");
        int previousOffset = -page.AutoScrollPosition.Y;
        var buttons = new[] { Field<Button>(form, "settingsApply311"), Field<Button>(form, "settingsCancel311"), Field<Button>(form, "settingsReset311") };
        CatalogUi3180Fixture.Reach(Field<Control>(form, "settingsFooterActions311"));
        check(buttons.All(NeonUiTestRoutes3180.FullyVisible) && buttons.All(CatalogUi3180Fixture.CaptionFits),
            scenario + ": native page scrolling exposes complete Apply, Cancel and Reset buttons with readable captions");
        check(!page.HorizontalScroll.Visible && (page.AutoScrollMinSize.Height <= page.ClientSize.Height || page.VerticalScroll.Visible),
            scenario + ": oversized settings content exposes a real vertical scrollbar without horizontal overflow");
        page.AutoScrollPosition = new Point(0, previousOffset); Application.DoEvents();
    }

    private static void ComboStates(Form form, ComboBox combo, Action<bool, string> check, string output)
    {
        check(combo is DarkComboBox && combo.DropDownStyle == ComboBoxStyle.DropDownList && combo.TabStop,
            "shared combo uses themed drawing while preserving keyboard focus and list selection");
        combo.Focus(); Application.DoEvents();
        using (var image = new Bitmap(combo.Width, combo.Height))
        {
            combo.DrawToBitmap(image, combo.ClientRectangle);
            int highlighted = 0, samples = 0;
            for (int y = 4; y < image.Height - 4; y++) for (int x = 4; x < image.Width - 22; x++)
            { samples++; if (image.GetPixel(x, y).ToArgb() == SystemColors.Highlight.ToArgb()) highlighted++; }
            check(samples > 0 && highlighted < samples / 8,
                "focused closed combo does not paint a native text-selection rectangle");
            image.Save(Path.Combine(output, "combo-focused.png"), ImageFormat.Png);
        }
        bool enabled = combo.Enabled; combo.Enabled = false; Application.DoEvents();
        using (var image = new Bitmap(combo.Width, combo.Height))
        { combo.DrawToBitmap(image, combo.ClientRectangle); image.Save(Path.Combine(output, "combo-disabled.png"), ImageFormat.Png); }
        combo.Enabled = enabled;
        using (var bitmap = new Bitmap(280, 38))
        using (var graphics = Graphics.FromImage(bitmap))
        {
            typeof(DarkComboBox).GetMethod("OnDrawItem", Private).Invoke(combo, new object[] {
                new DrawItemEventArgs(graphics, combo.Font, new Rectangle(0, 0, bitmap.Width, bitmap.Height), 0, DrawItemState.Selected | DrawItemState.Focus) });
            check(bitmap.GetPixel(270, 20).ToArgb() == Colors.BlueSelection.ToArgb(),
                "opened combo selection uses the same dark palette");
            bitmap.Save(Path.Combine(output, "combo-popup-selected.png"), ImageFormat.Png);
        }
    }

    private static void NestedMenu(Form form, Action<bool, string> check, string output)
    {
        foreach (bool production in new[] { false, true })
        using (var menu = production ? (DarkContextMenu)new StudioContextMenu3150() : new DarkContextMenu())
        {
            string scenario = production ? "production Studio context menu" : "shared dark context menu";
            ToolStripRenderer renderer = menu.Renderer;
            var parent = new ToolStripMenuItem("Вид интерфейса");
            var nested = new ToolStripMenuItem("Плотность");
            var checkedItem = new ToolStripMenuItem("Компактный") { Checked = true };
            var disabled = new ToolStripMenuItem("Недоступно") { Enabled = false };
            ToolStripMenuItem late = null, lateChecked = null, lateDisabled = null;
            int openings = 0;
            nested.DropDownOpening += (sender, args) => {
                openings++;
                if (late != null) return;
                late = new ToolStripMenuItem("Поздние варианты");
                lateChecked = new ToolStripMenuItem("Выбранный вариант") { Checked = true };
                lateDisabled = new ToolStripMenuItem("Пока недоступно") { Enabled = false };
                late.DropDownItems.Add(lateChecked); late.DropDownItems.Add(lateDisabled);
                nested.DropDownItems.Add(late);
            };
            nested.DropDownItems.Add(checkedItem); nested.DropDownItems.Add(disabled); parent.DropDownItems.Add(nested); menu.Items.Add(parent);
            menu.Show(form, new Point(250, 140)); parent.ShowDropDown(); nested.ShowDropDown(); Application.DoEvents();
            check(ReferenceEquals(parent.DropDown.Renderer, renderer) && ReferenceEquals(nested.DropDown.Renderer, renderer)
                && checkedItem.BackColor.ToArgb() == Colors.GreyBackground.ToArgb()
                && disabled.BackColor.ToArgb() == Colors.GreyBackground.ToArgb()
                && checkedItem.Checked && !disabled.Enabled && disabled.ForeColor.ToArgb() == Colors.DisabledText.ToArgb(),
                scenario + ": nested checked and disabled items retain the exact renderer and dark palette");
            late.ShowDropDown(); Application.DoEvents();
            check(ReferenceEquals(late.DropDown.Renderer, renderer)
                && lateChecked.BackColor.ToArgb() == Colors.GreyBackground.ToArgb()
                && lateDisabled.BackColor.ToArgb() == Colors.GreyBackground.ToArgb()
                && lateChecked.Checked && !lateDisabled.Enabled
                && (!production || renderer is StudioMenuRenderer3150),
                scenario + ": a submenu added during Opening inherits the current renderer, checked/disabled state and Studio glyph renderer");
            for (int reopen = 0; reopen < 3; reopen++)
            {
                menu.Close(); menu.Show(form, new Point(250, 140));
                parent.ShowDropDown(); nested.ShowDropDown(); late.ShowDropDown(); Application.DoEvents();
            }
            int[] hooks = new[] { parent, nested, late }.Select(ThemeOpeningHandlerCount3163).ToArray();
            check(openings == 4 && hooks.All(count => count == 1)
                && new[] { parent, nested, late }.All(item => ReferenceEquals(item.DropDown.Renderer, renderer)),
                scenario + ": repeated openings keep one palette hook per submenu and preserve the renderer instance"
                    + "; user openings=" + openings + "; palette hooks=" + string.Join(",", hooks));
            Save(form, output, production ? "nested-menu-studio" : "nested-menu"); menu.Close();
        }
        LongStudioMenuFits3180(form, check);
    }

    private static void LongStudioMenuFits3180(Form form, Action<bool, string> check)
    {
        int priorScale = StudioTheme.TextScalePercent;
        string title = string.Concat(Enumerable.Repeat("Название пользовательской подборки с длинным описанием ", 24)) + "конец";
        try
        {
            foreach (int percent in new[] { 100, 125 })
            {
                StudioTheme.SetTextScale(percent);
                using (var menu = new StudioContextMenu3150())
                {
                    var group = new ToolStripMenuItem("Показать подборку");
                    ToolStripMenuItem choice = null;
                    group.DropDownOpening += (sender, args) => {
                        if (choice != null) return;
                        choice = new ToolStripMenuItem(title) { Checked = true };
                        group.DropDownItems.Add(choice);
                    };
                    // Keep one initial row so the native menu can be opened;
                    // the long user title itself is added by Opening.
                    group.DropDownItems.Add(new ToolStripMenuItem("Вся коллекция"));
                    menu.Items.Add(group);
                    menu.Show(form, new Point(250, 140));
                    group.Select(); group.ShowDropDown(); Application.DoEvents();
                    Rectangle area = Screen.FromControl(form).WorkingArea;
                    bool fits = choice != null && group.DropDown.Visible && choice.Visible
                        && area.Contains(group.DropDown.Bounds)
                        && group.DropDown.ClientRectangle.Contains(choice.Bounds)
                        && TextRenderer.MeasureText(title, choice.Font, Size.Empty,
                            TextFormatFlags.SingleLine | TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix).Width > area.Width
                        && choice.Text == title && choice.AccessibilityObject.Name == title && choice.Checked;
                    check(fits, "production Studio context menu at " + percent
                        + "%: a lazy long collection name keeps its full accessible title and checked state while its row and popup fit the monitor working area"
                        + "; popup=" + group.DropDown.Bounds + "; area=" + area + "; item=" + (choice == null ? "missing" : choice.Bounds.ToString()));
                    CatalogUi3180Fixture.RecordPopup(group.DropDown, "long-collection-" + percent);
                    group.HideDropDown(); menu.Close();
                }
            }
        }
        finally { StudioTheme.SetTextScale(priorScale); }
    }

    private static int ThemeOpeningHandlerCount3163(ToolStripItem item)
    {
        const BindingFlags fields = BindingFlags.Instance | BindingFlags.NonPublic | BindingFlags.Public;
        var list = (System.ComponentModel.EventHandlerList)typeof(System.ComponentModel.Component)
            .GetProperty("Events", BindingFlags.Instance | BindingFlags.NonPublic).GetValue(item, null);
        Type entryType = typeof(System.ComponentModel.EventHandlerList).GetNestedTypes(BindingFlags.NonPublic | BindingFlags.Public)
            .Single(type => type.GetFields(fields).Any(field => typeof(Delegate).IsAssignableFrom(field.FieldType))
                && type.GetFields(fields).Any(field => field.FieldType == type));
        object entry = typeof(System.ComponentModel.EventHandlerList).GetFields(fields)
            .Single(field => field.FieldType == entryType).GetValue(list);
        FieldInfo next = entryType.GetFields(fields).Single(field => field.FieldType == entryType);
        FieldInfo handler = entryType.GetFields(fields).Single(field => typeof(Delegate).IsAssignableFrom(field.FieldType));
        int count = 0;
        for (; entry != null; entry = next.GetValue(entry))
        {
            var value = handler.GetValue(entry) as Delegate;
            if (value != null) count += value.GetInvocationList().Count(callback => callback.Method.DeclaringType == typeof(DarkMenuRenderer)
                && callback.Method.Name == "ThemeOpening");
        }
        return count;
    }

    private static void SheetMusicCard(GraphicalUserInterface form, Action<bool, string> check, string output)
    {
        var tabs = Field<TabControl>(form, "tabControl1"); tabs.SelectedTab = Field<TabPage>(form, "GenreTabPage");
        var picture = Field<PictureBox>(form, "SongCoverPictureBox");
        var metadata = Field<Label>(form, "SongMetaLabel");
        var card = (SheetMusicDetailCard311)picture.Parent.Parent;
        var empty = card.Controls.Cast<Control>().Single(c => c.Name == "SheetMusicEmptyState");
        var open = Field<Button>(form, "LoadGenreSongButton");
        var append = Field<CheckBox>(form, "GenreAppendCheckBox");
        Image before = picture.Image; string titleBefore = metadata.Text;
        metadata.Text = ""; Application.DoEvents();
        check(empty.Visible && !metadata.Visible, "empty sheet-music card explains what appears after selection");
        Save(form, output, "sheet-music-empty");
        using (var wide = new Bitmap(420, 80))
        using (var tall = new Bitmap(80, 420))
        {
            metadata.Text = "Очень длинное название композиции и исполнителя для проверки карточки обложки";
            picture.Image = wide; form.PerformLayout(); card.PerformLayout(); Application.DoEvents();
            Rectangle coverBounds = picture.Bounds, titleBounds = metadata.Bounds;
            picture.Image = tall; card.PerformLayout(); Application.DoEvents();
            check(picture.Width == picture.Height && picture.SizeMode == PictureBoxSizeMode.Zoom
                && picture.Bounds == coverBounds && metadata.Bounds == titleBounds,
                "wide and tall covers stay centered in a stable square without moving metadata");
            check(open.Right <= card.ClientSize.Width && append.Right <= card.ClientSize.Width && append.Bottom <= card.ClientSize.Height,
                "sheet-music actions and append option remain inside the detail card");
            Save(form, output, "sheet-music-cover");
            picture.Image = before;
        }
        metadata.Text = titleBefore;
        using (var host = new Form { ClientSize = new Size(500, 290), StartPosition = FormStartPosition.CenterParent })
        using (var picture2 = new PictureBox())
        using (var small = new SheetMusicDetailCard311(picture2, new Label { Text = "Композиция" }, new Button { Text = "Открыть композицию" }, new CheckBox { Text = "Добавить к текущей" }) { Dock = DockStyle.Top })
        {
            host.Controls.Add(small); StudioTheme.Apply(host); host.Show(form); Application.DoEvents();
            check(small.UsesStackedActions && small.Controls.OfType<Button>().Single().Top >= picture2.Parent.Bottom
                && small.Controls.OfType<CheckBox>().Single().Bottom <= small.Height,
                "narrow detail card moves its actions under the cover and metadata");
            Save(host, output, "sheet-music-card-narrow"); host.Close();
        }
    }

    private static T Field<T>(object target, string name) { return (T)target.GetType().GetField(name, Private).GetValue(target); }
    private static object Call(object target, string name, params object[] args) { return target.GetType().GetMethod(name, Private).Invoke(target, args); }
    private static void Pump(Task task) { Wait(() => task.IsCompleted); task.GetAwaiter().GetResult(); }
    private static void Wait(Func<bool> completed)
    {
        var watch = Stopwatch.StartNew();
        while (!completed()) { if (watch.ElapsedMilliseconds > 20000) throw new TimeoutException("Settings UI operation did not finish."); Application.DoEvents(); Thread.Sleep(5); }
        Application.DoEvents();
    }
    private static void Save(Form form, string output, string name)
    {
        form.Refresh(); Application.DoEvents();
        using (var image = new Bitmap(form.ClientSize.Width, form.ClientSize.Height))
        {
            using (var graphics = Graphics.FromImage(image)) graphics.CopyFromScreen(form.PointToScreen(Point.Empty), Point.Empty, form.ClientSize);
            image.Save(Path.Combine(output, name + ".png"), ImageFormat.Png);
        }
    }
}
