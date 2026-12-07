using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.Core.Updates;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private sealed class SettingsSection311
        {
            internal string Id, Title, Keywords;
            internal FlowLayoutPanel Content;
            internal StudioNavigationButton Navigation;
            internal bool Dirty, Editable;
        }

        private readonly List<SettingsSection311> settingsSections311 = new List<SettingsSection311>();
        private readonly List<Tuple<Action, Action, Action>> previewTransactions311 = new List<Tuple<Action, Action, Action>>();
        private readonly Button compositionSettingsButton311 = new StudioButton { Name = "CompositionSettingsButton", Text = "Параметры партии", AccessibleName = "Темп и параметры текущей композиции" };
        private Panel legacySettingsParking311, settingsBody311, settingsHeader311, settingsFooter311;
        private TableLayoutPanel settingsGrid311;
        private FlowLayoutPanel settingsNavigation311, settingsFooterActions311;
        private TextBox settingsSearch311, settingsStartKey311, settingsStopKey311, settingsPauseKey31710, settingsApiKey311;
        private Label settingsHeading311, settingsStatus311, settingsUpdateStatus311, settingsPageTitle311, settingsSearchHint311;
        private Button settingsApply311, settingsCancel311, settingsReset311;
        private readonly StudioButton settingsSearchClear3140 = new StudioButton { Name = "SettingsSearchClear3140",
            Text = "Очистить", AccessibleName = "Очистить поиск по настройкам", Compact = true };
        private ComboBox settingsDensity311, settingsTextSize311, settingsView311, settingsKeyboardMode311, settingsUpdateMode311;
        private CheckBox settingsGuide311, settingsAutoTune311, settingsAutoOctave311;
        private NumericUpDown settingsHold311, settingsChord311, settingsBurst311, settingsGap311, settingsOctave311;
        private SettingsSection311 currentSettingsSection311;
        private bool settingsLoading311, settingsSaving311, settingsLayoutBusy311;
        private bool settingsLayoutQueued3176;

        partial void PopulatePreviewSettings311(FlowLayoutPanel panel);
        partial void RefreshPreviewSettings311();

        private void RegisterSettingsTransaction311(Action apply, Action cancel, Action validate = null)
        { previewTransactions311.Add(Tuple.Create(apply, cancel, validate)); }

        private void RunSettingsRefresh311(Action action)
        {
            bool before = settingsLoading311; settingsLoading311 = true;
            try { action(); } finally { settingsLoading311 = before; }
        }

        private void MarkSettingsChanged311()
        {
            if (settingsLoading311 || currentSettingsSection311 == null) return;
            currentSettingsSection311.Dirty = true;
            UpdateSettingsNavigation311(); RefreshSettingsAvailability311();
            settingsStatus311.Text = "Есть изменения в разделе. Нажмите «Применить раздел» или «Отменить».";
            settingsStatus311.ForeColor = StudioTheme.Muted;
        }

        private void BuildSettingsPage311()
        {
            var previous = SettingsTabPage.Controls.Cast<Control>().ToArray();
            SettingsTabPage.Controls.Clear(); SettingsTabPage.AutoScroll = true;
            legacySettingsParking311 = new Panel { Name = "LegacySettingsValues", Visible = false, Size = Size.Empty };
            legacySettingsParking311.Controls.AddRange(previous);
            foreach (Control control in new Control[] { MidiTempoPercentBox, OriginalMidiTempoButton, MidiDocumentStatusLabel,
                AutoTuneKeyboardCheckBox, KeyboardModeComboBox, AutoTimingButton, TimingAnalysisLabel })
                if (control.Parent == null) legacySettingsParking311.Controls.Add(control);
            SettingsTabPage.Controls.Add(legacySettingsParking311);

            settingsGrid311 = Grid(2, 3);
            // Dock=Fill ignores the virtual height of an oversized child in a
            // ScrollableControl. Own these bounds so Apply/Cancel/Reset remain
            // reachable when the shared transport leaves a short viewport.
            settingsGrid311.Dock = DockStyle.None;
            settingsGrid311.Anchor = AnchorStyles.Top | AnchorStyles.Left;
            settingsGrid311.Margin = Padding.Empty;
            settingsGrid311.Padding = new Padding(12);
            settingsGrid311.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 212));
            settingsGrid311.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            settingsGrid311.RowStyles.Add(new RowStyle(SizeType.Absolute, 100));
            settingsGrid311.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            settingsGrid311.RowStyles.Add(new RowStyle(SizeType.Absolute, 90));
            settingsHeader311 = new StudioBufferedPanel3163 { Name = "SettingsHeader", Dock = DockStyle.Fill, Margin = Padding.Empty };
            settingsPageTitle311 = new Label { Text = "Настройки", AutoSize = false, UseMnemonic = false };
            StudioTheme.Heading(settingsPageTitle311, true); settingsHeader311.Controls.Add(settingsPageTitle311);
            settingsSearch311 = new TextBox { Name = "SettingsSearch", Dock = DockStyle.Top, BorderStyle = BorderStyle.None,
                AccessibleName = "Поиск по настройкам", MaxLength = 120 };
            var searchSurface = new StudioSurfacePanel312 { Name = "SettingsSearchSurface",
                Height = 42, Padding = new Padding(12, 10, 12, 10), Margin = Padding.Empty };
            searchSurface.Controls.Add(settingsSearch311); settingsHeader311.Controls.Add(searchSurface);
            settingsHeader311.Controls.Add(settingsSearchClear3140); settingsSearchClear3140.Enabled = false;
            settingsSearch311.TabIndex = 0; searchSurface.TabIndex = 0; settingsSearchClear3140.TabIndex = 1;
            settingsSearchClear3140.Click += (s, e) => { settingsSearch311.Clear(); settingsSearch311.Focus(); };
            settingsSearch311.KeyDown += (s, e) =>
            {
                if (e.KeyCode == Keys.Escape && settingsSearch311.TextLength > 0)
                { settingsSearch311.Clear(); e.SuppressKeyPress = true; }
            };
            settingsSearchHint311 = new Label { Text = "Поиск по настройкам: интерфейс, клавиши, звук, обновления…",
                AutoSize = false, UseMnemonic = false };
            StudioTheme.Secondary(settingsSearchHint311, true); settingsHeader311.Controls.Add(settingsSearchHint311);
            settingsGrid311.Controls.Add(settingsHeader311, 0, 0); settingsGrid311.SetColumnSpan(settingsHeader311, 2);
            settingsNavigation311 = new StudioBufferedFlowLayoutPanel3163 { Name = "SettingsNavigation", Dock = DockStyle.Fill, FlowDirection = FlowDirection.TopDown,
                WrapContents = false, AutoScroll = true, Margin = new Padding(0, 0, 10, 0), Padding = Padding.Empty };
            settingsGrid311.Controls.Add(settingsNavigation311, 0, 1);
            var right = Grid(1, 2); right.RowStyles.Add(new RowStyle(SizeType.AutoSize)); right.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            settingsHeading311 = new Label { Name = "SettingsSectionHeading", AutoSize = true, Dock = DockStyle.Top, Font = StudioTheme.StrongFont, Margin = new Padding(8, 3, 8, 12) };
            StudioTheme.Heading(settingsHeading311);
            right.Controls.Add(settingsHeading311, 0, 0);
            settingsBody311 = new StudioBufferedPanel3163 { Name = "SettingsSectionBody", Dock = DockStyle.Fill };
            right.Controls.Add(settingsBody311, 0, 1); settingsGrid311.Controls.Add(right, 1, 1);

            BuildInterfaceSettings311(AddSettingsSection311("interface", "Интерфейс", "вид оформление масштаб шрифт плотность компактный обзор клавиши помощник", true));
            BuildExecutionSettings311(AddSettingsSection311("execution", "Исполнение и клавиши", "игра тайминг задержка горячие клавиши профиль запуск пауза продолжение стоп F2 F3 F4", true));
            var preview = AddSettingsSection311("preview", "Предпросмотр", "звук громкость наушники динамики устройство прослушать", true);
            PopulatePreviewSettings311(preview);
            AddSettingsAction311(preview, "Открыть монитор клавиш", "Ручной запуск и остановка предпрослушивания. Клавиши в игру не отправляются.", () => { tabControl1.SelectedTab = PianoOnlineTabPage; return Task.CompletedTask; });
            BuildLibrarySettings311(AddSettingsSection311("library", "Каталог и библиотека", "импорт MIDI оригинал октава резерв архив восстановление каталог", true));
            BuildUpdateSettings311(AddSettingsSection311("updates", "Обновления", "версия автоматически канал Google Drive скачать установка откат очистка старые версии резерв", true));
            BuildStorageSettings311(AddSettingsSection311("storage", DiagnosticHubCaption3174, "папка кэш память журналы ошибка проблема данные отчёт звук запись", false));
            BuildConnectionSettings311(AddSettingsSection311("connections", "Подключения", "GetSongBPM ключ API регистрация сервис темп", true));

            settingsFooter311 = new StudioBufferedPanel3163 { Name = "SettingsFooter", Dock = DockStyle.Fill, Margin = Padding.Empty };
            settingsStatus311 = new Label { Name = "SettingsSaveStatus", AutoSize = false, UseMnemonic = false,
                Text = "Изменения применяются отдельно в каждом разделе. Музыка сохраняется." };
            settingsFooter311.Controls.Add(settingsStatus311);
            settingsFooterActions311 = new StudioBufferedFlowLayoutPanel3163 { Name = "SettingsFooterActions", AutoSize = false,
                WrapContents = true, Margin = Padding.Empty };
            settingsApply311 = new StudioButton { Name = "SettingsApply", Text = "Применить раздел", AutoSize = true, MinimumSize = new Size(156, 40) };
            settingsCancel311 = new StudioButton { Name = "SettingsCancel", Text = "Отменить", AutoSize = true, MinimumSize = new Size(110, 40) };
            settingsReset311 = new StudioButton { Name = "SettingsReset", Text = "По умолчанию", AutoSize = true, MinimumSize = new Size(144, 40) };
            settingsFooterActions311.Controls.AddRange(new Control[] { settingsApply311, settingsCancel311, settingsReset311 });
            settingsFooter311.Controls.Add(settingsFooterActions311);
            StudioTheme.Primary(settingsApply311);
            settingsGrid311.Controls.Add(settingsFooter311, 0, 2); settingsGrid311.SetColumnSpan(settingsFooter311, 2);
            SettingsTabPage.Controls.Add(settingsGrid311); settingsGrid311.BringToFront();
            settingsApply311.Click += async (s, e) => await ApplySettingsSection311Async();
            settingsCancel311.Click += (s, e) => CancelSettingsSection311();
            settingsReset311.Click += (s, e) => ResetSettingsSection311();
            settingsSearch311.TextChanged += (s, e) => FilterSettings311();
            settingsGrid311.SizeChanged += (s, e) => ArrangeSettings311();
            settingsGrid311.FontChanged += (s, e) => ArrangeSettings311();
            settingsStatus311.TextChanged += (s, e) => ArrangeSettings311();
            settingsNavigation311.SizeChanged += (s, e) => ArrangeSettings311();
            settingsBody311.SizeChanged += (s, e) => ArrangeSettings311();
            SettingsTabPage.SizeChanged += (s, e) => ArrangeSettings311();
            SettingsTabPage.Scroll += (s, e) => ArrangeSettings311();
            foreach (var section in settingsSections311) ObserveSettingsChanges311(section.Content, section);
            compositionSettingsButton311.Click += async (s, e) => await OpenCompositionSettings311Async();
            tabControl1.SelectedIndexChanged += (s, e) =>
            {
                if (tabControl1.SelectedTab != SettingsTabPage) return;
                foreach (var section in settingsSections311.Where(x => !x.Dirty)) LoadSettingsDraft311(section.Id);
                RefreshSettingsAvailability311();
            };
            Load += (s, e) => { foreach (var section in settingsSections311) LoadSettingsDraft311(section.Id); ArrangeSettings311(); };
            foreach (var section in settingsSections311) LoadSettingsDraft311(section.Id);
            SelectSettingsSection311("interface");
        }

        private FlowLayoutPanel AddSettingsSection311(string id, string title, string keywords, bool editable)
        {
            var panel = new SettingsSectionPanel31710 { Name = "SettingsSection_" + id, Dock = DockStyle.Fill, FlowDirection = FlowDirection.TopDown,
                WrapContents = false, AutoScroll = true, Padding = new Padding(8, 0, 8, 10), Visible = false };
            // A newly visible section can gain a native scrollbar after the
            // surrounding body has already been measured. Use its final client
            // width so the cards do not leave a horizontal scrollbar behind.
            panel.ClientSizeChanged += (s, e) => { if (panel.Visible) QueueSettingsLayout3176(); };
            panel.VisibleChanged += (s, e) => { if (panel.Visible) QueueSettingsLayout3176(); };
            var button = new StudioNavigationButton { Name = "SettingsNav_" + id, Text = title, AccessibleName = title, Height = 50,
                Width = 196, WrapCaption = true, Margin = new Padding(0, 0, 0, 6), FlatStyle = FlatStyle.Flat, TabIndex = settingsSections311.Count };
            button.FlatAppearance.BorderSize = 0;
            var section = new SettingsSection311 { Id = id, Title = title, Keywords = keywords, Content = panel, Navigation = button, Editable = editable };
            settingsSections311.Add(section); settingsBody311.Controls.Add(panel); settingsNavigation311.Controls.Add(button);
            button.Click += (s, e) => SelectSettingsSection311(id);
            return panel;
        }

        private void BuildInterfaceSettings311(FlowLayoutPanel panel)
        {
            settingsDensity311 = SettingsChoice311("SettingsDensity", "Комфортный", "Компактный");
            settingsTextSize311 = SettingsChoice311("SettingsTextSize", "100% · обычный", "110% · крупнее", "125% · крупный");
            settingsView311 = SettingsChoice311("SettingsNotationView", "Музыкальный обзор", "Текстовые клавиши");
            settingsGuide311 = new CheckBox { Name = "SettingsShowGuide", Text = "Показывать шаги первого запуска", AutoSize = true };
            AddSettingsRow311(panel, "Плотность интерфейса", settingsDensity311, "Размер строк и расстояния между элементами.");
            AddSettingsRow311(panel, "Размер текста", settingsTextSize311, "Дополнительно к масштабу Windows. Применится после нажатия «Применить раздел».");
            AddSettingsRow311(panel, "Представление нот", settingsView311, "Смена вида сохраняет музыку и текущую позицию.");
            AddSettingsRow311(panel, "Помощник", settingsGuide311, "Подсказки по выбору композиции, окна игры и запуску.");
            AddSettingsAction311(panel, "Восстановить расположение", "Вернуть стандартную ширину плейлиста. Музыка и библиотека сохранятся.", async () =>
            { savedPlaylistPaneRatio = .38; RestoreWorkspaceSplitter(); await SaveWorkspaceLayoutAsync(); });
        }

        private void BuildExecutionSettings311(FlowLayoutPanel panel)
        {
            settingsAutoTune311 = new CheckBox { Name = "SettingsAutoTiming", Text = "Подбирать тайминги перед запуском", AutoSize = true };
            settingsKeyboardMode311 = SettingsChoice311("SettingsKeyboardMode", "Сохранить темп", StableGameInputModeCaption3161);
            settingsStartKey311 = SettingsHotkey311("SettingsStartKey"); settingsStopKey311 = SettingsHotkey311("SettingsStopKey");
            settingsPauseKey31710 = SettingsHotkey311("SettingsPauseKey31710");
            AddSettingsRow311(panel, "Автоматический тайминг", settingsAutoTune311, "Параметры выбираются по плотности партии. Игра остаётся через клавиатуру.");
            AddSettingsRow311(panel, "Темп в игре", settingsKeyboardMode311, "«Сохранить темп» сохраняет заданную скорость. " + OptionalSlowdownHelp3162 + " Приём нот игрой не измеряется.");
            AddSettingsAction311(panel, StableGameInputCaption3161, "Проверить партию с текущими настройками. Режим, автоподбор и исходные ноты сохраняются; игра не запускается.",
                () => GuardWorkbenchAsync(PrepareStableGameInput3161Async));
            panel.Controls[panel.Controls.Count - 1].Controls.OfType<Button>().Single().Name = "SettingsStableInput3161";
            AddSettingsRow311(panel, "Клавиша запуска", settingsStartKey311, "Нажмите поле и нужную клавишу. Действует в Студии и Предосмотре.");
            AddSettingsRow311(panel, "Пауза / продолжение", settingsPauseKey31710, "Повторное нажатие продолжает с текущей позиции. По умолчанию F3; при конфликте сохранённых назначений выбрана свободная клавиша. Измените её здесь при необходимости.");
            AddSettingsRow311(panel, "Клавиша остановки", settingsStopKey311, "По умолчанию F4. Завершает исполнение. Для запуска, паузы и остановки нужны разные клавиши.");
            settingsHold311 = SettingsNumber311("SettingsKeyHold", SingleKeyHoldBox.Minimum, 10000);
            settingsChord311 = SettingsNumber311("SettingsChordLead", 0, 10000);
            settingsBurst311 = SettingsNumber311("SettingsBurstSize", 1, 128);
            settingsGap311 = SettingsNumber311("SettingsBurstGap", 0, 10000);
            AddSettingsRow311(panel, "Ручной профиль · нажатие, мс", settingsHold311, "Используется при выключенном автоматическом тайминге.");
            AddSettingsRow311(panel, "Переходы в аккорде, мс", settingsChord311);
            AddSettingsRow311(panel, "Клавиш в одной группе", settingsBurst311);
            AddSettingsRow311(panel, "Между группами, мс", settingsGap311);
            AddSettingsAction311(panel, "Профили и калибровка…", "Минимальные интервалы и отдельная проверка в игре. При разрешённом замедлении интервалы профиля могут увеличиться.", () => GuardWorkbenchAsync(OpenExecutionProfilesAsync));
            AddSettingsAction311(panel, "Что изменится для клавиатуры…", "Переносы нот, объединения, конфликты и темп текущей подготовленной партии.", ShowKeyboardAdaptation311Async);
            AddSettingsAction311(panel, "Параметры текущей композиции…", "Темп MIDI и интервалы текстовых нот относятся к открытой партии.", OpenCompositionSettings311Async);
            studioSetupLabel = new Label { Name = "StudioSetupLabel", AutoSize = true };
            UpdateShortcutHelp(); AddSettingsRow311(panel, "Как сыграть", studioSetupLabel);
        }

        private void BuildLibrarySettings311(FlowLayoutPanel panel)
        {
            settingsAutoOctave311 = new CheckBox { Name = "SettingsImportAutoOctave", Text = "Подбирать октаву автоматически", AutoSize = true };
            settingsOctave311 = SettingsNumber311("SettingsImportOctave", MidiOctaveOffsetBox.Minimum, MidiOctaveOffsetBox.Maximum);
            AddSettingsRow311(panel, "Следующий импорт MIDI", settingsAutoOctave311, "Настройка импорта. Уже открытая композиция не преобразуется заново.");
            AddSettingsRow311(panel, "Ручной сдвиг октавы", settingsOctave311, "Используется при выключенном автоматическом подборе.");
            settingsAutoOctave311.CheckedChanged += (s, e) => settingsOctave311.Enabled = !settingsAutoOctave311.Checked;
            AddSettingsRow311(panel, "Папка библиотеки", SettingsPath311(WorkspaceStorage.Current.Playlist), "Оригиналы новых MIDI сохраняются отдельно и доступны для экспорта.");
            AddSettingsAction311(panel, "Резервная копия библиотеки…", "Музыка, параметры, подборки, оформление и доступные оригиналы MIDI.", () => ExportLibraryBundleAsync(true));
            AddSettingsAction311(panel, "Импортировать библиотеку…", "Проверка архива и перенос с сохранением существующих ручных правок.", ImportLibraryBundleAsync);
            AddSettingsAction311(panel, "Продолжить работу…", "Последняя композиция, позиция, история и восстановление. Без автоматической игры.", ShowContinueWork311Async);
        }

        private void BuildUpdateSettings311(FlowLayoutPanel panel)
        {
            settingsUpdateMode311 = SettingsChoice311("SettingsUpdateMode", "Автоматически", "Только уведомлять", "Не проверять");
            AddSettingsRow311(panel, "Режим обновлений", settingsUpdateMode311, "Подготовленный выпуск устанавливается при следующем запуске. Музыка и настройки сохраняются.");
            settingsUpdateStatus311 = new Label { Name = "SettingsUpdateStatus", AutoSize = true };
            AddSettingsRow311(panel, "Версия и состояние", settingsUpdateStatus311);
            AddSettingsRow311(panel, "Старые версии", new Label { Name = "SettingsOldVersions3163", AutoSize = true,
                Text = "Старые версии очищаются автоматически после успешного обновления. Одна копия сохраняется для отката; музыка и настройки остаются." });
            AddSettingsAction311(panel, "Открыть обновления…", "Версии, проверка, загрузка, описание изменений и перезапуск. Дополнительно доступны ручной ZIP и откат.", OpenUpdateManagerAsync);
        }

        private void BuildStorageSettings311(FlowLayoutPanel panel)
        {
            AddSettingsRow311(panel, "Папка данных", SettingsPath311(WorkspaceStorage.Current.CommonProfile),
                "Записи, результаты анализа, журналы и экспорты хранятся рядом с программой.");
            AddSettingsAction311(panel, DiagnosticHubCaption3174 + "…", "Сохранить полный отчёт, открыть папку данных, очистить кэш или проверить звук — в одном окне.", OpenDiagnosticsAsync);
        }

        private void BuildConnectionSettings311(FlowLayoutPanel panel)
        {
            settingsApiKey311 = new TextBox { Name = "SettingsBpmApiKey", UseSystemPasswordChar = true, MaxLength = 512 };
            AddSettingsRow311(panel, "GetSongBPM · API-ключ", settingsApiKey311, "Необязательный поиск BPM для ручной нотации. MIDI уже содержит точный темп. Ключ не нужен для игры и каталогов.");
            AddSettingsAction311(panel, "Проверить подключение", "Сначала примените изменённый ключ. Проверяется только сохранённое подключение.", () => { CheckApiKeyButton_Click(CheckApiKeyButton, EventArgs.Empty); return Task.CompletedTask; });
            AddSettingsAction311(panel, "Открыть GetSongBPM", "Получить ключ на сайте сервиса.", () => { OpenGetSongBpmSiteButton_Click(OpenGetSongBpmSiteButton, EventArgs.Empty); return Task.CompletedTask; });
            AddSettingsRow311(panel, "Состояние подключения", ApiKeyStatusLabel);
            AddSettingsRow311(panel, "Адрес для регистрации", WebsiteUrlBox, "При необходимости скопируйте этот адрес в форме сервиса.");
            WebsiteUrlBox.ReadOnly = true;
            AddSettingsRow311(panel, "Страница со ссылкой", BacklinkUrlBox);
            BacklinkUrlBox.ReadOnly = true;
        }

        private static ComboBox SettingsChoice311(string name, params string[] items)
        { var control = new StudioComboBox { Name = name, AccessibleName = name }; control.Items.AddRange(items); control.SelectedIndex = 0; return control; }
        private static NumericUpDown SettingsNumber311(string name, decimal minimum, decimal maximum)
        { return new NumericUpDown { Name = name, Minimum = minimum, Maximum = maximum, Width = 140, ThousandsSeparator = true }; }
        private static TextBox SettingsPath311(string path)
        { return new TextBox { Text = path, ReadOnly = true, TabStop = true }; }

        private TextBox SettingsHotkey311(string name)
        {
            var control = new TextBox { Name = name, ReadOnly = true };
            control.KeyDown += (s, e) =>
            {
                if (e.KeyCode == Keys.Tab) return;
                e.SuppressKeyPress = true;
                if (e.Modifiers == Keys.None && IsValidHotkey(e.KeyCode))
                { control.Text = e.KeyCode.ToString(); MarkSettingsChanged311(); }
            };
            return control;
        }

        private static void AddSettingsRow311(FlowLayoutPanel panel, string label, Control input, string help = null)
        {
            panel.Controls.Add(new SettingsRow312(label, input, help));
        }

        private void AddSettingsAction311(FlowLayoutPanel panel, string title, string description, Func<Task> action,
            bool requiresAppliedSettings = true, bool allowReentry = false)
        {
            // These descriptive actions deliberately wrap. SettingsRow312 asks
            // for their height at the actual available width before arranging.
            var button = new StudioButton { Text = title, WrapCaption = true, AutoSize = true,
                MinimumSize = new Size(150, 40), Name = "SettingsAction_" + panel.Controls.Count };
            bool running = false;
            button.Click += async (s, e) =>
            {
                if (settingsSaving311 || (!allowReentry && running) || isClosing || IsDisposed) return;
                var owner = settingsSections311.FirstOrDefault(section => ReferenceEquals(section.Content, panel));
                if (requiresAppliedSettings && owner != null && owner.Dirty)
                { SetSettingsStatus311("Сначала примените или отмените изменения этого раздела.", false); return; }
                if (!allowReentry) { running = true; button.Enabled = false; }
                try
                {
                    await action();
                    // A background export or check may complete after navigation or a new edit.
                    // Refresh only the clean section that launched it, never another draft.
                    if (requiresAppliedSettings && !IsDisposed && !isClosing && owner != null && !owner.Dirty)
                        LoadSettingsDraft311(owner.Id);
                }
                catch (OperationCanceledException) { SetSettingsStatus311("Действие отменено.", false); }
                catch (Exception error) { SetSettingsStatus311("Не удалось выполнить действие: " + error.Message, true); }
                finally
                {
                    if (!allowReentry)
                    { running = false; if (!button.IsDisposed && !isClosing) button.Enabled = true; }
                }
            };
            AddSettingsRow311(panel, title, button, description);
        }

        private void ObserveSettingsChanges311(Control control, SettingsSection311 section)
        {
            EventHandler changed = (s, e) =>
            {
                if (settingsLoading311) return;
                section.Dirty = true; UpdateSettingsNavigation311(); RefreshSettingsAvailability311();
                SetSettingsStatus311("Есть изменения в разделе «" + section.Title + "». Примените или отмените их.", false);
            };
            if (control is ComboBox) ((ComboBox)control).SelectedIndexChanged += changed;
            else if (control is NumericUpDown) ((NumericUpDown)control).ValueChanged += changed;
            else if (control is CheckBox) ((CheckBox)control).CheckedChanged += changed;
            else if (control is TextBox && !((TextBox)control).ReadOnly) control.TextChanged += changed;
            foreach (Control child in control.Controls) ObserveSettingsChanges311(child, section);
        }

        private void SelectSettingsSection311(string id)
        {
            var section = settingsSections311.FirstOrDefault(x => x.Id == id);
            if (section == null || settingsSaving311) return;
            currentSettingsSection311 = section;
            foreach (var other in settingsSections311) other.Content.Visible = other == section;
            section.Content.BringToFront(); settingsHeading311.Text = section.Title;
            ((SettingsSectionPanel31710)section.Content).ConstrainViewportWidths31710();
            UpdateSettingsNavigation311(); ArrangeSettings311(); RefreshSettingsAvailability311();
            SetSettingsStatus311(section.Dirty ? "Есть изменения в этом разделе." : section.Editable
                ? "Раздел «" + section.Title + "». Изменения сохраняются кнопкой «Применить раздел»."
                : "Действия открывают отдельное окно с подробностями и подтверждением выбранной операции.", false);
        }

        private void OpenSettingsSection311(string id)
        {
            tabControl1.SelectedTab = SettingsTabPage;
            settingsSearch311.Clear(); SelectSettingsSection311(id);
        }

        private void UpdateSettingsNavigation311()
        {
            foreach (var section in settingsSections311)
            {
                section.Navigation.Selected = section == currentSettingsSection311;
                section.Navigation.Text = section.Title + (section.Dirty ? " •" : "");
            }
        }

        private void FilterSettings311()
        {
            string[] terms = QuickActionSearch3140.Normalize(settingsSearch311.Text).Split(new[] { ' ' }, StringSplitOptions.RemoveEmptyEntries);
            settingsSearchClear3140.Enabled = settingsSearch311.TextLength > 0;
            int matches = 0;
            SettingsSection311 first = null;
            foreach (var section in settingsSections311)
            {
                string heading = QuickActionSearch3140.Normalize(section.Title + " " + section.Keywords);
                string all = heading + " " + QuickActionSearch3140.Normalize(string.Join(" ", section.Content.Controls.Cast<Control>().Select(c => c.Tag as string)));
                bool match = terms.All(term => all.Contains(term)); section.Navigation.Visible = match;
                if (match) matches++;
                if (match && first == null) first = section;
                // A section keyword can supply one term while a row supplies another
                // (for example, "интерфейс текст"). If the terms span several rows,
                // show the section together instead of leaving a matching page empty.
                var matchingRows = section.Content.Controls.Cast<Control>().Where(row =>
                    terms.All(term => heading.Contains(term) || QuickActionSearch3140.Normalize(row.Tag as string).Contains(term))).ToArray();
                foreach (Control row in section.Content.Controls)
                    row.Visible = match && (matchingRows.Length == 0 || matchingRows.Contains(row));
            }
            if (first == null)
            {
                foreach (var section in settingsSections311) section.Content.Visible = false;
                settingsHeading311.Text = "Настройка не найдена"; SetSettingsStatus311("Попробуйте «текст», «клавиши», «звук» или «обновления».", false);
            }
            else SelectSettingsSection311(currentSettingsSection311 != null && currentSettingsSection311.Navigation.Visible ? currentSettingsSection311.Id : first.Id);
            settingsSearchHint311.Text = terms.Length == 0 ? "Поиск по настройкам: интерфейс, клавиши, звук, обновления…"
                : matches == 0 ? "Совпадений нет. Нажмите «Очистить» или Esc, чтобы вернуть все настройки."
                : "Найдено разделов: " + matches + "  ·  Esc — очистить поиск. Изменения в разделах сохраняются.";
            ArrangeSettings311(); RefreshSettingsAvailability311();
        }

        private void QueueSettingsLayout3176()
        {
            if (settingsLayoutQueued3176 || isClosing || IsDisposed || !IsHandleCreated) return;
            settingsLayoutQueued3176 = true;
            BeginInvoke((MethodInvoker)(() =>
            {
                settingsLayoutQueued3176 = false;
                if (!isClosing && !IsDisposed) ArrangeSettings311();
            }));
        }

        private void ArrangeSettings311()
        {
            if (settingsLayoutBusy311 || settingsGrid311 == null) return;
            settingsLayoutBusy311 = true;
            try
            {
                float scale = StudioTheme.DpiScale(this);
                int inset = (int)Math.Round(12 * scale), gap = (int)Math.Round(8 * scale);
                settingsGrid311.Padding = new Padding(inset);
                int pageWidth = Math.Max(1, SettingsTabPage.ClientSize.Width - SettingsTabPage.Padding.Horizontal);
                settingsGrid311.Width = pageWidth;
                int width = Math.Max(1, pageWidth - settingsGrid311.Padding.Horizontal);
                settingsGrid311.ColumnStyles[0].Width = Math.Min((int)Math.Ceiling(212 * scale),
                    Math.Max((int)Math.Ceiling(150 * scale), width / 3));
                // The page, not an AutoSize table, owns the search/status widths.
                // Long Russian captions wrap inside that width at every text scale.
                int titleHeight = SettingsTextHeight312(settingsPageTitle311, width);
                settingsPageTitle311.Bounds = new Rectangle(0, 0, width, titleHeight);
                settingsSearch311.BorderStyle = BorderStyle.None;
                settingsSearch311.Parent.Padding = new Padding(inset, gap, inset, gap);
                Size clearSize = settingsSearchClear3140.GetPreferredSize(Size.Empty);
                int clearWidth = Math.Min(width / 3, clearSize.Width);
                int searchHeight = Math.Max(settingsSearch311.PreferredSize.Height + gap * 2, clearSize.Height);
                settingsSearch311.Parent.Bounds = new Rectangle(0, titleHeight + gap, Math.Max(1, width - clearWidth - gap), searchHeight);
                settingsSearchClear3140.Bounds = new Rectangle(Math.Max(0, width - clearWidth), titleHeight + gap, clearWidth, searchHeight);
                int hintHeight = SettingsTextHeight312(settingsSearchHint311, width);
                settingsSearchHint311.Bounds = new Rectangle(0, settingsSearch311.Parent.Bottom + gap / 2, width, hintHeight);
                int headerHeight = settingsSearchHint311.Bottom + gap * 2;
                settingsGrid311.RowStyles[0].Height = headerHeight;
                int statusHeight = SettingsTextHeight312(settingsStatus311, width);
                settingsStatus311.Bounds = new Rectangle(0, gap, width, statusHeight);
                settingsFooterActions311.Width = width;
                int actionsHeight = settingsFooterActions311.GetPreferredSize(new Size(width, 0)).Height;
                settingsFooterActions311.Bounds = new Rectangle(0, settingsStatus311.Bottom + gap, width, actionsHeight);
                int footerHeight = settingsFooterActions311.Bottom;
                settingsGrid311.RowStyles[2].Height = footerHeight;
                int minimumHeight = headerHeight + footerHeight + settingsGrid311.Padding.Vertical
                    + (int)Math.Ceiling(180 * scale);
                settingsGrid311.MinimumSize = new Size(0, minimumHeight);
                int pageHeight = Math.Max(1, SettingsTabPage.ClientSize.Height - SettingsTabPage.Padding.Vertical);
                SettingsTabPage.AutoScrollMinSize = minimumHeight > pageHeight
                    ? new Size(0, minimumHeight + SettingsTabPage.Padding.Vertical) : Size.Empty;
                settingsGrid311.Bounds = new Rectangle(SettingsTabPage.Padding.Left,
                    SettingsTabPage.Padding.Top + SettingsTabPage.AutoScrollPosition.Y,
                    Math.Max(1, SettingsTabPage.ClientSize.Width - SettingsTabPage.Padding.Horizontal), Math.Max(pageHeight, minimumHeight));
                if (settingsGrid311.Width != pageWidth) QueueSettingsLayout3176();
                settingsHeading311.MaximumSize = new Size(Math.Max(1, settingsBody311.ClientSize.Width - settingsHeading311.Margin.Horizontal), 0);
                foreach (var section in settingsSections311)
                {
                    section.Navigation.Width = Math.Max(1, settingsNavigation311.ClientSize.Width - SystemInformation.VerticalScrollBarWidth - 4);
                    section.Navigation.Height = Math.Max((int)Math.Ceiling(50 * scale),
                        section.Navigation.GetPreferredSize(new Size(section.Navigation.Width, 0)).Height);
                    // The section owns card widths after native docking and
                    // scrollbar changes, including while it becomes visible.
                    section.Content.PerformLayout();
                }
            }
            finally { settingsLayoutBusy311 = false; }
        }

        private static int SettingsTextHeight312(Label label, int width)
        {
            return TextRenderer.MeasureText(label.Text ?? "", label.Font,
                new Size(Math.Max(1, width), int.MaxValue), TextFormatFlags.WordBreak | TextFormatFlags.NoPrefix).Height;
        }

        private void LoadSettingsDraft311(string id)
        {
            RunSettingsRefresh311(() =>
            {
                switch (id)
                {
                    case "interface":
                        settingsDensity311.SelectedIndex = StudioTheme.Compact ? 1 : 0;
                        settingsTextSize311.SelectedIndex = StudioTheme.TextScalePercent == 125 ? 2 : StudioTheme.TextScalePercent == 110 ? 1 : 0;
                        settingsView311.SelectedIndex = studioLayoutPreference.MusicalOverview ? 0 : 1;
                        settingsGuide311.Checked = !studioLayoutPreference.GuideDismissed && !studioLayoutPreference.FirstPlaybackCompleted;
                        break;
                    case "execution":
                        settingsAutoTune311.Checked = AutoTuneKeyboardCheckBox.Checked;
                        settingsKeyboardMode311.SelectedIndex = Math.Max(0, KeyboardModeComboBox.SelectedIndex);
                        settingsStartKey311.Text = startKey.ToString(); settingsStopKey311.Text = stopKey.ToString();
                        settingsPauseKey31710.Text = pauseKey.ToString();
                        SetNumber311(settingsHold311, manualHoldMs); SetNumber311(settingsChord311, manualModifierLeadMs);
                        SetNumber311(settingsBurst311, manualBurstSize); SetNumber311(settingsGap311, manualBurstGapMs); break;
                    case "preview": RefreshPreviewSettings311(); break;
                    case "library": settingsAutoOctave311.Checked = AutoMidiOctaveCheckBox.Checked; settingsOctave311.Value = MidiOctaveOffsetBox.Value; break;
                    case "updates": settingsUpdateMode311.SelectedIndex = automaticUpdates == null ? 0 : (int)automaticUpdates.Settings.Mode; break;
                    case "connections": settingsApiKey311.Text = GetSongBpmApiKeyBox.Text; break;
                }
            });
            RefreshSettingsAvailability311();
        }

        private static void SetNumber311(NumericUpDown control, int value)
        { control.Value = Math.Max(control.Minimum, Math.Min(control.Maximum, value)); }

        private void RefreshSettingsAvailability311()
        {
            if (settingsApply311 == null || currentSettingsSection311 == null) return;
            bool busy = IsDocumentBusy() || editorPreparationPending;
            settingsApply311.Enabled = currentSettingsSection311.Navigation.Visible && currentSettingsSection311.Editable && currentSettingsSection311.Dirty && !settingsSaving311 && !busy;
            settingsCancel311.Enabled = currentSettingsSection311.Navigation.Visible && currentSettingsSection311.Dirty && !settingsSaving311;
            settingsReset311.Enabled = currentSettingsSection311.Navigation.Visible && !settingsSaving311 && new[] { "interface", "execution", "library" }.Contains(currentSettingsSection311.Id);
            if (settingsUpdateStatus311 != null)
                settingsUpdateStatus311.Text = "Установлена: " + GetType().Assembly.GetName().Version + "\n" +
                    (automaticUpdates == null ? "Инициализация обновлений…" : automaticUpdates.Status);
        }

        private void SetSettingsStatus311(string message, bool error)
        {
            if (settingsStatus311 == null || settingsStatus311.IsDisposed) return;
            settingsStatus311.Text = message; settingsStatus311.ForeColor = error ? StudioTheme.Error : StudioTheme.Muted;
        }

        private void CancelSettingsSection311()
        {
            var section = currentSettingsSection311;
            if (section == null || settingsSaving311) return;
            if (section.Id == "preview") foreach (var transaction in previewTransactions311) transaction.Item2?.Invoke();
            LoadSettingsDraft311(section.Id); section.Dirty = false; UpdateSettingsNavigation311(); RefreshSettingsAvailability311();
            SetSettingsStatus311("Несохранённые изменения раздела отменены.", false);
        }

        private void ResetSettingsSection311()
        {
            if (currentSettingsSection311 == null || settingsSaving311) return;
            RunSettingsRefresh311(() =>
            {
                switch (currentSettingsSection311.Id)
                {
                    case "interface": settingsDensity311.SelectedIndex = 0; settingsTextSize311.SelectedIndex = 0; settingsView311.SelectedIndex = 0; settingsGuide311.Checked = true; break;
                    case "execution":
                        settingsAutoTune311.Checked = true; settingsKeyboardMode311.SelectedIndex = 0;
                        settingsStartKey311.Text = "F2"; settingsPauseKey31710.Text = "F3"; settingsStopKey311.Text = "F4";
                        SetNumber311(settingsHold311, 25); SetNumber311(settingsChord311, 8); SetNumber311(settingsBurst311, 5); SetNumber311(settingsGap311, 15); break;
                    case "library": settingsAutoOctave311.Checked = true; settingsOctave311.Value = 0; break;
                }
            });
            MarkSettingsChanged311(); SetSettingsStatus311("Значения по умолчанию подготовлены. Нажмите «Применить раздел», чтобы сохранить.", false);
        }

        private async Task ApplySettingsSection311Async()
        {
            var section = currentSettingsSection311;
            if (section == null || settingsSaving311 || !section.Dirty) return;
            if (IsDocumentBusy() || editorPreparationPending)
            { SetSettingsStatus311("Примените настройки после остановки исполнения и завершения подготовки.", false); return; }
            settingsSaving311 = true;
            settingsBody311.Enabled = settingsNavigation311.Enabled = settingsSearch311.Enabled = false;
            RefreshSettingsAvailability311();
            string warning = null;
            try
            {
                switch (section.Id)
                {
                    case "interface": await ApplyInterfaceSettings311Async(); break;
                    case "execution": warning = ApplyExecutionSettings311(); break;
                    case "preview":
                        foreach (var transaction in previewTransactions311) transaction.Item3?.Invoke();
                        foreach (var transaction in previewTransactions311) transaction.Item1?.Invoke();
                        break;
                    case "library":
                        warning = PersistSettingsValues311(new Dictionary<string, object> { { "AutoMidiOctave", settingsAutoOctave311.Checked }, { "MidiOctaveOffset", (int)settingsOctave311.Value } });
                        AutoMidiOctaveCheckBox.Checked = settingsAutoOctave311.Checked; MidiOctaveOffsetBox.Value = settingsOctave311.Value; break;
                    case "updates":
                        if (automaticUpdates == null) throw new InvalidOperationException("Обновления ещё инициализируются.");
                        var next = automaticUpdates.Settings.Clone(); next.Mode = (AutomaticUpdateMode)Math.Max(0, settingsUpdateMode311.SelectedIndex);
                        automaticUpdates.Configure(next); break;
                    case "connections":
                        warning = PersistSettingsValues311(new Dictionary<string, object> { { "GetSongBpmApiKey", settingsApiKey311.Text.Trim() } });
                        GetSongBpmApiKeyBox.Text = settingsApiKey311.Text.Trim(); break;
                }
                section.Dirty = false; LoadSettingsDraft311(section.Id); UpdateSettingsNavigation311();
                SetSettingsStatus311(string.IsNullOrEmpty(warning) ? "Раздел «" + section.Title + "» сохранён." : warning, !string.IsNullOrEmpty(warning));
            }
            catch (Exception error) { SetSettingsStatus311("Не удалось применить раздел: " + error.Message + " Изменения оставлены в форме для повторной попытки.", true); }
            finally
            {
                settingsSaving311 = false;
                if (!IsDisposed)
                {
                    settingsBody311.Enabled = settingsNavigation311.Enabled = settingsSearch311.Enabled = true;
                    RefreshSettingsAvailability311();
                }
            }
        }

        private string ApplyExecutionSettings311()
        {
            Keys start, stop, pause;
            if (!Enum.TryParse(settingsStartKey311.Text, out start) || !Enum.TryParse(settingsStopKey311.Text, out stop)
                || !Enum.TryParse(settingsPauseKey31710.Text, out pause)
                || !IsValidHotkey(start) || !IsValidHotkey(stop) || !IsValidHotkey(pause)
                || start == stop || start == pause || stop == pause)
                throw new InvalidOperationException("Выберите три разные клавиши запуска, паузы и остановки.");
            string warning = PersistSettingsValues311(new Dictionary<string, object> {
                { "StartHotkey", start.ToString() }, { "StopHotkey", stop.ToString() },
                { "PauseHotkey", pause.ToString() }, { "PauseHotkeyMigrationVersion31710", 1 },
                { "SingleKeyHoldMs", (int)settingsHold311.Value }, { "ChordInternalDelayMs", (int)settingsChord311.Value },
                { "MaxNotesPerBurst", (int)settingsBurst311.Value }, { "BurstGapMs", (int)settingsGap311.Value },
                { "AutoTuneKeyboard", settingsAutoTune311.Checked }, { "KeyboardMode", settingsKeyboardMode311.SelectedIndex == 1 ? "ReliableInput" : "PreserveTempo" },
                { "TempoChangesExplicitlyAllowed", settingsKeyboardMode311.SelectedIndex == 1 } });
            startKey = start; stopKey = stop; pauseKey = pause;
            manualHoldMs = (int)settingsHold311.Value; manualModifierLeadMs = (int)settingsChord311.Value;
            manualBurstSize = (int)settingsBurst311.Value; manualBurstGapMs = (int)settingsGap311.Value;
            explicitTempoChangesSelected3162 = settingsKeyboardMode311.SelectedIndex == 1;
            AutoTuneKeyboardCheckBox.Checked = settingsAutoTune311.Checked;
            KeyboardModeComboBox.SelectedIndex = settingsKeyboardMode311.SelectedIndex;
            if (!AutoTuneKeyboardCheckBox.Checked) ApplyManualKeyboardProfile();
            RefreshDeviceTimingFields(); UpdateHotkeyCaptions(); RefreshOutputSummary();
            return warning;
        }

        private static string PersistSettingsValues311(Dictionary<string, object> changes)
        {
            var settings = Properties.Settings.Default;
            var before = changes.Keys.ToDictionary(key => key, key => settings[key]);
            try
            {
                foreach (var change in changes) settings[change.Key] = change.Value;
                settings.Save(); return null;
            }
            catch (Properties.StableSettingsWriteException error) { return error.Message; }
            catch
            {
                foreach (var old in before) settings[old.Key] = old.Value;
                throw;
            }
        }

        private async Task ApplyInterfaceSettings311Async()
        {
            var next = new StudioLayoutPreference { Compact = settingsDensity311.SelectedIndex == 1,
                TextScalePercent = settingsTextSize311.SelectedIndex == 2 ? 125 : settingsTextSize311.SelectedIndex == 1 ? 110 : 100,
                MusicalOverview = settingsView311.SelectedIndex == 0, GuideDismissed = !settingsGuide311.Checked,
                FirstPlaybackCompleted = settingsGuide311.Checked ? false : studioLayoutPreference.FirstPlaybackCompleted };
            string path = StudioLayoutPreferencePath, json = new JavaScriptSerializer().Serialize(next);
            Task previous = layoutPreferenceWrite;
            layoutPreferenceWrite = Task.Run(async () =>
            {
                try { await previous.ConfigureAwait(false); } catch { }
                Directory.CreateDirectory(Path.GetDirectoryName(path));
                string temporary = path + "." + Guid.NewGuid().ToString("N") + ".tmp";
                try { File.WriteAllText(temporary, json); if (File.Exists(path)) File.Replace(temporary, path, null); else File.Move(temporary, path); }
                finally { if (File.Exists(temporary)) File.Delete(temporary); }
            });
            await layoutPreferenceWrite;
            studioLayoutPreference = next; StudioTheme.Compact = next.Compact; StudioTheme.SetTextScale(next.TextScalePercent);
            StudioTheme.Apply(this); StudioTheme.Primary(PlayButton); StudioTheme.Primary(PianoOnlineStartButton); StudioTheme.Primary(VPImportMidiButton);
            StudioTheme.Stop(StopButton); StudioTheme.Stop(PianoOnlineStopButton);
            if (studioNavigationPanel != null) studioNavigationPanel.BackColor = StudioTheme.Background;
            ApplyStudioDensity39(); RefreshStudioOverview39(); ArrangeSettings311();
        }

        private async Task OpenCompositionSettings311Async()
        {
            if (IsDocumentBusy() || !await FlushEditorAsync()) return;
            bool midi = Autoplayer.CaptureDocumentSummary().IsTimedSong;
            bool openTracks3130 = false, openPauses3130 = false;
            var controls = new Control[] { MidiTempoPercentBox, OriginalMidiTempoButton, MidiDocumentStatusLabel,
                NormalDelayBox, FastDelayBox, LowerTempoButton, RaiseTempoButton, ApplyTempoToCustomizationCheckBox,
                AutoTimingButton, TimingAnalysisLabel, BpmLookupTitleBox, BpmLookupArtistBox, FindBpmButton, BpmLookupStatusLabel };
            var parents = controls.ToDictionary(c => c, c => c.Parent ?? legacySettingsParking311);
            var placements = controls.Select(c => new
            {
                Control = c, Parent = parents[c], c.Dock, c.Anchor, c.Margin, c.Bounds, c.AutoSize, c.MinimumSize, c.MaximumSize,
                Index = c.Parent == null ? -1 : c.Parent.Controls.GetChildIndex(c),
                Cell = c.Parent is TableLayoutPanel ? ((TableLayoutPanel)c.Parent).GetCellPosition(c) : new TableLayoutPanelCellPosition(-1, -1),
                ColumnSpan = c.Parent is TableLayoutPanel ? ((TableLayoutPanel)c.Parent).GetColumnSpan(c) : 1,
                RowSpan = c.Parent is TableLayoutPanel ? ((TableLayoutPanel)c.Parent).GetRowSpan(c) : 1
            }).ToArray();
            using (var form = new DarkUI.Forms.DarkForm { Name = "CompositionSettings3130", Text = "Параметры текущей композиции", StartPosition = FormStartPosition.CenterParent,
                ClientSize = new Size(680, 650), MinimumSize = new Size(520, 420), AutoScaleMode = AutoScaleMode.Dpi })
            {
                var panel = new FlowLayoutPanel { Dock = DockStyle.Fill, AutoScroll = true, FlowDirection = FlowDirection.TopDown, WrapContents = false, Padding = new Padding(18) };
                var close = new StudioButton { Text = "Закрыть", Dock = DockStyle.Bottom, Height = 44, DialogResult = DialogResult.OK };
                try
                {
                    AddSettingsRow311(panel, "Текущая композиция", new Label { Text = lastLoadedSongTitle ?? "Композиция не выбрана", AutoSize = true }, "Параметры этой партии изменяются сразу. Общие настройки программы находятся отдельно.");
                    var context = new Label { Name = "CompositionContext3130", AutoSize = true,
                        Text = midi ? "MIDI · исходный ритм и длительности сохранены" : "Текстовые ноты · темп задают интервалы и паузы" };
                    AddSettingsRow311(panel, "Настройки этой партии", context, midi
                        ? "Сначала показаны параметры MIDI. Дорожки, диапазон и фрагмент доступны по кнопке ниже."
                        : "Сначала показаны параметры ручной нотации. Скрытые дополнительные поля сохраняют свои значения.");
                    Action addMidi = () =>
                    {
                        AddSettingsRow311(panel, "Темп MIDI, %", MidiTempoPercentBox);
                        AddSettingsRow311(panel, "Вернуть исходный темп", OriginalMidiTempoButton);
                        AddSettingsRow311(panel, "Состояние MIDI", MidiDocumentStatusLabel);
                    };
                    Action addManual = () =>
                    {
                        AddSettingsRow311(panel, "Обычный интервал, мс", NormalDelayBox);
                        AddSettingsRow311(panel, "Быстрый интервал, мс", FastDelayBox);
                        AddSettingsRow311(panel, "Изменить темп", LowerTempoButton);
                        AddSettingsRow311(panel, "Изменить темп", RaiseTempoButton);
                        AddSettingsRow311(panel, "Паузы при изменении темпа", ApplyTempoToCustomizationCheckBox);
                        var pauses = new StudioButton { Name = "CompositionPauses3130", Text = "Настроить паузы…", Height = 36 };
                        pauses.Click += (s, e) => { openPauses3130 = true; form.Close(); };
                        AddSettingsRow311(panel, "Символы и длительности пауз", pauses,
                            "Откроет раздел «Ноты и паузы». Значения текущей партии сохраняются.");
                    };
                    if (midi)
                    {
                        addMidi();
                        var tracks = new StudioButton { Name = "CompositionTracks3130", Text = "Дорожки и фрагмент…", Height = 36 };
                        tracks.Click += (s, e) => { openTracks3130 = true; form.Close(); };
                        AddSettingsRow311(panel, "Выбранные дорожки и диапазон", tracks,
                            "Откроет рабочее окно партии после закрытия этих настроек. Звук и игра не запускаются.");
                    }
                    else addManual();
                    AddSettingsRow311(panel, "Подготовка к игре", CreateStableGameInputButton3161("CompositionStableInput3161"),
                        "Проверит текущие настройки и рассчитает отправку этой партии. Режим и автоподбор сохраняются. Композиция не запускается.");
                    AddSettingsRow311(panel, "Результат подготовки", TimingAnalysisLabel);
                    var advancedToggle = new LinkLabel { Name = "CompositionAdvancedToggle3130", Text = "Дополнительно ▸",
                        AutoSize = false, Height = 38, TextAlign = ContentAlignment.MiddleLeft, Margin = new Padding(0, 10, 0, 4),
                        AccessibleName = "Дополнительные параметры композиции", AccessibleDescription = "Свёрнуто" };
                    panel.Controls.Add(advancedToggle);
                    int advancedStart = panel.Controls.Count;
                    AddSettingsRow311(panel, "Подготовка клавиатуры", AutoTimingButton);
                    if (midi) addManual(); else addMidi();
                    AddSettingsRow311(panel, "Поиск BPM · название", BpmLookupTitleBox);
                    AddSettingsRow311(panel, "Исполнитель", BpmLookupArtistBox);
                    AddSettingsRow311(panel, "Поиск темпа", FindBpmButton, "Для ручной нотации. MIDI уже содержит исходный темп.");
                    AddSettingsRow311(panel, "Результат поиска", BpmLookupStatusLabel);
                    Control[] advancedRows = panel.Controls.Cast<Control>().Skip(advancedStart).ToArray();
                    foreach (Control row in advancedRows) row.Visible = false;
                    bool advanced = false;
                    Action layout = () =>
                    {
                        int width = Math.Max(1, panel.ClientSize.Width - panel.Padding.Horizontal - SystemInformation.VerticalScrollBarWidth - 6);
                        foreach (Control row in panel.Controls)
                        { row.MaximumSize = new Size(width, 0); row.Width = width; row.PerformLayout(); }
                        advancedToggle.Height = Math.Max(36, advancedToggle.Font.Height + 14);
                    };
                    advancedToggle.LinkClicked += (s, e) =>
                    {
                        advanced = !advanced;
                        panel.SuspendLayout();
                        try
                        {
                            foreach (Control row in advancedRows) row.Visible = advanced;
                            advancedToggle.Text = advanced ? "Дополнительно ▾" : "Дополнительно ▸";
                            advancedToggle.AccessibleDescription = advanced ? "Развёрнуто" : "Свёрнуто";
                        }
                        finally { panel.ResumeLayout(true); }
                        layout();
                    };
                    panel.Resize += (s, e) => layout(); form.Shown += (s, e) => layout();
                    form.Controls.Add(panel); form.Controls.Add(close); form.CancelButton = close;
                    StudioTheme.Apply(form);
                    form.ShowDialog(this);
                }
                finally
                {
                    foreach (var saved in placements)
                    {
                        var control = saved.Control; var parent = saved.Parent;
                        parent.SuspendLayout();
                        try
                        {
                            parent.Controls.Add(control);
                            var table = parent as TableLayoutPanel;
                            if (table != null)
                            {
                                table.SetCellPosition(control, saved.Cell);
                                table.SetColumnSpan(control, saved.ColumnSpan); table.SetRowSpan(control, saved.RowSpan);
                            }
                            control.MaximumSize = saved.MaximumSize; control.MinimumSize = saved.MinimumSize;
                            control.AutoSize = saved.AutoSize; control.Margin = saved.Margin;
                            control.Anchor = saved.Anchor; control.Dock = saved.Dock; control.Bounds = saved.Bounds;
                        }
                        finally { parent.ResumeLayout(true); }
                    }
                    foreach (var group in placements.GroupBy(saved => saved.Parent))
                    {
                        group.Key.SuspendLayout();
                        try
                        {
                            foreach (var saved in group.Where(saved => saved.Index >= 0).OrderBy(saved => saved.Index))
                                group.Key.Controls.SetChildIndex(saved.Control, Math.Min(saved.Index, group.Key.Controls.Count - 1));
                        }
                        finally { group.Key.ResumeLayout(true); }
                    }
                }
            }
            RefreshDocumentModeControls();
            if (openTracks3130 && !isClosing && !IsDisposed && !IsDocumentBusy()) await OpenMusicWorkspaceAsync();
            else if (openPauses3130 && !isClosing && !IsDisposed && !IsDocumentBusy())
            { tabControl1.SelectedTab = CustomizeTabButton; DelayListBox.Focus(); }
        }
    }
}
