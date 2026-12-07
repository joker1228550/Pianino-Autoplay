using System;
using System.Diagnostics;
using System.Net.NetworkInformation;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.Core.Updates;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private AutomaticUpdateCoordinator automaticUpdates;
        private Task automaticUpdateBackgroundTask = Task.CompletedTask;
        private Task recognitionMaintenance3176 = Task.CompletedTask;
        private UpdateNoticeBar3122 automaticUpdateNotice3122;
        private NetworkAvailabilityChangedEventHandler automaticUpdateNetworkHandler;

        private void InitializeAutomaticUpdates()
        {
            automaticUpdates = new AutomaticUpdateCoordinator(Application.StartupPath, UpdateLauncher.WorkDirectory, GetType().Assembly.GetName().Version,
                downloadDirectory: WorkspaceStorage.Current.UpdateCache, acquireDownloadLease: ApplicationCacheStorage311.AcquireLease);
            InitializeAutomaticUpdateNotice3122();
            automaticUpdates.StatusChanged += (sender, args) => PostToUi(RefreshAutomaticUpdateNotice3122);
            Shown += (sender, args) =>
            {
                // Shown follows main-window construction and profile/session restoration.
                // Program's intentional usage warning has already been accepted.
                UpdateStartup.ConfirmHealthy(Application.StartupPath);
                RefreshAutomaticUpdateNotice3122();
                automaticUpdateBackgroundTask = RunAutomaticUpdatesSafelyAsync();
                recognitionMaintenance3176 = RunRecognitionMaintenance3176Async();
            };
            automaticUpdateNetworkHandler = (sender, args) =>
            {
                if (args.IsAvailable) PostToUi(() => automaticUpdates.RequestBackgroundCheck());
            };
            try { NetworkChange.NetworkAvailabilityChanged += automaticUpdateNetworkHandler; }
            catch (Exception error) { Trace.TraceWarning("Update network notification unavailable: " + error.Message); }
            FormClosed += (sender, args) =>
            {
                try { NetworkChange.NetworkAvailabilityChanged -= automaticUpdateNetworkHandler; } catch { }
                automaticUpdates.Dispose();
            };
        }

        private async Task RunRecognitionMaintenance3176Async()
        {
            try
            {
                var paths = WorkspaceStorage.Current;
                var token = lifetimeCancellation.Token;
                // Main-window restoration and the author warning finish before
                // maintenance. Hashing and file deletion never run on the UI.
                for (int attempt = 0; attempt < 4; attempt++)
                {
                    await Task.Delay(TimeSpan.FromSeconds(15), token);
                    if (IsDocumentBusy() || editorPreparationPending) continue;
                    var result = await Task.Run(() => RecognitionRuntimeMaintenance3176.Clean(paths, token), token);
                    if (result.InUse > 0) continue;
                    await RecognitionStorage3175.CleanAsync(paths, token);
                    break;
                }
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { Trace.TraceWarning("Recognition maintenance: " + error.Message); }
        }

        private async Task RunAutomaticUpdatesSafelyAsync()
        {
            try
            {
                // The worker starts discovery first and schedules serialized
                // housekeeping afterwards. An old cache cannot delay this check.
                await automaticUpdates.RunBackgroundAsync(() => !IsDocumentBusy() && !editorPreparationPending && Array.TrueForAll(OwnedForms, form => form is UpdateForm),
                    lifetimeCancellation.Token);
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { Trace.TraceWarning("Background update: " + error.Message); }
        }

        private void InitializeAutomaticUpdateNotice3122()
        {
            if (studioFrame == null) return;
            automaticUpdateNotice3122 = new UpdateNoticeBar3122();
            var row = new RowStyle(SizeType.Absolute, 0);
            studioFrame.SuspendLayout();
            try
            {
                // Keep the existing header/content indices stable. This row is
                // visible in every section and never steals playback focus.
                studioFrame.RowCount = 3; studioFrame.RowStyles.Add(row);
                studioFrame.Controls.Add(automaticUpdateNotice3122, 0, 2);
                studioFrame.SetColumnSpan(automaticUpdateNotice3122, 2);
            }
            finally { studioFrame.ResumeLayout(true); }
            automaticUpdateNotice3122.ContentHeightChanged += (sender, args) =>
            {
                if (NeonShellReady3180) { ArrangeNeonStudio3180(); return; }
                int height = automaticUpdateNotice3122.NoticeVisible ? automaticUpdateNotice3122.ContentHeight : 0;
                if (row.Height != height) { row.Height = height; studioFrame.PerformLayout(); }
            };
            automaticUpdateNotice3122.OpenRequested += async (sender, args) =>
            {
                try { await OpenUpdateManagerAsync(); }
                catch (Exception error) { Trace.TraceWarning("Opening updates: " + error.Message); }
            };
            studioStateTimer.Tick += (sender, args) => automaticUpdateNotice3122.SetActionEnabled(!IsDocumentBusy() && !editorPreparationPending);
        }

        private void RefreshAutomaticUpdateNotice3122()
        {
            if (automaticUpdateNotice3122 == null || isClosing || IsDisposed) return;
            string text = null;
            if (automaticUpdates.Settings.Mode != AutomaticUpdateMode.Off)
            {
                if (automaticUpdates.Available != null)
                {
                    string version = automaticUpdates.Available.Version;
                    if (automaticUpdates.PreparedUpdate != null)
                        text = "Обновление " + version + " готово. " + (automaticUpdates.Settings.Mode == AutomaticUpdateMode.Automatic
                            ? "Установится при следующем запуске. Можно перезапустить приложение из окна обновлений."
                            : "Откройте обновления, чтобы установить новую версию.");
                    else if (automaticUpdates.Settings.Mode == AutomaticUpdateMode.NotifyOnly)
                        text = "Доступна версия " + version + ". Откройте обновления, чтобы посмотреть изменения и установить её.";
                    else if (automaticUpdates.IsBusy)
                        text = "Доступна версия " + version + ". " + (automaticUpdates.Status.Contains("после окончания")
                            ? "Подготовка продолжится после окончания текущей работы."
                            : "Обновление загружается и проверяется в фоне" + (automaticUpdates.Percent > 0 ? ": " + automaticUpdates.Percent + "%." : "."));
                    else text = "Доступна версия " + version + ". Откройте обновления, чтобы завершить загрузку и установку.";
                }
                else if (automaticUpdates.IsBusy) text = "Проверяю обновления…";
                else if (!string.IsNullOrWhiteSpace(automaticUpdates.LastCheckError))
                    text = "Не удалось проверить обновления. Можно продолжить работу и повторить проверку в окне обновлений.";
            }
            automaticUpdateNotice3122.Present(text, !IsDocumentBusy() && !editorPreparationPending);
        }

        private async Task StopAutomaticUpdatesAsync()
        {
            if (automaticUpdates == null) return;
            automaticUpdates.Dispose();
            try { await automaticUpdateBackgroundTask; }
            catch (OperationCanceledException) { }
        }
    }
}
