using System;
using System.Collections.Generic;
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
    internal sealed class StorageForm : DarkUI.Forms.DarkForm
    {
        internal const string BrowserCacheId = "browser-cache";
        private readonly WorkspaceStoragePaths paths;
        private readonly Func<CancellationToken, Task<StorageUsageItem>> measureBrowserCache;
        private readonly Func<CancellationToken, Task<StorageCleanupResult>> clearBrowserCache;
        private readonly Func<string[], Task> cachesChanged;
        private readonly ListView usage, protectedUsage;
        private readonly TextBox location, resultDetails;
        private readonly Label totals;
        private readonly Button refreshButton, clearButton, clearAllButton, stopButton, closeButton;
        private StorageUsageItem[] measured = new StorageUsageItem[0];
        private CancellationTokenSource cancellation;
        private bool closeAfterCancellation, filling;
        private readonly Button detailsToggle3174;
        private readonly Panel advanced3174;
        private readonly Label simpleTotals3174;

        internal StorageForm(WorkspaceStoragePaths paths,
            Func<CancellationToken, Task<StorageUsageItem>> measureBrowserCache = null,
            Func<CancellationToken, Task<StorageCleanupResult>> clearBrowserCache = null,
            Func<string[], Task> cachesChanged = null)
        {
            this.paths = paths ?? throw new ArgumentNullException(nameof(paths));
            this.measureBrowserCache = measureBrowserCache;
            this.clearBrowserCache = clearBrowserCache;
            this.cachesChanged = cachesChanged;
            Name = "StorageForm"; Text = "Очистить лишнее";
            StartPosition = FormStartPosition.CenterParent;
            AutoScaleMode = AutoScaleMode.Dpi; AutoScaleDimensions = new SizeF(96, 96);
            MinimumSize = new Size(560, 400); ClientSize = new Size(760, 500);
            var layout = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 1, RowCount = 3, Padding = new Padding(14) };
            layout.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            layout.RowStyles.Add(new RowStyle(SizeType.AutoSize)); layout.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            layout.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            var intro = new Label { Name = "StorageSummary3174", AutoSize = true, Dock = DockStyle.Top, Margin = new Padding(0, 0, 0, 10),
                Text = "Удаляются только временные файлы. Готовые MIDI, записи звука, незавершённый анализ и настройки сохраняются. Занятые файлы будут пропущены." };
            layout.Controls.Add(intro, 0, 0);
            var scroll = new DiagnosticScrollPanel3174 { Name = "StorageScroll3174", Dock = DockStyle.Fill, AutoScroll = true, Margin = Padding.Empty };
            var body = new TableLayoutPanel { Dock = DockStyle.Top, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, ColumnCount = 1, RowCount = 4, Margin = Padding.Empty };
            body.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            for (int i = 0; i < 4; i++) body.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            simpleTotals3174 = new Label { Name = "StorageSimpleTotals3174", AutoSize = true, Dock = DockStyle.Top, Text = "Подсчитываю временные файлы…", Margin = new Padding(0, 6, 0, 10) };
            resultDetails = new TextBox { Name = "StorageOperationResult", Dock = DockStyle.Top, Height = 100, Multiline = true, ReadOnly = true,
                WordWrap = true, ScrollBars = ScrollBars.Vertical, AccessibleName = "Результат очистки" };
            detailsToggle3174 = new StudioButton { Name = "StorageDetailsToggle3174", Text = "Подробности ▸", AutoSize = true, Margin = new Padding(0, 8, 0, 5) };
            advanced3174 = new Panel { Name = "StorageAdvanced3174", Dock = DockStyle.Top, AutoSize = true, Visible = false };
            var technical = new TableLayoutPanel { Dock = DockStyle.Top, AutoSize = true, ColumnCount = 1, RowCount = 6, Margin = Padding.Empty };
            technical.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            for (int i = 0; i < 6; i++) technical.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            var rootPath = new TextBox { Name = "StorageCacheRoot", Text = paths.CacheRoot, ReadOnly = true, Dock = DockStyle.Top,
                AccessibleName = "Папка временных файлов рядом с программой" };
            totals = new Label { Name = "StorageTotals", AutoSize = true, Dock = DockStyle.Top, Text = "Подсчёт размеров…" };
            usage = MakeList("StorageCacheCategories", true);
            usage.Columns.Add("Кэш", 240); usage.Columns.Add("Размер", 100, HorizontalAlignment.Right); usage.Columns.Add("Лимит / порог", 150, HorizontalAlignment.Right);
            protectedUsage = MakeList("StorageProtectedData", false);
            protectedUsage.Columns.Add("Сохраняются", 210); protectedUsage.Columns.Add("Размер", 100, HorizontalAlignment.Right);
            var lists = new TableLayoutPanel { Dock = DockStyle.Top, Height = 360, ColumnCount = 1, RowCount = 2, Margin = Padding.Empty };
            lists.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100)); lists.RowStyles.Add(new RowStyle(SizeType.Percent, 50)); lists.RowStyles.Add(new RowStyle(SizeType.Percent, 50));
            lists.Controls.Add(ListPanel("Временные файлы", usage, "Отметьте категории, если нужна выборочная очистка."), 0, 0);
            lists.Controls.Add(ListPanel("Сохраняемые данные", protectedUsage, "Эти данные не удаляются кнопкой очистки кэша."), 0, 1);
            location = new TextBox { Name = "StorageSelectedDetails", Dock = DockStyle.Top, Height = 86, Multiline = true, ReadOnly = true,
                WordWrap = true, ScrollBars = ScrollBars.Vertical, AccessibleName = "Описание выбранной категории" };
            refreshButton = MakeButton("Обновить сведения"); clearButton = MakeButton("Очистить выбранное");
            var detailedActions = ActionRow3174(refreshButton, clearButton);
            technical.Controls.Add(rootPath, 0, 0); technical.Controls.Add(totals, 0, 1); technical.Controls.Add(lists, 0, 2);
            technical.Controls.Add(location, 0, 3); technical.Controls.Add(detailedActions, 0, 4);
            advanced3174.Controls.Add(technical);
            body.Controls.Add(simpleTotals3174, 0, 0); body.Controls.Add(resultDetails, 0, 1); body.Controls.Add(detailsToggle3174, 0, 2); body.Controls.Add(advanced3174, 0, 3);
            scroll.Controls.Add(body); layout.Controls.Add(scroll, 0, 1);
            clearAllButton = MakeButton("Очистить лишнее"); clearAllButton.Name = "StorageClear3174";
            stopButton = MakeButton("Остановить"); stopButton.Name = "StorageStop3174";
            closeButton = MakeButton("Закрыть"); closeButton.Name = "StorageClose3174";
            layout.Controls.Add(ActionRow3174(clearAllButton, stopButton, closeButton), 0, 2); Controls.Add(layout);
            StudioTheme.Apply(this); StudioTheme.Primary(clearAllButton);
            rootPath.Font = location.Font = resultDetails.Font = StudioTheme.BodyFont;
            usage.BackColor = protectedUsage.BackColor = StudioTheme.Input;
            Action wrap = () =>
            {
                int width = Math.Max(180, scroll.ClientSize.Width - SystemInformation.VerticalScrollBarWidth - 6);
                body.MaximumSize = new Size(width, 0); body.Width = width;
                simpleTotals3174.MaximumSize = totals.MaximumSize = new Size(width - 6, 0);
                intro.MaximumSize = new Size(Math.Max(180, layout.ClientSize.Width - layout.Padding.Horizontal - 6), 0);
            };
            scroll.SizeChanged += (sender, args) => wrap(); layout.SizeChanged += (sender, args) => wrap();
            detailsToggle3174.Click += (sender, args) =>
            { advanced3174.Visible = !advanced3174.Visible; detailsToggle3174.Text = advanced3174.Visible ? "Скрыть подробности ▾" : "Подробности ▸"; wrap(); FitColumns(); };
            usage.ItemCheck += (sender, args) =>
            {
                if (!filling && (usage.Items[args.Index].Tag as StorageUsageItem)?.CanClear != true) args.NewValue = CheckState.Unchecked;
            };
            usage.ItemChecked += (sender, args) => { if (!filling) UpdateActions(); };
            usage.SelectedIndexChanged += (sender, args) => ShowSelectedDetails(usage);
            protectedUsage.SelectedIndexChanged += (sender, args) => ShowSelectedDetails(protectedUsage);
            usage.Resize += (sender, args) => FitColumns(); protectedUsage.Resize += (sender, args) => FitColumns();
            Shown += async (sender, args) =>
            { ActiveControl = closeButton; scroll.AutoScrollPosition = Point.Empty; wrap(); FitColumns(); await RunAsync(RefreshUsageAsync); };
            refreshButton.Click += async (sender, args) => await RunAsync(RefreshUsageAsync);
            clearButton.Click += async (sender, args) => await RunAsync(token => ClearAsync(false, token));
            clearAllButton.Click += async (sender, args) => await RunAsync(token => ClearAsync(true, token));
            stopButton.Click += (sender, args) => cancellation?.Cancel(); closeButton.Click += (sender, args) => Close();
            CancelButton = closeButton;
            SetResult("Очистка не останавливает анализ и не удаляет ваши композиции.", false); UpdateActions();
        }

        private static FlowLayoutPanel ActionRow3174(params Button[] controls)
        {
            var row = new FlowLayoutPanel { Dock = DockStyle.Top, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, WrapContents = true, Margin = Padding.Empty };
            foreach (var button in controls) { button.Dock = DockStyle.None; button.AutoSize = true; row.Controls.Add(button); }
            return row;
        }

        private static ListView MakeList(string name, bool checkBoxes)
        {
            return new ListView { Name = name, Dock = DockStyle.Fill, View = View.Details, FullRowSelect = true,
                HideSelection = false, CheckBoxes = checkBoxes, MultiSelect = false, ShowItemToolTips = true,
                AccessibleName = checkBoxes ? "Категории кэша для очистки" : "Защищённые данные пользователя", BorderStyle = BorderStyle.FixedSingle };
        }

        private static TableLayoutPanel ListPanel(string heading, ListView list, string description)
        {
            var panel = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 1, RowCount = 3, Padding = Padding.Empty, Margin = new Padding(3, 0, 3, 6) };
            panel.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            panel.RowStyles.Add(new RowStyle(SizeType.AutoSize)); panel.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); panel.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            panel.Controls.Add(new Label { AutoSize = true, Dock = DockStyle.Top, Text = heading, Margin = new Padding(0, 0, 0, 6) }, 0, 0);
            panel.Controls.Add(list, 0, 1);
            var note = new Label { AutoSize = true, Dock = DockStyle.Top, Text = description, Margin = new Padding(0, 6, 0, 0) };
            panel.Controls.Add(note, 0, 2); panel.Resize += (sender, args) => note.MaximumSize = new Size(Math.Max(1, panel.ClientSize.Width - 6), 0);
            return panel;
        }

        private static Button MakeButton(string text)
        { return new StudioButton { Text = text, Dock = DockStyle.Fill, Margin = new Padding(3), MinimumSize = new Size(0, 38) }; }

        private void FitColumns()
        {
            if (usage == null || protectedUsage == null) return;
            int size = Math.Max(90, TextRenderer.MeasureText("9999,9 МБ", StudioTheme.BodyFont).Width + 14);
            int limit = Math.Max(125, TextRenderer.MeasureText("Авто: 256,0 МБ", StudioTheme.BodyFont).Width + 18);
            int extra = SystemInformation.VerticalScrollBarWidth + 8;
            usage.Columns[1].Width = size; usage.Columns[2].Width = limit;
            usage.Columns[0].Width = Math.Max(100, usage.ClientSize.Width - size - limit - extra);
            protectedUsage.Columns[1].Width = size;
            protectedUsage.Columns[0].Width = Math.Max(90, protectedUsage.ClientSize.Width - size - extra);
        }

        private void ShowSelectedDetails(ListView source)
        {
            if (filling || source.SelectedItems.Count == 0) return;
            var item = (StorageUsageItem)source.SelectedItems[0].Tag;
            location.Text = item.Name + " · " + (item.Estimated ? "оценка памяти" : item.Files + " файлов") +
                (item.LimitBytes.HasValue ? (item.Id == BrowserCacheId ? " · автоочистка при " : " · предел кэша ") + WorkspaceStorage.SizeText(item.LimitBytes.Value) : "") +
                "\r\n" + (item.Description ?? (item.CanClear ? "Данные будут восстановлены по мере использования." : "Очистка кэша сохраняет эту категорию.")) +
                "\r\n" + item.Path + (string.IsNullOrWhiteSpace(item.Error) ? "" : "\r\nНе удалось учесть всё: " + item.Error);
        }

        private void OpenDirectory(string path)
        {
            try
            {
                if (!Directory.Exists(path))
                { SetResult("Папка Cache ещё не создана. Она появится при первом сохранении кэша: " + path, false); return; }
                Process.Start(new ProcessStartInfo(path) { UseShellExecute = true });
            }
            catch (Exception error) { SetResult("Папка не открыта: " + error.Message, true); }
        }

        private async Task RefreshUsageAsync(CancellationToken token)
        {
            SetResult("Подсчёт размеров файлов…", false);
            string[] selected = usage.Items.Count == 0 ? null : usage.CheckedItems.Cast<ListViewItem>().Select(item => ((StorageUsageItem)item.Tag).Id).ToArray();
            string selectedId = usage.SelectedItems.Count == 0 ? null : ((StorageUsageItem)usage.SelectedItems[0].Tag).Id;
            long preparationBytes = MidiImporter.PreparationCacheEstimatedBytes;
            Task<StorageUsageItem[]> disk = Task.Run(() => WorkspaceStorage.Measure(paths, preparationBytes, token), token);
            Task<StorageUsageItem> browser = MeasureBrowserAsync(token);
            await Task.WhenAll(disk, browser); token.ThrowIfCancellationRequested();
            measured = disk.Result.Where(item => item.Id != BrowserCacheId).Concat(browser.Result == null ? new StorageUsageItem[0] : new[] { browser.Result }).ToArray();
            filling = true; usage.BeginUpdate(); protectedUsage.BeginUpdate();
            try
            {
                usage.Items.Clear(); protectedUsage.Items.Clear();
                foreach (var item in measured)
                {
                    var row = new ListViewItem(item.Name) { Tag = item, ToolTipText = item.Description ?? item.Path };
                    row.SubItems.Add((item.Estimated ? "≈ " : "") + WorkspaceStorage.SizeText(item.Bytes));
                    if (item.CanClear)
                    {
                        row.SubItems.Add(item.LimitBytes.HasValue ? (item.Id == BrowserCacheId ? "Авто: " : "") + WorkspaceStorage.SizeText(item.LimitBytes.Value) : "—");
                        row.Checked = selected == null || selected.Contains(item.Id);
                        usage.Items.Add(row); row.Selected = item.Id == selectedId;
                    }
                    else protectedUsage.Items.Add(row);
                    if (!string.IsNullOrWhiteSpace(item.Error)) { row.ForeColor = StudioTheme.Error; row.ToolTipText = item.Error; }
                }
                if (usage.Items.Count > 0 && usage.SelectedItems.Count == 0) usage.Items[0].Selected = true;
            }
            finally { usage.EndUpdate(); protectedUsage.EndUpdate(); filling = false; }
            FitColumns(); ShowSelectedDetails(usage);
            long bytes = measured.Where(item => item.CanClear && !item.Estimated).Sum(item => item.Bytes);
            long memory = measured.Where(item => item.CanClear && item.Estimated).Sum(item => item.Bytes);
            int skipped = measured.Sum(item => item.Skipped);
            string[] recognitionSizes = measured.Where(item => item.Id.StartsWith("recognition-", StringComparison.Ordinal)
                    && item.Bytes > 0 && !item.CanClear)
                .Select(item => item.Name + ": " + WorkspaceStorage.SizeText(item.Bytes)).ToArray();
            simpleTotals3174.Text = "Можно очистить: " + WorkspaceStorage.SizeText(bytes) + "."
                + (recognitionSizes.Length == 0 ? "" : "\n\nРаспознавание — что занимает место:\n" + string.Join("\n", recognitionSizes))
                + "\n\nДействующие модели и компоненты используются всеми песнями и сохраняются. Очистка удаляет только проверенные лишние файлы и старые дубли.";
            totals.Text = "Временные файлы на диске: " + WorkspaceStorage.SizeText(bytes) + " · подготовка в памяти: ≈ " + WorkspaceStorage.SizeText(memory);
            var errors = measured.Where(item => !string.IsNullOrWhiteSpace(item.Error)).Select(item => item.Name + ": " + item.Error).ToArray();
            SetResult("Подсчёт завершён." + (skipped > 0 ? " Пропущены недоступные файлы и ссылки: " + skipped + "." : "") +
                (errors.Length == 0 ? " Для удаления временных файлов нажмите «Очистить лишнее»." : "\r\n" + string.Join("\r\n", errors)), errors.Length > 0);
            UpdateActions();
        }

        private async Task<StorageUsageItem> MeasureBrowserAsync(CancellationToken token)
        {
            if (measureBrowserCache == null) return null;
            try
            {
                var item = await measureBrowserCache(token);
                if (item != null) { item.Id = BrowserCacheId; item.CanClear = clearBrowserCache != null; }
                return item;
            }
            catch (OperationCanceledException) { throw; }
            catch (Exception error)
            {
                return new StorageUsageItem { Id = BrowserCacheId, Name = "Кэш браузера", Path = paths.CacheRoot,
                    CanClear = clearBrowserCache != null, Skipped = 1, Error = error.Message,
                    Description = "Размер не определён. Очистка сохраняет вход на сайты и данные профиля браузера." };
            }
        }

        private async Task ClearAsync(bool all, CancellationToken token)
        {
            string[] selected = all ? measured.Where(item => item.CanClear).Select(item => item.Id).ToArray()
                : usage.CheckedItems.Cast<ListViewItem>().Select(item => ((StorageUsageItem)item.Tag).Id).ToArray();
            if (selected.Length == 0) { SetResult("Отметьте категории кэша для очистки.", false); return; }
            SetResult(all ? "Очистка временных файлов…" : "Очистка выбранных категорий…", false);
            var result = new StorageCleanupResult();
            var changed = new List<string>();
            string[] diskCategories = selected.Where(id => id != BrowserCacheId).ToArray();
            if (diskCategories.Length > 0)
            {
                var disk = await Task.Run(() => WorkspaceStorage.ClearCaches(paths, diskCategories, token), token);
                MergeResult(result, disk);
                if (disk.Files > 0 || (!disk.Cancelled && disk.Skipped == 0)) changed.AddRange(diskCategories);
            }
            if (selected.Contains(BrowserCacheId) && clearBrowserCache != null && !token.IsCancellationRequested && !result.Cancelled)
            {
                try
                {
                    var browser = await clearBrowserCache(token); MergeResult(result, browser);
                    if (browser != null && (browser.Files > 0 || (!browser.Cancelled && browser.Skipped == 0 && browser.InUse == 0))) changed.Add(BrowserCacheId);
                }
                catch (OperationCanceledException) { result.Cancelled = true; }
                catch (Exception error) { AppendError(result, "Кэш браузера: " + error.Message); result.Skipped++; }
            }
            if (token.IsCancellationRequested) result.Cancelled = true;
            if (cachesChanged != null && changed.Count > 0)
            {
                try { await cachesChanged(changed.Distinct().ToArray()); }
                catch (Exception error) { AppendError(result, "Файлы обработаны, но представление кэша не обновилось: " + error.Message); }
            }
            bool recounted = false;
            if (!result.Cancelled)
            {
                try { await RefreshUsageAsync(token); recounted = true; }
                catch (OperationCanceledException) { result.Cancelled = true; }
                catch (Exception error) { AppendError(result, "Не удалось пересчитать остаток: " + error.Message); }
            }
            if (!recounted) totals.Text = (result.Cancelled ? "Очистка остановлена." : "Не удалось пересчитать остаток.")
                + " Для актуальных размеров нажмите «Обновить».";
            SetResult(DescribeResult(result), (result.Errors ?? new string[0]).Length > 0);
        }

        private static void MergeResult(StorageCleanupResult total, StorageCleanupResult part)
        {
            if (part == null) return;
            total.Files += part.Files; total.Bytes += part.Bytes; total.Skipped += part.Skipped;
            total.InUse += part.InUse; total.LinksSkipped += part.LinksSkipped; total.Cancelled |= part.Cancelled;
            total.ProtectedRecognitionJobs += part.ProtectedRecognitionJobs;
            total.Errors = (total.Errors ?? new string[0]).Concat(part.Errors ?? new string[0]).ToArray();
        }

        private static void AppendError(StorageCleanupResult result, string error)
        { result.Errors = (result.Errors ?? new string[0]).Concat(new[] { error }).ToArray(); }

        internal static string DescribeResult(StorageCleanupResult result)
        {
            string[] errors = result.Errors ?? new string[0];
            return (result.Cancelled ? "Очистка остановлена." : result.Skipped > 0 || result.InUse > 0 || errors.Length > 0 ? "Очистка выполнена частично." : "Очистка завершена.") +
                " Удалено файлов: " + result.Files + " · освобождено " + WorkspaceStorage.SizeText(result.Bytes) +
                "\r\nПропущено: " + result.Skipped + " · заняты: " + result.InUse + " · ссылки: " + result.LinksSkipped +
                (result.InUse > 0 ? ". Занятые данные можно очистить после завершения текущей работы." : "") +
                (result.ProtectedRecognitionJobs > 0 ? "\r\nСохранены задачи распознавания: " + result.ProtectedRecognitionJobs
                    + " — незавершённые, используемые или требующие проверки." : "") +
                (errors.Length == 0 ? "" : "\r\n" + string.Join("\r\n", errors)) +
                (result.Cancelled ? "\r\nУже удалённые файлы остаются очищенными. Нажмите «Обновить», чтобы пересчитать остаток." : "");
        }

        private void SetResult(string text, bool error)
        {
            if (IsDisposed || resultDetails.IsDisposed) return;
            resultDetails.Text = text; resultDetails.ForeColor = error ? StudioTheme.Error : StudioTheme.Text;
        }

        private void UpdateActions()
        {
            bool idle = cancellation == null;
            refreshButton.Enabled = idle;
            clearButton.Enabled = idle && usage.CheckedItems.Count > 0;
            clearAllButton.Enabled = idle && measured.Any(item => item.CanClear);
            usage.Enabled = protectedUsage.Enabled = idle;
            stopButton.Enabled = !idle; stopButton.Visible = !idle;
        }

        private async Task RunAsync(Func<CancellationToken, Task> action)
        {
            if (cancellation != null) return;
            var active = new CancellationTokenSource(); cancellation = active; UpdateActions();
            try { await action(active.Token); }
            catch (OperationCanceledException) { SetResult("Операция остановлена. Нажмите «Обновить», чтобы пересчитать размеры.", false); }
            catch (Exception error) { SetResult("Операция не завершена: " + error.Message, true); }
            finally
            {
                cancellation = null; active.Dispose();
                if (!IsDisposed)
                {
                    UpdateActions();
                    if (closeAfterCancellation && IsHandleCreated) BeginInvoke(new Action(Close));
                }
            }
        }

        protected override void OnFormClosing(FormClosingEventArgs args)
        {
            if (cancellation != null)
            { args.Cancel = true; closeAfterCancellation = true; cancellation.Cancel(); SetResult("Остановка операции…", false); }
            base.OnFormClosing(args);
        }
    }
}
