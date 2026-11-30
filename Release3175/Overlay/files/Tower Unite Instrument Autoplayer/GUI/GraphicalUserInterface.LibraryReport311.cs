using System;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private LibraryBundleImportResult lastLibraryImport311;
        private string lastLibraryImportRetryError311;
        private ToolStripMenuItem playlistImportReport311;

        private async Task ShowLibraryImportReport311Async()
        {
            while (lastLibraryImport311 != null && !IsDocumentBusy() && !isClosing && !IsDisposed)
            {
                using (var form = new LibraryImportReportForm311(lastLibraryImport311, lastLibraryImportRetryError311))
                    if (form.ShowDialog(this) != DialogResult.Retry) return;
                var previous = lastLibraryImport311;
                lastLibraryImportRetryError311 = null;
                await RunReadOnlyOperationAsync(async token =>
                {
                    try
                    {
                        SetPlaylistStatus("Проверяю исходный архив и повторяю незавершённый перенос сведений…", false);
                        lastLibraryImport311 = await LibraryBundleService.RetryIncompleteAsync(previous, playlistLibrary,
                            playlistWorkspace, MetadataService, PlaylistMetadataRequest, token);
                        RefreshCollectionChoices(); RefreshPlaylistSongsList();
                        SetPlaylistStatus(lastLibraryImport311.HasIncomplete
                            ? "Повтор завершён частично. Музыка сохранена; подробности в отчёте."
                            : "Все сведения и подборки перенесены. Музыкальные файлы повторно не добавлялись.", lastLibraryImport311.HasIncomplete);
                    }
                    catch (OperationCanceledException)
                    { lastLibraryImportRetryError311 = "Повтор отменён. Уже перенесённые сведения сохранены; оставшуюся часть можно повторить."; throw; }
                    catch (Exception error)
                    { lastLibraryImportRetryError311 = "Повтор не завершён: " + error.Message; throw; }
                }, SetPlaylistStatus);
            }
        }
    }

    internal sealed class LibraryImportReportForm311 : DarkUI.Forms.DarkForm
    {
        internal LibraryImportReportForm311(LibraryBundleImportResult result, string retryError)
        {
            Text = "Результат импорта библиотеки";
            StartPosition = FormStartPosition.CenterParent;
            AutoScaleMode = AutoScaleMode.Dpi; AutoScaleDimensions = new SizeF(96, 96);
            ClientSize = new Size(940, 550); MinimumSize = new Size(700, 420);
            var root = new TableLayoutPanel { Dock = DockStyle.Fill, Padding = new Padding(16), ColumnCount = 1, RowCount = 4 };
            root.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            root.RowStyles.Add(new RowStyle(SizeType.AutoSize)); root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            root.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            var summary = new Label { Dock = DockStyle.Fill, AutoSize = true, Padding = new Padding(0, 0, 0, 10),
                Text = "Добавлено: " + result.Added + " · Уже в библиотеке: " + result.Existing + " · Новых подборок: " + result.Collections
                    + "\nМузыка сохранена. Повтор касается только незавершённых сведений и подборок." };
            var warning = new Label { Dock = DockStyle.Fill, AutoSize = true, Padding = new Padding(0, 0, 0, 8),
                Text = retryError ?? (result.HasIncomplete ? "Есть незавершённые пункты. Их причины указаны в таблице." : "Все запрошенные данные перенесены; существующие ручные правки сохранены.") };
            var table = new DataGridView { Name = "LibraryImportOutcomes311", Dock = DockStyle.Fill, VirtualMode = true,
                ReadOnly = true, RowHeadersVisible = false, AllowUserToAddRows = false, AllowUserToDeleteRows = false,
                AllowUserToOrderColumns = false, AutoGenerateColumns = false, SelectionMode = DataGridViewSelectionMode.FullRowSelect,
                AutoSizeColumnsMode = DataGridViewAutoSizeColumnsMode.Fill, BorderStyle = BorderStyle.None, EnableHeadersVisualStyles = false };
            table.Columns.Add(new DataGridViewTextBoxColumn { Name = "Title", HeaderText = "Композиция / подборка", FillWeight = 33 });
            table.Columns.Add(new DataGridViewTextBoxColumn { Name = "Music", HeaderText = "Музыка", FillWeight = 20 });
            table.Columns.Add(new DataGridViewTextBoxColumn { Name = "Details", HeaderText = "Сведения и оформление", FillWeight = 47 });
            table.RowCount = result.Items.Count + result.CollectionNames.Length;
            Func<int, int, string> cell = (row, column) =>
            {
                if (row < 0 || row >= table.RowCount) return "";
                if (row < result.Items.Count)
                {
                    var item = result.Items[row];
                    return column == 0 ? item.Title : column == 1 ? item.MusicStatus : item.AppearanceStatus;
                }
                return column == 0 ? "Подборка: " + result.CollectionNames[row - result.Items.Count]
                    : column == 1 ? "Ссылки на музыку" : result.CollectionsPending
                        ? "Не завершено: " + result.CollectionWarning : "Состав объединён; существующие композиции сохранены";
            };
            table.CellValueNeeded += (s, e) => e.Value = cell(e.RowIndex, e.ColumnIndex);
            table.CellToolTipTextNeeded += (s, e) => e.ToolTipText = cell(e.RowIndex, e.ColumnIndex);
            var actions = new FlowLayoutPanel { Dock = DockStyle.Fill, AutoSize = true, WrapContents = true,
                FlowDirection = FlowDirection.RightToLeft, Padding = new Padding(0, 10, 0, 0) };
            var close = new StudioButton { Text = "Закрыть", AutoSize = true, Height = 38, DialogResult = DialogResult.Cancel };
            var retry = new StudioButton { Text = "Повторить незавершённое", AutoSize = true, Height = 38,
                Enabled = result.HasIncomplete, DialogResult = DialogResult.Retry };
            var export = new StudioButton { Text = "Сохранить список импорта…", AutoSize = true, Height = 38 };
            export.Click += async (s, e) =>
            {
                using (var dialog = new SaveFileDialog { InitialDirectory = StudioExportLocation3174.DefaultDirectory, Filter = "Текстовый отчёт (*.txt)|*.txt", FileName = "Pianino_library_import.txt", AddExtension = true })
                {
                    if (dialog.ShowDialog(this) != DialogResult.OK) return;
                    string destination = dialog.FileName; export.Enabled = false;
                    try
                    {
                        string text = BuildReport(result, retryError);
                        await Task.Run(() => File.WriteAllText(destination, text, new UTF8Encoding(false)));
                        if (!IsDisposed) warning.Text = "Отчёт сохранён: " + destination;
                    }
                    catch (Exception error) { if (!IsDisposed) warning.Text = "Не удалось сохранить отчёт: " + error.Message; }
                    finally { if (!IsDisposed) export.Enabled = true; }
                }
            };
            actions.Controls.Add(close); actions.Controls.Add(retry); actions.Controls.Add(export);
            root.Controls.Add(summary, 0, 0); root.Controls.Add(warning, 0, 1); root.Controls.Add(table, 0, 2); root.Controls.Add(actions, 0, 3);
            Controls.Add(root); CancelButton = close;
            StudioTheme.Apply(this); StudioTheme.Primary(retry);
            table.BackgroundColor = StudioTheme.Input; table.GridColor = StudioTheme.Border;
            table.DefaultCellStyle.BackColor = StudioTheme.Input; table.DefaultCellStyle.ForeColor = StudioTheme.Text;
            table.DefaultCellStyle.SelectionBackColor = DarkUI.Config.Colors.BlueSelection;
            table.DefaultCellStyle.SelectionForeColor = StudioTheme.Text;
            table.ColumnHeadersDefaultCellStyle.BackColor = StudioTheme.Panel; table.ColumnHeadersDefaultCellStyle.ForeColor = StudioTheme.Text;
            warning.ForeColor = result.HasIncomplete || retryError != null ? StudioTheme.Error : StudioTheme.Muted;
            Action wrap = () => { summary.MaximumSize = warning.MaximumSize = new Size(Math.Max(260, root.ClientSize.Width - 36), 0); };
            SizeChanged += (s, e) => wrap(); wrap();
        }

        internal static string BuildReport(LibraryBundleImportResult result, string retryError)
        {
            var text = new StringBuilder("Результат импорта библиотеки Pianino\r\n");
            text.AppendLine("Добавлено: " + result.Added + "; уже было: " + result.Existing + "; новых подборок: " + result.Collections);
            if (!string.IsNullOrEmpty(retryError)) text.AppendLine(retryError);
            text.AppendLine();
            foreach (var item in result.Items) text.AppendLine(item.Title + " — " + item.MusicStatus + "; " + item.AppearanceStatus);
            foreach (var name in result.CollectionNames) text.AppendLine("Подборка «" + name + "» — "
                + (result.CollectionsPending ? result.CollectionWarning : "состав объединён"));
            return text.ToString();
        }
    }
}
