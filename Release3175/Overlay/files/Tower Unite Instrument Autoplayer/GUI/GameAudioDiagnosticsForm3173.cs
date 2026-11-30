using System;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    internal sealed class GameAudioOptionsForm3173 : DarkUI.Forms.DarkForm
    {
        private readonly NumericUpDown duration = new NumericUpDown { Name = "GameAudioDuration3173", Minimum = 10, Maximum = 90, Value = 30, Increment = 5, Dock = DockStyle.Fill };
        private readonly ComboBox engine = new ComboBox { Name = "GameAudioEngine3173", DropDownStyle = ComboBoxStyle.DropDownList, Dock = DockStyle.Fill };
        private readonly ComboBox source = new ComboBox { Name = "GameAudioSource3173", DropDownStyle = ComboBoxStyle.DropDownList, Dock = DockStyle.Fill };
        internal int DurationSeconds { get { return (int)duration.Value; } }
        internal string AnalysisEngine { get { return engine.SelectedIndex == 1 ? SongRecognitionEngines3171.Dettato : SongRecognitionEngines3171.BasicPitch; } }
        internal GameAudioCaptureScope3173 Scope { get { return source.SelectedIndex == 1 ? GameAudioCaptureScope3173.SystemMix : GameAudioCaptureScope3173.ProcessTree; } }

        internal GameAudioOptionsForm3173(string game)
        {
            Name = "GameAudioOptionsForm3173"; Text = "Проверить звук в игре";
            StartPosition = FormStartPosition.CenterParent; ShowInTaskbar = MinimizeBox = false;
            AutoScaleMode = AutoScaleMode.Dpi; AutoScaleDimensions = new SizeF(96, 96);
            MinimumSize = new Size(560, 400); ClientSize = new Size(740, 470);
            var actions = new FlowLayoutPanel { Name = "GameAudioOptionsActions3173", Dock = DockStyle.Bottom,
                AutoSize = true, Padding = new Padding(12), FlowDirection = FlowDirection.RightToLeft, WrapContents = true };
            var cancel = new StudioButton { Text = "Отмена", AutoSize = true, DialogResult = DialogResult.Cancel };
            var start = new StudioButton { Name = "GameAudioArm3173", Text = "Записать следующее исполнение", AutoSize = true, DialogResult = DialogResult.OK };
            actions.Controls.Add(cancel); actions.Controls.Add(start);
            var scroll = new Panel { Name = "GameAudioOptionsScroll3174", Dock = DockStyle.Fill, AutoScroll = true, Padding = new Padding(16) };
            var table = new TableLayoutPanel { Name = "GameAudioOptionsContent3173", Dock = DockStyle.Top,
                AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, ColumnCount = 1, RowCount = 6, Margin = Padding.Empty };
            table.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            var target = Wrap("Выбранная игра: " + (string.IsNullOrWhiteSpace(game) ? "не выбрана" : game));
            var intro = Wrap("Запись начнётся вместе с отправкой клавиш и сохранится после остановки. По умолчанию записываются 30 секунд выбранной игры; микрофон не используется.");
            var limit = Wrap("Результат покажет совпадения и возможные расхождения новых начал нот. Распознавание может объединять повторы или ошибаться; внутренний ответ игры о приёме клавиш недоступен.");
            var disclose = new StudioButton { Name = "GameAudioOptionsDetails3174", Text = "Параметры ▸", AutoSize = true, Margin = new Padding(0, 6, 0, 10) };
            var advanced = new TableLayoutPanel { Name = "GameAudioOptionsAdvanced3174", Dock = DockStyle.Top, AutoSize = true,
                ColumnCount = 1, RowCount = 6, Margin = Padding.Empty, Visible = false };
            advanced.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            var sourceLabel = Wrap("Что записывать");
            source.Items.AddRange(new object[] { "Только выбранная игра и её дочерние процессы", "Общий основной звуковой выход Windows" }); source.SelectedIndex = 0;
            var sourceHelp = Wrap(""); sourceHelp.Name = "GameAudioSourceHelp3173";
            Action sourceChanged = () => sourceHelp.Text = source.SelectedIndex == 0
                ? "Захват звука процесса доступен в Windows 10/11, сборка 20348 и новее. Если этот способ недоступен, приложение покажет причину."
                : "Будут записаны все звуки основного выхода Windows, включая другие приложения. Закройте постороннюю музыку: в общем звуке нельзя надёжно установить источник каждой ноты.";
            source.SelectedIndexChanged += (sender, args) => sourceChanged(); sourceChanged();
            var length = new TableLayoutPanel { Dock = DockStyle.Top, AutoSize = true, ColumnCount = 2, Margin = new Padding(0, 8, 0, 8) };
            length.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100)); length.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 110));
            length.Controls.Add(Wrap("Максимальная длительность, секунд"), 0, 0); length.Controls.Add(duration, 1, 0);
            engine.Items.AddRange(new object[] { "Быстрый — Basic Pitch", "Расширенный — Dettato" }); engine.SelectedIndex = 0;
            var engineLabel = Wrap("Способ распознавания");
            Control[] settings = { sourceLabel, source, sourceHelp, length, engineLabel, engine };
            for (int i = 0; i < settings.Length; i++) { advanced.RowStyles.Add(new RowStyle(SizeType.AutoSize)); advanced.Controls.Add(settings[i], 0, i); }
            var note = Wrap("Проверка бесплатна и работает на компьютере. Запись, MIDI и результат сохраняются в общей папке данных и входят в полный отчёт.");
            Control[] rows = { target, intro, limit, disclose, advanced, note };
            for (int i = 0; i < rows.Length; i++) { table.RowStyles.Add(new RowStyle(SizeType.AutoSize)); table.Controls.Add(rows[i], 0, i); }
            scroll.Controls.Add(table); Controls.Add(scroll); Controls.Add(actions);
            Action wrap = () =>
            {
                int width = Math.Max(180, scroll.ClientSize.Width - scroll.Padding.Horizontal - SystemInformation.VerticalScrollBarWidth - 8);
                table.MaximumSize = new Size(width, 0); table.Width = width;
                foreach (var label in new[] { target, intro, limit, sourceLabel, sourceHelp, engineLabel, note }) label.MaximumSize = new Size(width, 0);
            };
            disclose.Click += (sender, args) => { advanced.Visible = !advanced.Visible; disclose.Text = advanced.Visible ? "Скрыть параметры ▾" : "Параметры ▸"; wrap(); };
            scroll.SizeChanged += (sender, args) => wrap(); Shown += (sender, args) => wrap();
            AcceptButton = start; CancelButton = cancel; StudioTheme.Apply(this); StudioTheme.Primary(start);
        }
        private static Label Wrap(string text)
        { return new Label { AutoSize = true, Text = text, Dock = DockStyle.Top, Margin = new Padding(0, 0, 0, 10) }; }
    }

    internal sealed class GameAudioResultForm3173 : DarkUI.Forms.DarkForm
    {
        private bool arrangingColumns3174;
        private readonly DataGridView grid = new DataGridView { Name = "GameAudioNotes3173", Dock = DockStyle.Fill,
            ReadOnly = true, AllowUserToAddRows = false, AllowUserToDeleteRows = false, RowHeadersVisible = false,
            SelectionMode = DataGridViewSelectionMode.FullRowSelect, MultiSelect = false, ShowCellToolTips = true,
            AutoSizeColumnsMode = DataGridViewAutoSizeColumnsMode.None, AutoSizeRowsMode = DataGridViewAutoSizeRowsMode.None };
        internal GameAudioResultForm3173(GameAudioTake3173 take, string directory, bool canRetry)
        {
            if (take == null) throw new ArgumentNullException(nameof(take));
            Name = "GameAudioResultForm3173"; Text = "Результат звуковой проверки";
            StartPosition = FormStartPosition.CenterParent; ShowInTaskbar = false;
            AutoScaleMode = AutoScaleMode.Dpi; AutoScaleDimensions = new SizeF(96, 96);
            MinimumSize = new Size(560, 400); ClientSize = new Size(760, 500);
            var root = new TableLayoutPanel { Dock = DockStyle.Fill, Padding = new Padding(14), ColumnCount = 1, RowCount = 2 };
            root.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            root.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            var scroll = new Panel { Name = "GameAudioResultScroll3174", Dock = DockStyle.Fill, AutoScroll = true, Margin = Padding.Empty };
            var body = new TableLayoutPanel { Dock = DockStyle.Top, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, ColumnCount = 1, RowCount = 4, Margin = Padding.Empty };
            body.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            for (int i = 0; i < 4; i++) body.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            var heading = new Label { Name = "GameAudioSummary3173", Dock = DockStyle.Top, AutoSize = true, Margin = new Padding(0, 0, 0, 12), Text = Summary(take) };
            var meaning = new Label { Name = "GameAudioMeaning3174", Dock = DockStyle.Top, AutoSize = true, Margin = new Padding(0, 0, 0, 12),
                Text = "Сравниваем новые начала нот в записанном фрагменте. «Не найдено» — модель не выделила новое начало: повтор мог слиться с предыдущей нотой или прозвучать позже. Совпадения и расхождения — не подтверждение игры о приёме или пропуске клавиш. Гармоника иногда распознаётся как другая октава." };
            var disclose = new StudioButton { Name = "GameAudioDetailsToggle3174", Text = "Подробности по нотам ▸", AutoSize = true, Margin = new Padding(0, 4, 0, 8) };
            var advanced = new TableLayoutPanel { Name = "GameAudioResultAdvanced3174", Dock = DockStyle.Top, Height = 450, ColumnCount = 1, RowCount = 3, Visible = false, Margin = Padding.Empty };
            advanced.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            advanced.RowStyles.Add(new RowStyle(SizeType.Absolute, 170)); advanced.RowStyles.Add(new RowStyle(SizeType.AutoSize)); advanced.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            var explanation = new RichTextBox { Name = "GameAudioExplanation3173", Dock = DockStyle.Fill, ReadOnly = true, DetectUrls = false,
                BorderStyle = BorderStyle.None, Text = Explanation(take), BackColor = Color.FromArgb(255, StudioTheme.Input) };
            var filter = new CheckBox { Name = "GameAudioOnlyIssues3173", AutoSize = true, Text = "Показать только расхождения и неопределённые случаи", Margin = new Padding(0, 8, 0, 8) };
            grid.Columns.Add("time", "В партии, с"); grid.Columns.Add("pitch", "Ожидалась нота");
            grid.Columns.Add("outcome", "Начало ноты"); grid.Columns.Add("reason", "Подробности");
            // Keep short columns at their measured text width. Giving every
            // column Fill sizing redistributes weights when the initially
            // hidden table reaches its minimum width and wastes the reason area.
            for (int i = 0; i < 3; i++) grid.Columns[i].AutoSizeMode = DataGridViewAutoSizeColumnMode.None;
            grid.Columns[3].AutoSizeMode = DataGridViewAutoSizeColumnMode.Fill;
            Action fill = () =>
            {
                grid.Rows.Clear();
                var report = take.Playback == null ? null : take.Playback.AudioEvidence;
                if (report == null) return;
                foreach (var item in report.Notes.Where(n => !filter.Checked || n.Outcome != "heard_match").Take(1000))
                {
                    int index = grid.Rows.Add((item.SongTimeMs / 1000.0).ToString("0.000"), Pitch(item.MidiNote), Outcome(item.Outcome), item.Reason);
                    grid.Rows[index].Cells[2].ToolTipText = item.Reason ?? "";
                    grid.Rows[index].Cells[3].ToolTipText = item.Reason ?? "";
                }
            };
            filter.CheckedChanged += (s, e) => fill(); fill();
            var actions = new FlowLayoutPanel { Name = "GameAudioReportActions3173", Dock = DockStyle.Fill, AutoSize = true, WrapContents = true, Margin = new Padding(0, 10, 0, 0) };
            var retry = new StudioButton { Name = "GameAudioRetry3173", Text = "Продолжить анализ записи", AutoSize = true,
                Visible = CanResume(take), Enabled = canRetry && CanResume(take) && File.Exists(Path.Combine(directory, "capture.wav")), DialogResult = DialogResult.Retry };
            var folder = new StudioButton { Name = "GameAudioHub3174", Text = GraphicalUserInterface.DiagnosticHubCaption3174, AutoSize = true };
            var close = new StudioButton { Text = "Закрыть", AutoSize = true, DialogResult = DialogResult.Cancel };
            var status = new Label { AutoSize = true, Text = "Полная запись и результат входят в общий отчёт.", Margin = new Padding(6, 8, 0, 0) };
            folder.Click += (s, e) => { OpenHubRequested3174 = true; DialogResult = DialogResult.OK; Close(); };
            actions.Controls.Add(retry); actions.Controls.Add(folder); actions.Controls.Add(close); actions.Controls.Add(status);
            advanced.Controls.Add(explanation, 0, 0); advanced.Controls.Add(filter, 0, 1); advanced.Controls.Add(grid, 0, 2);
            body.Controls.Add(heading, 0, 0); body.Controls.Add(meaning, 0, 1); body.Controls.Add(disclose, 0, 2); body.Controls.Add(advanced, 0, 3);
            scroll.Controls.Add(body); root.Controls.Add(scroll, 0, 0); root.Controls.Add(actions, 0, 1);
            Action wrap = () =>
            {
                int width = Math.Max(180, scroll.ClientSize.Width - SystemInformation.VerticalScrollBarWidth - 8);
                body.MaximumSize = new Size(width, 0); body.Width = width;
                heading.MaximumSize = meaning.MaximumSize = new Size(width - 6, 0);
            };
            disclose.Click += (sender, args) => { advanced.Visible = !advanced.Visible; disclose.Text = advanced.Visible ? "Скрыть подробности ▾" : "Подробности по нотам ▸"; wrap(); ArrangeColumns3174(); };
            scroll.SizeChanged += (sender, args) => wrap(); Shown += (sender, args) => { wrap(); ArrangeColumns3174(); };
            Controls.Add(root); CancelButton = close; StudioTheme.Apply(this);
            grid.SizeChanged += (sender, args) => ArrangeColumns3174();
            grid.FontChanged += (sender, args) => ArrangeColumns3174();
            ArrangeColumns3174();
        }
        private void ArrangeColumns3174()
        {
            if (arrangingColumns3174 || grid.Columns.Count != 4) return;
            arrangingColumns3174 = true;
            try
            {
                Font body = grid.DefaultCellStyle.Font ?? grid.Font;
                Font header = grid.ColumnHeadersDefaultCellStyle.Font ?? grid.Font;
                Func<string, Font, int> measure = (text, font) => TextRenderer.MeasureText(text, font, Size.Empty,
                    TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine).Width + 12;
                string[] samples = { "90.000", "C♯9 · MIDI 127", "Есть совпадение" };
                for (int i = 0; i < 3; i++)
                {
                    int width = Math.Max(measure(grid.Columns[i].HeaderText, header), measure(samples[i], body));
                    if (i == 2) width = Math.Max(width, measure("Неопределённо", body));
                    grid.Columns[i].MinimumWidth = width; grid.Columns[i].Width = width;
                }
                grid.Columns[3].MinimumWidth = Math.Max(measure(grid.Columns[3].HeaderText, header), grid.Columns[1].Width * 2);
            }
            finally { arrangingColumns3174 = false; }
        }
        internal bool OpenHubRequested3174 { get; private set; }
        internal static bool CanResume(GameAudioTake3173 take)
        { return take != null && (take.State == "captured" || take.State == "failed" || take.State == "interrupted"); }
        internal static string Pitch(int midi)
        { string[] names = { "C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B" }; return names[Math.Max(0, Math.Min(127, midi)) % 12] + (midi / 12 - 1) + " · MIDI " + midi; }
        internal static string Outcome(string value)
        {
            switch (value) { case "heard_match": return "Есть совпадение";
                case "not_detected": return "Не найдено";
                case "outside_capture": return "Вне записи"; default: return "Неопределённо"; }
        }
        internal static string Summary(GameAudioTake3173 take)
        {
            if (take.State == "analyzing") return "Идёт распознавание сохранённой записи. Итоговый результат ещё не готов.";
            if (take.State == "failed" || take.State == "interrupted") return "Анализ записи не завершён. Сохранённую запись можно продолжить обрабатывать.";
            var evidence = take.Playback == null ? null : take.Playback.AudioEvidence;
            if (evidence != null) return evidence.Describe();
            return "Запись сохранена. Результат распознавания ещё не готов.";
        }
        internal static string Explanation(GameAudioTake3173 take)
        {
            var capture = take.Capture;
            var evidence = take.Playback == null ? null : take.Playback.AudioEvidence;
            return (string.IsNullOrWhiteSpace(take.Error) ? "" : take.Error + "\n") + (capture == null ? "Звук не записан." : "Источник: " + capture.Source + "\nЗаписано: " + (capture.CapturedDurationMs / 1000).ToString("0.0")
                + " с. Нот в журнале отправок: " + take.SentNotes.Count + ".")
                + "\nРаспознавание: " + (take.AnalysisEngine == SongRecognitionEngines3171.Dettato ? "Dettato" : "Basic Pitch")
                + "\nМодель может принять гармонику за отдельную ноту; совпадение в распознавании не доказывает правильную октаву в игре."
                + (evidence == null ? "" : "\n" + evidence.Evidence + "\n" + (evidence.SynchronizationAvailable
                    ? "Оценённый сдвиг аудио: " + evidence.EstimatedAudioOffsetMs.GetValueOrDefault().ToString("0") + " мс. Нот в аудио без однозначной пары: " + (evidence.UnmatchedRecognizedNotes + evidence.AmbiguousRecognizedNotes) + "."
                    : "Временное соответствие не установлено: по этой записи нельзя надёжно сопоставить начала нот с отправками."));
        }
    }
}
