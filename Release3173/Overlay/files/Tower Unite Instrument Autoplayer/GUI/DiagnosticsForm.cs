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
        private readonly Button save = new StudioButton { Text = "Сохранить отчёт", AutoSize = true };
        private readonly Button support = new StudioButton { Text = "Пакет диагностики…", AutoSize = true };
        private readonly TextBox lastError = new TextBox { Dock = DockStyle.Fill, Multiline = true, ReadOnly = true, ScrollBars = ScrollBars.Vertical };
        private readonly Button copyError = new StudioButton { Text = "Копировать ошибку", Dock = DockStyle.Fill, AutoSize = true, Enabled = false };
        private readonly DiagnosticOperationErrorReporter errorReporter = new DiagnosticOperationErrorReporter();
        private readonly Label status = new Label { Dock = DockStyle.Fill, AutoEllipsis = true };
        private readonly System.Windows.Forms.Timer heartbeat = new System.Windows.Forms.Timer { Interval = 15 };
        private readonly Stopwatch clock = Stopwatch.StartNew();
        private double lastHeartbeat, maximumGap;
        private CancellationTokenSource cancellation;
        private Task operation = Task.CompletedTask;
        private object report;
        private string savedPath;
        private bool allowClose;
        private bool closePending;

        internal DiagnosticsForm(PlaybackRunReport lastReport, string existingReportPath)
        {
            AutoScaleMode = AutoScaleMode.Dpi; AutoScaleDimensions = new SizeF(96, 96);
            Name = "DiagnosticsForm"; Text = "Диагностика Pianino Studio"; StartPosition = FormStartPosition.CenterParent;
            MinimumSize = new Size(760, 650); ClientSize = new Size(900, 710);
            report = lastReport; savedPath = existingReportPath;
            var root = new TableLayoutPanel { Dock = DockStyle.Fill, Padding = new Padding(12), ColumnCount = 1, RowCount = 7 };
            root.RowStyles.Add(new RowStyle(SizeType.Absolute, 48)); root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            root.RowStyles.Add(new RowStyle(SizeType.Absolute, 84));
            root.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); root.RowStyles.Add(new RowStyle(SizeType.Absolute, 150));
            root.RowStyles.Add(new RowStyle(SizeType.AutoSize)); root.RowStyles.Add(new RowStyle(SizeType.Absolute, 42));
            root.Controls.Add(new Label { Dock = DockStyle.Fill, Text = "Проверки используют отдельную тестовую партитуру и записывающий приёмник. Текущая композиция сохранится; клавиши во внешнее окно не отправляются." }, 0, 0);
            var runActions = Buttons(studio, playback, cancel); runActions.Name = "DiagnosticsRunActions3163";
            root.Controls.Add(runActions, 0, 1);
            var latest = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 2, RowCount = 1, Margin = Padding.Empty };
            latest.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100)); latest.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 1));
            latest.Controls.Add(lastError, 0, 0); latest.Controls.Add(copyError, 1, 0); root.Controls.Add(latest, 0, 2);
            bool measuringCopyAction = false;
            Action measureCopyAction = () =>
            {
                if (measuringCopyAction || latest.IsDisposed || copyError.IsDisposed) return;
                measuringCopyAction = true;
                try
                {
                    // An explicit measured column keeps the disabled action's
                    // full caption reserved beside the expanding error text.
                    int width = copyError.GetPreferredSize(Size.Empty).Width + copyError.Margin.Horizontal;
                    if (Math.Abs(latest.ColumnStyles[1].Width - width) > .1f) latest.ColumnStyles[1].Width = width;
                }
                finally { measuringCopyAction = false; }
            };
            latest.Layout += (s, e) => measureCopyAction();
            copyError.FontChanged += (s, e) => measureCopyAction();
            copyError.TextChanged += (s, e) => measureCopyAction();
            copyError.PaddingChanged += (s, e) => measureCopyAction();
            copyError.MarginChanged += (s, e) => measureCopyAction();
            root.Controls.Add(details, 0, 3); root.Controls.Add(probeEditor, 0, 4);
            var folder = new StudioButton { Text = "Папка журналов", AutoSize = true };
            var close = new StudioButton { Text = "Закрыть", AutoSize = true, DialogResult = DialogResult.Cancel };
            var reportActions = Buttons(save, support, folder, close); reportActions.Name = "DiagnosticsReportActions3163";
            root.Controls.Add(reportActions, 0, 5); root.Controls.Add(status, 0, 6); Controls.Add(root);
            StudioTheme.Apply(this); CancelButton = close;
            measureCopyAction();
            details.Text = FormatReport(lastReport); probeEditor.Text = "[adg] [ADG] aAaA";
            lastError.Text = "Последняя ошибка: чтение журнала…";
            Shown += async (s, e) => { if (closePending || !operation.IsCompleted) return; operation = LoadLastErrorAsync(); await operation; };
            copyError.Click += async (s, e) =>
            {
                if (closePending || !operation.IsCompleted) return;
                try { Clipboard.SetText(lastError.Text); status.Text = "Сводка ошибки скопирована."; }
                catch (Exception error) { operation = ReportFailureAsync("Копирование ошибки", error); await operation; }
            };
            heartbeat.Tick += (s, e) => { double now = clock.Elapsed.TotalMilliseconds; if (lastHeartbeat > 0) maximumGap = Math.Max(maximumGap, now - lastHeartbeat); lastHeartbeat = now; };
            heartbeat.Start();
            studio.Click += async (s, e) => { if (closePending || !operation.IsCompleted) return; operation = RunStudioAsync(); await operation; };
            playback.Click += async (s, e) => { if (closePending || !operation.IsCompleted) return; operation = RunPlaybackAsync(); await operation; };
            cancel.Click += (s, e) => cancellation?.Cancel();
            save.Click += async (s, e) => { if (closePending || !operation.IsCompleted) return; operation = SaveReportAsync(); await operation; };
            support.Click += (s, e) =>
            {
                if (closePending || !operation.IsCompleted) return;
                using (var form = new DiagnosticSupportBundleForm(report, Application.StartupPath,
                    Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData))) form.ShowDialog(this);
            };
            folder.Click += async (s, e) =>
            {
                if (closePending || !operation.IsCompleted) return;
                try
                {
                    string directory = DiagnosticSupportBundle.ResolveLogDirectory(Application.StartupPath,
                        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), savedPath);
                    Process.Start(new ProcessStartInfo(directory) { UseShellExecute = true });
                }
                catch (Exception error) { operation = ReportFailureAsync("Открытие журналов", error); await operation; }
            };
            FormClosing += async (s, e) =>
            {
                if (allowClose || operation.IsCompleted) return;
                e.Cancel = true;
                if (closePending) return;
                closePending = true; cancellation?.Cancel();
                try { await operation; } catch (Exception) { /* The operation displays its own result. Closing remains safe. */ }
                if (!IsDisposed) { allowClose = true; Close(); }
            };
            Disposed += (s, e) => { heartbeat.Stop(); heartbeat.Dispose(); cancellation?.Cancel(); };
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
                + "\n\n" + item.Evidence
                + (item.AudioEvidence == null ? "" : "\n\n" + item.AudioEvidence.Describe() + "\n" + item.AudioEvidence.Evidence);
        }

        private void StartOperation()
        {
            cancellation = new CancellationTokenSource(); studio.Enabled = playback.Enabled = save.Enabled = support.Enabled = false; cancel.Enabled = true;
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
            studio.Enabled = playback.Enabled = save.Enabled = support.Enabled = true; cancel.Enabled = false;
        }

        private async Task RunStudioAsync()
        {
            StartOperation(); var token = cancellation.Token;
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
                details.Text = "Проверка студии\n" + score.Length + " символов, " + prepared.Parsed.Entries.Count + " аккордов."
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
            }
            finally { FinishOperation(); }
        }
        private async Task RunPlaybackAsync()
        {
            StartOperation(); var token = cancellation.Token;
            try
            {
                await Task.Yield(); token.ThrowIfCancellationRequested();
                status.Text = "Проверка по реальным часам, без отправки клавиш…";
                var value = await PlaybackDiagnosticRunner.RunAsync(token); report = value;
                details.Text = "Проверка исполнения\n" + value.Environment + "\nЗапланировано атак: " + value.ExpectedAttacks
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
            if (report == null) { status.Text = "Сначала выполните проверку или воспроизведение."; return; }
            StartOperation(); var token = cancellation.Token;
            try
            {
                var snapshot = report;
                savedPath = await Task.Run(() =>
                {
                    token.ThrowIfCancellationRequested();
                    return PlaybackDiagnosticFiles.Save(snapshot, Application.StartupPath, Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData));
                }, token);
                if (!IsDisposed && !closePending) status.Text = "Сохранено: " + savedPath;
            }
            catch (OperationCanceledException) { if (!IsDisposed && !closePending) status.Text = "Сохранение отменено."; }
            catch (Exception error) { await ReportFailureAsync("Сохранение диагностики", error); }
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
                using (var dialog = new SaveFileDialog { Title = "Сохранить диагностический пакет", Filter = "ZIP-архив|*.zip", DefaultExt = "zip", AddExtension = true,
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
