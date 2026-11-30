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
            Name = "GameAudioOptionsForm3173"; Text = "Проверить ноты по звуку";
            StartPosition = FormStartPosition.CenterParent; ShowInTaskbar = MinimizeBox = false;
            AutoScaleMode = AutoScaleMode.Dpi; AutoScaleDimensions = new SizeF(96, 96);
            MinimumSize = new Size(620, 490); ClientSize = new Size(770, 590);
            var actions = new FlowLayoutPanel { Name = "GameAudioOptionsActions3173", Dock = DockStyle.Bottom,
                AutoSize = true, Padding = new Padding(12), FlowDirection = FlowDirection.RightToLeft, WrapContents = true };
            var cancel = new StudioButton { Text = "Отмена", AutoSize = true, DialogResult = DialogResult.Cancel };
            var start = new StudioButton { Name = "GameAudioArm3173", Text = "Записать следующее исполнение", AutoSize = true, DialogResult = DialogResult.OK };
            actions.Controls.Add(cancel); actions.Controls.Add(start);
            var scroll = new Panel { Dock = DockStyle.Fill, AutoScroll = true, Padding = new Padding(16) };
            var table = new TableLayoutPanel { Name = "GameAudioOptionsContent3173", Dock = DockStyle.Top,
                AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, ColumnCount = 1, RowCount = 10, Margin = Padding.Empty };
            table.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            var intro = Wrap("Будет записан короткий фрагмент следующего исполнения клавишами. После остановки композиции приложение распознает звук и сравнит ноты с журналом отправки.");
            var target = Wrap("Выбранная игра: " + (string.IsNullOrWhiteSpace(game) ? "не выбрана" : game));
            var sourceLabel = Wrap("Что записывать");
            source.Items.AddRange(new object[] { "Только выбранная игра и её дочерние процессы", "Общий основной звуковой выход Windows" }); source.SelectedIndex = 0;
            var sourceHelp = Wrap(""); sourceHelp.Name = "GameAudioSourceHelp3173";
            Action sourceChanged = () => sourceHelp.Text = source.SelectedIndex == 0
                ? "Захват звука процесса доступен в Windows 10/11, сборка 20348 и новее. Микрофон не используется. Если захват недоступен, будет показана причина."
                : "Будут записаны все звуки основного выхода Windows, включая другие приложения. Закройте музыку в браузере и отключите уведомления: в общем звуке нельзя надёжно установить источник каждой ноты.";
            source.SelectedIndexChanged += (s, e) => sourceChanged(); sourceChanged();
            var length = new TableLayoutPanel { Dock = DockStyle.Top, AutoSize = true, ColumnCount = 2, Margin = new Padding(0, 10, 0, 8) };
            length.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100)); length.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 110));
            length.Controls.Add(Wrap("Максимальная длительность, секунд"), 0, 0); length.Controls.Add(duration, 1, 0);
            engine.Items.AddRange(new object[] { "Быстрый — Basic Pitch", "Расширенный — Dettato" }); engine.SelectedIndex = 0;
            var engineLabel = Wrap("Распознавание записи");
            var note = Wrap("Оба способа бесплатны и работают на компьютере. При первом использовании могут загружаться компоненты. Запись WAV и журнал сохраняются локально; загрузки вашей записи на сервер нет. Анализ можно продолжить после прерывания.");
            var limit = Wrap("Результат покажет совпадения, не найденные моделью ноты и неопределённые случаи. Это проверка слышимого результата; внутренний ответ игры о приёме клавиш недоступен.");
            Control[] rows = { intro, target, sourceLabel, source, sourceHelp, length, engineLabel, engine, note, limit };
            for (int i = 0; i < rows.Length; i++) { table.RowStyles.Add(new RowStyle(SizeType.AutoSize)); table.Controls.Add(rows[i], 0, i); }
            scroll.Controls.Add(table); Controls.Add(scroll); Controls.Add(actions);
            Action wrap = () => { int width = Math.Max(200, scroll.ClientSize.Width - scroll.Padding.Horizontal - SystemInformation.VerticalScrollBarWidth - 8);
                foreach (var label in rows.OfType<Label>()) label.MaximumSize = new Size(width, 0); };
            scroll.SizeChanged += (s, e) => wrap(); Shown += (s, e) => wrap();
            AcceptButton = start; CancelButton = cancel; StudioTheme.Apply(this); StudioTheme.Primary(start);
        }
        private static Label Wrap(string text)
        { return new Label { AutoSize = true, Text = text, Dock = DockStyle.Top, Margin = new Padding(0, 0, 0, 10) }; }
    }

    internal sealed class GameAudioResultForm3173 : DarkUI.Forms.DarkForm
    {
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
            MinimumSize = new Size(700, 500); ClientSize = new Size(960, 700);
            var root = new TableLayoutPanel { Dock = DockStyle.Fill, Padding = new Padding(14), ColumnCount = 1, RowCount = 5 };
            root.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            root.RowStyles.Add(new RowStyle(SizeType.AutoSize)); root.RowStyles.Add(new RowStyle(SizeType.Absolute, 150));
            root.RowStyles.Add(new RowStyle(SizeType.AutoSize)); root.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            var heading = new Label { Name = "GameAudioSummary3173", Dock = DockStyle.Fill, AutoSize = true, Margin = new Padding(0, 0, 0, 8), Text = Summary(take) };
            var explanation = new RichTextBox { Name = "GameAudioExplanation3173", Dock = DockStyle.Fill, ReadOnly = true, DetectUrls = false,
                BorderStyle = BorderStyle.None, Text = Explanation(take), BackColor = Color.FromArgb(255, StudioTheme.Input) };
            var filter = new CheckBox { Name = "GameAudioOnlyIssues3173", AutoSize = true, Text = "Показать только расхождения и неопределённые случаи", Margin = new Padding(0, 8, 0, 8) };
            grid.Columns.Add("time", "В партии, с"); grid.Columns.Add("pitch", "Ожидалась нота");
            grid.Columns.Add("outcome", "Результат в аудио"); grid.Columns.Add("reason", "Подробности");
            grid.Columns[0].FillWeight = 10; grid.Columns[1].FillWeight = 16; grid.Columns[2].FillWeight = 20; grid.Columns[3].FillWeight = 54;
            grid.Columns[0].MinimumWidth = 85; grid.Columns[1].MinimumWidth = 130; grid.Columns[2].MinimumWidth = 150; grid.Columns[3].MinimumWidth = 220;
            // Set all weights before enabling Fill; changing them while Fill is active
            // redistributes the other columns and can make the short pitch column too wide.
            grid.AutoSizeColumnsMode = DataGridViewAutoSizeColumnsMode.Fill;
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
                Enabled = canRetry && File.Exists(Path.Combine(directory, "capture.wav")), DialogResult = DialogResult.Retry };
            var folder = new StudioButton { Text = "Папка записи и отчёта", AutoSize = true };
            var close = new StudioButton { Text = "Закрыть", AutoSize = true, DialogResult = DialogResult.Cancel };
            var status = new Label { AutoSize = true, Text = "В таблице — до 1000 строк. Полный результат сохраняется в JSON.", Margin = new Padding(6, 8, 0, 0) };
            folder.Click += (s, e) => { try { System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(directory) { UseShellExecute = true }); }
                catch (Exception error) { status.Text = error.Message; } };
            actions.Controls.Add(retry); actions.Controls.Add(folder); actions.Controls.Add(close); actions.Controls.Add(status);
            root.Controls.Add(heading, 0, 0); root.Controls.Add(explanation, 0, 1); root.Controls.Add(filter, 0, 2); root.Controls.Add(grid, 0, 3); root.Controls.Add(actions, 0, 4);
            Controls.Add(root); CancelButton = close; StudioTheme.Apply(this);
        }
        internal static string Pitch(int midi)
        { string[] names = { "C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B" }; return names[Math.Max(0, Math.Min(127, midi)) % 12] + (midi / 12 - 1) + " · MIDI " + midi; }
        internal static string Outcome(string value)
        {
            switch (value) { case "heard_match": return "Есть совпадение";
                case "not_detected": return "Не найдена";
                case "outside_capture": return "Вне записи"; default: return "Неопределённо"; }
        }
        internal static string Summary(GameAudioTake3173 take)
        {
            if (take.State == "analyzing") return "Идёт распознавание сохранённой записи. Итоговый результат ещё не готов.";
            if (take.State == "failed" || take.State == "interrupted") return "Анализ записи не завершён. " + take.Error;
            var evidence = take.Playback == null ? null : take.Playback.AudioEvidence;
            if (evidence != null) return evidence.Describe();
            return "Запись сохранена. " + (string.IsNullOrWhiteSpace(take.Error) ? "Результат распознавания ещё не готов." : take.Error);
        }
        internal static string Explanation(GameAudioTake3173 take)
        {
            var capture = take.Capture;
            var evidence = take.Playback == null ? null : take.Playback.AudioEvidence;
            return (capture == null ? "Звук не записан." : "Источник: " + capture.Source + "\nЗаписано: " + (capture.CapturedDurationMs / 1000).ToString("0.0")
                + " с. Нот в журнале отправок: " + take.SentNotes.Count + ".")
                + "\nРаспознавание: " + (take.AnalysisEngine == SongRecognitionEngines3171.Dettato ? "Dettato" : "Basic Pitch")
                + "\nМодель может принять гармонику за отдельную ноту; совпадение в распознавании не доказывает правильную октаву в игре."
                + (evidence == null ? "" : "\n" + evidence.Evidence + "\n" + (evidence.SynchronizationAvailable
                    ? "Оценённый сдвиг аудио: " + evidence.EstimatedAudioOffsetMs.GetValueOrDefault().ToString("0") + " мс. Нот в аудио без однозначной пары: " + (evidence.UnmatchedRecognizedNotes + evidence.AmbiguousRecognizedNotes) + "."
                    : "Временное соответствие не установлено: по этой записи нельзя надёжно перечислить пропущенные ноты."));
        }
    }
}
