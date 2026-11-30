using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    internal sealed class DiagnosticsForm : DarkUI.Forms.DarkForm
    {
        private readonly RichTextBox details = new RichTextBox { Dock = DockStyle.Fill, ReadOnly = true, DetectUrls = false, BackColor = Color.FromArgb(255, StudioTheme.Input) };
        private readonly NotationEditor probeEditor = new NotationEditor { Dock = DockStyle.Fill, Height = 150 };
        private readonly Button studio = new StudioButton { Text = "Проверить студию", AutoSize = true };
        private readonly Button playback = new StudioButton { Text = "Проверить исполнение", AutoSize = true };
        private readonly Button cancel = new StudioButton { Text = "Отмена проверки", AutoSize = true, Enabled = false };
        private readonly Button save = new StudioButton { Name = "DiagnosticsSaveFull3174", Text = "Сохранить полный отчёт", AutoSize = true };
        private readonly TextBox lastError = new TextBox { Dock = DockStyle.Fill, Multiline = true, ReadOnly = true, ScrollBars = ScrollBars.Vertical };
        private readonly Button copyError = new StudioButton { Text = "Копировать ошибку", Dock = DockStyle.Fill, AutoSize = true, Enabled = false };
        private readonly DiagnosticOperationErrorReporter errorReporter = new DiagnosticOperationErrorReporter();
        private readonly Label status = new Label { Name = "DiagnosticsStatus3174", Dock = DockStyle.Top, AutoSize = true };
        private readonly System.Windows.Forms.Timer heartbeat = new System.Windows.Forms.Timer { Interval = 15 };
        private readonly Stopwatch clock = Stopwatch.StartNew();
        private double lastHeartbeat, maximumGap;
        private CancellationTokenSource cancellation;
        private Task operation = Task.CompletedTask;
        private object report;
        private string savedPath;
        private bool allowClose;
        private bool closePending;

        private readonly DiagnosticHubActions3174 hub;
        private readonly Label summary3174 = new Label { Name = "DiagnosticsSummary3174", AutoSize = true, Dock = DockStyle.Top };
        private readonly TextBox description3174 = new TextBox { Name = "DiagnosticsDescription3174", Dock = DockStyle.Top,
            Multiline = true, Height = 62, MaxLength = 2000, ScrollBars = ScrollBars.Vertical };
        private readonly Button data3174 = new StudioButton { Name = "DiagnosticsData3174", Text = "Открыть папку данных", AutoSize = true };
        private readonly Button cleanup3174 = new StudioButton { Name = "DiagnosticsCleanup3174", Text = "Очистить лишнее", AutoSize = true };
        private readonly Button record3174 = new StudioButton { Name = "DiagnosticsRecord3174", Text = "Записать проблему", AutoSize = true };
        private readonly Button audio3174 = new StudioButton { Name = "DiagnosticsAudio3174", Text = "Проверить звук в игре", AutoSize = true };
        private readonly Button result3174 = new StudioButton { Name = "DiagnosticsResult3174", Text = "Результат проверки", AutoSize = true };
        private readonly Button disclose3174 = new StudioButton { Name = "DiagnosticsDetailsToggle3174", Text = "Подробности ▸", AutoSize = true };
        private readonly Panel advanced3174 = new Panel { Name = "DiagnosticsAdvanced3174", Dock = DockStyle.Top, AutoSize = true, Visible = false };
        private readonly System.Windows.Forms.Timer stateTimer3174 = new System.Windows.Forms.Timer { Interval = 500 };
        private bool detailsExpanded3174, actionPending3174, manualReport3174;

        internal DiagnosticsForm(PlaybackRunReport lastReport, string existingReportPath, DiagnosticHubActions3174 actions = null)
        {
            hub = actions;
            AutoScaleMode = AutoScaleMode.Dpi; AutoScaleDimensions = new SizeF(96, 96);
            Name = "DiagnosticsForm"; Text = "Отчёт и данные"; StartPosition = FormStartPosition.CenterParent;
            MinimumSize = new Size(560, 400); ClientSize = new Size(760, 500);
            report = lastReport; savedPath = existingReportPath;
            var root = new TableLayoutPanel { Name = "DiagnosticsRoot3174", Dock = DockStyle.Fill, Padding = new Padding(14), ColumnCount = 1, RowCount = 4 };
            root.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            root.RowStyles.Add(new RowStyle(SizeType.AutoSize)); root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            root.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            summary3174.Margin = new Padding(0, 0, 0, 10); root.Controls.Add(summary3174, 0, 0);
            var primary = HubButtons3174(save, data3174, cleanup3174); primary.Name = "DiagnosticsPrimaryActions3174";
            root.Controls.Add(primary, 0, 1);
            var scroll = new DiagnosticScrollPanel3174 { Name = "DiagnosticsScroll3174", Dock = DockStyle.Fill, AutoScroll = true, Margin = new Padding(0, 10, 0, 8) };
            var body = new TableLayoutPanel { Dock = DockStyle.Top, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink,
                ColumnCount = 1, RowCount = 5, Margin = Padding.Empty };
            body.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            for (int i = 0; i < 5; i++) body.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            var explanation = new Label { Name = "DiagnosticsExportHelp3174", AutoSize = true, Dock = DockStyle.Top, Margin = new Padding(0, 0, 0, 12),
                Text = "Готовые записи, результаты анализа и журналы — одним ZIP. Незавершённые задачи продолжат работу." };
            body.Controls.Add(explanation, 0, 0);
            body.Controls.Add(HubButtons3174(record3174, audio3174, result3174), 0, 1);
            var recordingHelp = new Label { AutoSize = true, Dock = DockStyle.Top, Margin = new Padding(0, 6, 0, 12),
                Text = "Включите запись проблемы, повторите сбой и нажмите «Сохранить полный отчёт». Текущая запись уже войдёт в отчёт. Проверка звука сравнит слышимые ноты с отправленными клавишами." };
            body.Controls.Add(recordingHelp, 0, 2); body.Controls.Add(disclose3174, 0, 3);
            var technical = new TableLayoutPanel { Dock = DockStyle.Top, AutoSize = true, ColumnCount = 1, RowCount = 7, Margin = Padding.Empty };
            technical.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            for (int i = 0; i < 7; i++) technical.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            technical.Controls.Add(new Label { AutoSize = true, Dock = DockStyle.Top, Text = "Что произошло (необязательно)", Margin = new Padding(0, 10, 0, 5) }, 0, 0);
            technical.Controls.Add(description3174, 0, 1);
            lastError.Height = 76; lastError.Dock = DockStyle.Top; technical.Controls.Add(lastError, 0, 2);
            copyError.Dock = DockStyle.None; technical.Controls.Add(copyError, 0, 3);
            details.Dock = DockStyle.Top; details.Height = 160; technical.Controls.Add(details, 0, 4);
            var runActions = HubButtons3174(studio, playback, cancel); runActions.Name = "DiagnosticsRunActions3163";
            technical.Controls.Add(runActions, 0, 5);
            probeEditor.Dock = DockStyle.Top; probeEditor.Height = 120; technical.Controls.Add(probeEditor, 0, 6);
            advanced3174.Controls.Add(technical); body.Controls.Add(advanced3174, 0, 4);
            scroll.Controls.Add(body); root.Controls.Add(scroll, 0, 2);
            var footer = new TableLayoutPanel { Dock = DockStyle.Top, AutoSize = true, ColumnCount = 1, RowCount = 2, Margin = Padding.Empty };
            footer.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            footer.Controls.Add(status, 0, 0);
            var close = new StudioButton { Name = "DiagnosticsClose3174", Text = "Закрыть", AutoSize = true, DialogResult = DialogResult.Cancel };
            footer.Controls.Add(HubButtons3174(close), 0, 1); root.Controls.Add(footer, 0, 3); Controls.Add(root);
            Action wrap = () =>
            {
                int width = Math.Max(180, scroll.ClientSize.Width - SystemInformation.VerticalScrollBarWidth - 6);
                body.MaximumSize = new Size(width, 0); body.Width = width;
                explanation.MaximumSize = recordingHelp.MaximumSize = new Size(width - 6, 0);
                summary3174.MaximumSize = status.MaximumSize = new Size(Math.Max(180, root.ClientSize.Width - root.Padding.Horizontal - 6), 0);
            };
            scroll.SizeChanged += (s, e) => wrap(); root.SizeChanged += (s, e) => wrap();
            StudioTheme.Apply(this); StudioTheme.Primary(save); CancelButton = close;
            details.Text = FormatReport(lastReport); probeEditor.Text = "[adg] [ADG] aAaA";
            lastError.Text = "Последняя ошибка: чтение журнала…";
            Shown += async (s, e) =>
            {
                // Reading the last error temporarily disables operation buttons.
                // Keep initial focus outside the body so that this does not
                // scroll the first view down to the disclosure at large text.
                ActiveControl = close; scroll.AutoScrollPosition = Point.Empty;
                wrap(); RefreshState3174(); stateTimer3174.Start();
                if (closePending || !operation.IsCompleted) return; operation = LoadLastErrorAsync(); await operation;
            };
            stateTimer3174.Tick += (s, e) => RefreshState3174();
            disclose3174.Click += (s, e) => SetDetailsExpanded3174(!detailsExpanded3174);
            copyError.Click += async (s, e) =>
            {
                if (closePending || !operation.IsCompleted) return;
                try { Clipboard.SetText(lastError.Text); status.Text = "Сводка ошибки скопирована."; }
                catch (Exception error) { operation = ReportFailureAsync("Копирование ошибки", error); await operation; }
            };
            heartbeat.Tick += (s, e) => { double now = clock.Elapsed.TotalMilliseconds; if (lastHeartbeat > 0) maximumGap = Math.Max(maximumGap, now - lastHeartbeat); lastHeartbeat = now; };
            studio.Click += async (s, e) => { if (closePending || !operation.IsCompleted) return; operation = RunStudioAsync(); await operation; };
            playback.Click += async (s, e) => { if (closePending || !operation.IsCompleted) return; operation = RunPlaybackAsync(); await operation; };
            cancel.Click += (s, e) => cancellation?.Cancel();
            save.Click += async (s, e) => { if (closePending || !operation.IsCompleted) return; operation = SaveReportAsync(); await operation; };
            data3174.Click += async (s, e) => await RunHubAction3174Async(() => { hub?.OpenDataFolder?.Invoke(); return Task.CompletedTask; });
            cleanup3174.Click += async (s, e) => await RunHubAction3174Async(hub?.ClearCacheAsync);
            record3174.Click += async (s, e) => await RunHubAction3174Async(hub?.ToggleProblemRecordingAsync);
            audio3174.Click += async (s, e) => await RunHubAction3174Async(hub?.AudioActionAsync);
            result3174.Click += async (s, e) => await RunHubAction3174Async(hub?.OpenAudioResultAsync);
            close.Click += (s, e) => Close();
            FormClosing += async (s, e) =>
            {
                if (allowClose || operation.IsCompleted) return;
                e.Cancel = true;
                if (closePending) return;
                closePending = true; cancellation?.Cancel();
                try { await operation; } catch (Exception) { }
                if (!IsDisposed) { allowClose = true; Close(); }
            };
            Disposed += (s, e) => { heartbeat.Stop(); heartbeat.Dispose(); stateTimer3174.Stop(); stateTimer3174.Dispose(); cancellation?.Cancel(); };
            RefreshState3174();
        }

        private static FlowLayoutPanel HubButtons3174(params Control[] controls)
        {
            var row = new FlowLayoutPanel { Dock = DockStyle.Top, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink,
                WrapContents = true, Margin = Padding.Empty, Padding = Padding.Empty };
            foreach (var control in controls)
            { control.Dock = DockStyle.None; control.AutoSize = true; control.Margin = new Padding(0, 3, 8, 3); control.MinimumSize = new Size(0, 38); row.Controls.Add(control); }
            return row;
        }
        private void SetDetailsExpanded3174(bool expanded)
        {
            detailsExpanded3174 = expanded; advanced3174.Visible = expanded;
            disclose3174.Text = expanded ? "Скрыть подробности ▾" : "Подробности ▸";
        }
        internal void RefreshState3174()
        {
            if (IsDisposed || closePending) return;
            if (!manualReport3174 && cancellation == null && hub?.LatestPlaybackReport != null)
            {
                PlaybackRunReport latest = hub.LatestPlaybackReport();
                if (!ReferenceEquals(report, latest)) { report = latest; details.Text = FormatReport(latest); }
            }
            summary3174.Text = hub?.StatusText?.Invoke() ?? "Здесь можно сохранить отчёт и проверить работу приложения.";
            record3174.Text = hub?.IsRecordingProblem?.Invoke() == true ? "Завершить запись проблемы" : "Записать проблему";
            audio3174.Text = hub?.AudioActionText?.Invoke() ?? "Проверить звук в игре";
            bool idle = cancellation == null && operation.IsCompleted && !actionPending3174;
            save.Enabled = idle && hub?.SaveFullReportAsync != null; data3174.Enabled = idle && hub?.OpenDataFolder != null;
            cleanup3174.Enabled = idle && hub?.ClearCacheAsync != null;
            record3174.Enabled = idle && hub?.ToggleProblemRecordingAsync != null;
            audio3174.Enabled = idle && hub?.AudioActionAsync != null; result3174.Enabled = idle && hub?.OpenAudioResultAsync != null;
            studio.Enabled = playback.Enabled = idle && (hub?.CanRunChecks?.Invoke() ?? true);
        }
        private async Task RunHubAction3174Async(Func<Task> action)
        {
            if (action == null || closePending || !operation.IsCompleted || actionPending3174) return;
            actionPending3174 = true; RefreshState3174();
            try { await action(); }
            catch (Exception error) { if (!IsDisposed && !closePending) status.Text = error.Message; }
            finally { actionPending3174 = false; if (!IsDisposed) RefreshState3174(); }
        }

        internal static string FormatReport(PlaybackRunReport item)
        {
            if (item == null) return "Отчёта о воспроизведении ещё нет. Выполните проверку или запустите композицию в студии.";
            return "Версия: " + item.Version + "\nСреда: " + item.Environment + "\nКомпозиция: " + item.SourceName
                + "\nРезультат: " + item.Status + "\nПричина: " + item.Reason
                + "\nПозиция: " + (item.PositionMs / 1000).ToString("0.00") + " с / " + (item.DurationMs / 1000).ToString("0.00") + " с"
                + "\nПодготовка: " + item.PreparationMs.ToString("0.00") + " мс" + (item.UsedPreparedCache ? " · использован кэш" : "")
                + "\nАтак в проходе: " + item.PlannedAttacksPerPass + "; отправлено за сеанс: " + item.SentAttacks + "; полных проходов: " + item.CompletedPasses
                + "\nМаксимальное отставание: " + item.MaximumLatenessMs.ToString("0.00") + " мс"
                + "\nВосстановлений: " + item.CompletedRecoveries + "/" + item.Recoveries
                + "\nПаузы устойчивого ввода: " + item.StableInputPauseCount
                + "; всего " + item.StableInputTotalPauseMs.ToString("0.00") + " мс"
                + "; самая длинная " + item.StableInputMaxPauseMs.ToString("0.00") + " мс"
                + "\nЭти паузы относятся к отправке клавиш; пинг и обработка нот игрой не измерены."
                + FormatInputTrace3175(item.InputTrace)
                + "\n\n" + item.Evidence
                + (item.AudioEvidence == null ? "" : "\n\n" + item.AudioEvidence.Describe() + "\n" + item.AudioEvidence.Evidence);
        }

        private static string FormatInputTrace3175(KeyboardInputTrace3175 trace)
        {
            if (trace?.Timing?.Hold == null) return "";
            var hold = trace.Timing.Hold;
            return "\n\nЖурнал нажатий и отпусканий: " + trace.Transitions.Count + " событий."
                + (hold.KnownMedianMs.HasValue ? " Измеренное удержание между возвратами отправок: медиана "
                    + hold.KnownMedianMs.Value.ToString("0.00") + " мс." : " Полных пар для измерения удержания нет.")
                + (trace.Truncated || !trace.Timing.CompleteObservation ? " Часть интервалов неизвестна; неполные пары не считаются нулевыми." : "")
                + " Время приёма клавиш игрой этим журналом не измеряется.";
        }

        private void StartOperation()
        {
            cancellation = new CancellationTokenSource(); studio.Enabled = playback.Enabled = save.Enabled = false; cancel.Enabled = true;
            heartbeat.Start();
            RefreshState3174();
            maximumGap = 0; lastHeartbeat = clock.Elapsed.TotalMilliseconds;
        }

        private async Task LoadLastErrorAsync()
        {
            StartOperation();
            try { await RefreshLastErrorAsync(); }
            finally { FinishOperation(); }
        }

        private async Task RefreshLastErrorAsync()
        {
            string applicationDirectory = Application.StartupPath;
            string userDirectory = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            var value = await Task.Run(() => DiagnosticErrorJournal.ReadLatest(applicationDirectory, userDirectory));
            if (IsDisposed || closePending) return;
            lastError.Text = value == null ? DiagnosticErrorJournal.Format(null) : "Последняя ошибка\n" + DiagnosticErrorJournal.Format(value);
            copyError.Enabled = value != null;
        }

        private async Task ReportFailureAsync(string context, Exception error)
        {
            string id = errorReporter.Queue(context, error.Message, Application.StartupPath,
                Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), error);
            await errorReporter.FlushAsync();
            await RefreshLastErrorAsync();
            if (!IsDisposed && !closePending) status.Text = context + ": " + error.Message + " · код " + id;
        }
        private void FinishOperation()
        {
            var source = cancellation; cancellation = null; source?.Dispose();
            if (IsDisposed || closePending) return;
            heartbeat.Stop(); cancel.Enabled = false; RefreshState3174();
        }

        private async Task RunStudioAsync()
        {
            if (hub?.CanRunChecks?.Invoke() == false) { status.Text = "Остановите исполнение перед встроенной проверкой."; return; }
            SetDetailsExpanded3174(true); StartOperation(); var token = cancellation.Token;
            try
            {
                await Task.Yield(); token.ThrowIfCancellationRequested();
                status.Text = "Подготовка большой партитуры и проверка редактора…";
                string score = string.Concat(Enumerable.Repeat("[adg]", 20000));
                var timer = Stopwatch.StartNew();
                PreparedSongDocument prepared = await Task.Run(() => { token.ThrowIfCancellationRequested(); return SongDocumentCodec.Prepare(new SongDocument { Notes = score }); }, token);
                double preparation = timer.Elapsed.TotalMilliseconds;
                token.ThrowIfCancellationRequested(); timer.Restart(); probeEditor.Text = prepared.Document.Notes;
                double assign = timer.Elapsed.TotalMilliseconds;
                probeEditor.Select(3, 0); probeEditor.SelectedText = "f";
                bool edit = probeEditor.Text.Length == score.Length + 1;
                probeEditor.Undo(); bool undo = probeEditor.Text == score;
                await Task.Delay(45, token);
                report = new { Schema = 1, Version = typeof(Autoplayer).Assembly.GetName().Version.ToString(), Kind = "Actual WinForms notation editor with background preparation",
                    Environment = Environment.OSVersion.ToString(), Characters = score.Length, Chords = prepared.Parsed.Entries.Count,
                    PreparationMs = preparation, EditorAssignmentMs = assign, MaximumUiHeartbeatGapMs = maximumGap,
                    FullTextPreserved = probeEditor.Text == score, EditPassed = edit, UndoPassed = undo, ExternalInput = false };
                manualReport3174 = true;
                details.Text = "Проверка студии · " + DateTime.Now.ToString("dd.MM.yyyy HH:mm:ss") + "\n" + score.Length + " символов, " + prepared.Parsed.Entries.Count + " аккордов."
                    + "\nФоновая подготовка: " + preparation.ToString("0.00") + " мс\nОбновление редактора: " + assign.ToString("0.00")
                    + " мс\nМаксимальный интервал сообщений UI: " + maximumGap.ToString("0.00")
                    + " мс\nПолный текст: " + (probeEditor.Text == score ? "сохранён" : "ОШИБКА")
                    + "\nПравка: " + edit + "; отмена: " + undo + ".\nЭто измерение текущей среды и этого сценария.";
                status.Text = edit && undo ? "Проверка завершена. Отчёт можно сохранить." : "Проверка обнаружила ошибку. Сохраните отчёт.";
            }
            catch (OperationCanceledException) { status.Text = "Проверка отменена."; }
            catch (Exception error)
            {
                await ReportFailureAsync("Проверка студии", error);
                report = new { Kind = "Studio diagnostic failure", Error = error.ToString() };
                manualReport3174 = true;
            }
            finally { FinishOperation(); }
        }
        private async Task RunPlaybackAsync()
        {
            if (hub?.CanRunChecks?.Invoke() == false) { status.Text = "Остановите исполнение перед встроенной проверкой."; return; }
            SetDetailsExpanded3174(true); StartOperation(); var token = cancellation.Token;
            try
            {
                await Task.Yield(); token.ThrowIfCancellationRequested();
                status.Text = "Проверка по реальным часам, без отправки клавиш…";
                var value = await PlaybackDiagnosticRunner.RunAsync(token); report = value; manualReport3174 = true;
                details.Text = "Проверка исполнения · " + DateTime.Now.ToString("dd.MM.yyyy HH:mm:ss") + "\n" + value.Environment + "\nЗапланировано атак: " + value.ExpectedAttacks
                    + "; записано: " + value.RecordedAttacks + "\nКлавиши освобождены: " + value.AllKeysReleased
                    + "\nПодготовка: " + value.PreparationMs.ToString("0.00") + " мс\nМаксимальное отставание: " + value.MaximumLatenessMs.ToString("0.00")
                    + " мс\nРезультат: " + (value.Passed ? "пройден" : "ошибка") + "\n" + value.Error
                    + "\n\nТест использует записывающий приёмник. Звук и приём нот игрой здесь не проверяются.";
                status.Text = "Проверка завершена. Отчёт можно сохранить.";
            }
            catch (OperationCanceledException) { status.Text = "Проверка отменена."; }
            catch (Exception error) { await ReportFailureAsync("Проверка исполнения", error); }
            finally { FinishOperation(); }
        }
        private async Task SaveReportAsync()
        {
            if (hub?.SaveFullReportAsync == null) { status.Text = "Откройте отчёт из основного окна приложения."; return; }
            StartOperation(); var token = cancellation.Token;
            try
            {
                status.Text = "Собираю полный отчёт. Текущая работа продолжается…";
                string path = await hub.SaveFullReportAsync(report, description3174.Text, token);
                savedPath = path;
                if (!IsDisposed && !closePending) status.Text = "Полный отчёт сохранён: " + path
                    + (hub.IsAudioCaptureRunning?.Invoke() == true ? "\nЗапись звука ещё идёт. Её готовый файл попадёт в следующий отчёт." : "");
            }
            catch (OperationCanceledException) { if (!IsDisposed && !closePending) status.Text = "Сбор отчёта отменён. Уже сохранённые файлы остаются на месте."; }
            catch (Exception error) { await ReportFailureAsync("Сохранение полного отчёта", error); }
            finally { FinishOperation(); }
        }
        private static StudioActionRow3122 Buttons(params Control[] controls)
        { return new StudioActionRow3122(controls); }
    }

    internal sealed class DiagnosticSupportBundleForm : DarkUI.Forms.DarkForm
    {
        private readonly object report;
        private readonly string applicationDirectory, localApplicationData;
        private readonly TextBox description = new TextBox { Dock = DockStyle.Fill, Multiline = true, ScrollBars = ScrollBars.Vertical, MaxLength = DiagnosticSupportBundle.MaximumDescriptionCharacters };
        private readonly ListBox files = new ListBox { Dock = DockStyle.Fill, IntegralHeight = false };
        private readonly RichTextBox preview = new RichTextBox { Dock = DockStyle.Fill, ReadOnly = true, DetectUrls = false, WordWrap = false, ScrollBars = RichTextBoxScrollBars.Both };
        private readonly Button refresh = new StudioButton { Text = "Обновить предпросмотр", AutoSize = true };
        private readonly Button save = new StudioButton { Text = "Сохранить ZIP…", AutoSize = true, Enabled = false };
        private readonly Label status = new Label { Dock = DockStyle.Fill, AutoEllipsis = true };
        private DiagnosticSupportSnapshot snapshot;
        private CancellationTokenSource cancellation;
        private Task operation = Task.CompletedTask;
        private bool closePending, allowClose;

        internal DiagnosticSupportBundleForm(object currentReport, string appDirectory, string userDirectory)
        {
            report = currentReport; applicationDirectory = appDirectory; localApplicationData = userDirectory;
            Name = "DiagnosticSupportBundleForm"; Text = "Диагностический пакет";
            AutoScaleMode = AutoScaleMode.Dpi; AutoScaleDimensions = new SizeF(96, 96);
            MinimumSize = new Size(800, 590); ClientSize = new Size(980, 690); StartPosition = FormStartPosition.CenterParent;
            var root = new TableLayoutPanel { Dock = DockStyle.Fill, Padding = new Padding(12), ColumnCount = 1, RowCount = 6 };
            root.RowStyles.Add(new RowStyle(SizeType.Absolute, 46));
            root.RowStyles.Add(new RowStyle(SizeType.Absolute, 82));
            root.RowStyles.Add(new RowStyle(SizeType.Absolute, 44));
            root.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            root.RowStyles.Add(new RowStyle(SizeType.Absolute, 42));
            root.Controls.Add(new Label { Dock = DockStyle.Fill, Text = "Опишите, что произошло и как повторить ошибку. Ниже можно прочитать каждый файл будущего ZIP." }, 0, 0);
            root.Controls.Add(description, 0, 1);
            root.Controls.Add(new Label { Dock = DockStyle.Fill, Text = "Сохранение создаёт локальный ZIP. Передавать его кому-либо вы решаете самостоятельно; в журналах могут быть пути и названия файлов." }, 0, 2);
            var content = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 2, RowCount = 1, Margin = Padding.Empty };
            content.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 35)); content.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 65));
            content.Controls.Add(files, 0, 0); content.Controls.Add(preview, 1, 0); root.Controls.Add(content, 0, 3);
            var close = new StudioButton { Text = "Закрыть", AutoSize = true, DialogResult = DialogResult.Cancel };
            var actions = new StudioActionRow3122(refresh, save, close) { Name = "SupportActions3163" };
            root.Controls.Add(actions, 0, 4); root.Controls.Add(status, 0, 5); Controls.Add(root); CancelButton = close;
            StudioTheme.Apply(this);
            files.SelectedIndexChanged += (s, e) => { var item = files.SelectedItem as DiagnosticSupportFile; preview.Text = item == null ? string.Empty : item.Text; };
            description.TextChanged += (s, e) =>
            {
                save.Enabled = false;
                if (!closePending) status.Text = "Описание изменено. Обновите предпросмотр перед сохранением.";
            };
            refresh.Click += async (s, e) => { if (closePending || !operation.IsCompleted) return; operation = RefreshAsync(); await operation; };
            save.Click += async (s, e) => { if (closePending || !operation.IsCompleted) return; operation = SaveAsync(); await operation; };
            Shown += async (s, e) => { operation = RefreshAsync(); await operation; };
            FormClosing += async (s, e) =>
            {
                if (allowClose || operation.IsCompleted) return;
                e.Cancel = true;
                if (closePending) return;
                closePending = true; cancellation?.Cancel();
                try { await operation; } catch (Exception) { }
                if (!IsDisposed) { allowClose = true; Close(); }
            };
            Disposed += (s, e) => cancellation?.Cancel();
        }

        private void BeginOperation()
        { cancellation = new CancellationTokenSource(); refresh.Enabled = save.Enabled = description.Enabled = false; }
        private void EndOperation()
        {
            var source = cancellation; cancellation = null; source?.Dispose();
            if (IsDisposed || closePending) return;
            refresh.Enabled = description.Enabled = true;
            save.Enabled = snapshot != null && snapshot.Description == description.Text.Trim();
        }
        private async Task RefreshAsync()
        {
            BeginOperation(); var token = cancellation.Token; string text = description.Text;
            try
            {
                await Task.Yield(); token.ThrowIfCancellationRequested();
                status.Text = "Подготовка ограниченного снимка журналов…";
                var value = await Task.Run(() => DiagnosticSupportBundle.Create(text, report, applicationDirectory, localApplicationData, token), token);
                token.ThrowIfCancellationRequested();
                if (IsDisposed || closePending) return;
                snapshot = value; files.BeginUpdate();
                try { files.Items.Clear(); foreach (var file in value.Files) files.Items.Add(file); if (files.Items.Count > 0) files.SelectedIndex = 0; }
                finally { files.EndUpdate(); }
                status.Text = value.Files.Count + " файлов, " + (value.TotalBytes / 1024d).ToString("0.0") + " КБ. " + value.Summary;
            }
            catch (OperationCanceledException) { if (!IsDisposed && !closePending) status.Text = "Подготовка отменена."; }
            catch (Exception error)
            {
                snapshot = null;
                if (!IsDisposed && !closePending) status.Text = "Не удалось подготовить пакет: " + error.Message;
            }
            finally { EndOperation(); }
        }
        private async Task SaveAsync()
        {
            if (snapshot == null || snapshot.Description != description.Text.Trim()) return;
            BeginOperation(); var token = cancellation.Token;
            try
            {
                await Task.Yield(); token.ThrowIfCancellationRequested();
                using (var dialog = new SaveFileDialog { InitialDirectory = StudioExportLocation3174.DefaultDirectory, Title = "Сохранить диагностический пакет", Filter = "ZIP-архив|*.zip", DefaultExt = "zip", AddExtension = true,
                    FileName = "Pianino_Diagnostics_" + DateTime.Now.ToString("yyyyMMdd_HHmmss") + ".zip", OverwritePrompt = true, CheckPathExists = true })
                {
                    if (dialog.ShowDialog(this) != DialogResult.OK) return;
                    token.ThrowIfCancellationRequested();
                    string target = dialog.FileName; var value = snapshot;
                    status.Text = "Сохранение ZIP…";
                    string path = await Task.Run(() => DiagnosticSupportBundle.Save(value, target, token), token);
                    if (!IsDisposed && !closePending) status.Text = "Сохранено: " + path;
                }
            }
            catch (OperationCanceledException) { if (!IsDisposed && !closePending) status.Text = "Сохранение отменено."; }
            catch (Exception error) { if (!IsDisposed && !closePending) status.Text = "Не удалось сохранить пакет: " + error.Message; }
            finally { EndOperation(); }
        }
    }
}
