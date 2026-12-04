using System;
using System.Drawing;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private const string StableGameInputCaption3161 = "Подготовить к игре";
        private const string StableGameInputModeCaption3161 = "Разрешить замедление";
        private const string StableGameRegistrationHelp3161 = "Длительность нажатия влияет на регистрацию клавиши; длительность звука задаёт игра.";
        private const string OptionalSlowdownHelp3162 = "«Разрешить замедление» допускает более длинное исполнение: дополнительные паузы при отправке возможны даже с ручными таймингами и начальным темпом 100%.";
        private bool preparingStableGameInput3161;
        private Button studioPrepareGameButton3175;
        private Func<CancellationToken, Task<KeyboardTimingAnalysis>> stableGameInputAnalyzer3161
            = token => Autoplayer.AnalyzeKeyboardTimingAsync(token);

        private Button CreateStableGameInputButton3161(string name)
        {
            var button = new StudioButton { Name = name, Text = StableGameInputCaption3161,
                WrapCaption = true, AutoSize = true, MinimumSize = new Size(150, 40),
                AccessibleDescription = "Проверить партию и предложить подготовку; изменения применяются после подтверждения варианта" };
            button.Click += async (s, e) =>
            {
                if (preparingStableGameInput3161 || IsDocumentBusy()) return;
                button.Enabled = false;
                try { await GuardWorkbenchAsync(PrepareStableGameInput3161Async); }
                finally
                {
                    if (!button.IsDisposed && !isClosing)
                    {
                        if (ReferenceEquals(button, studioPrepareGameButton3175)) SetDocumentBusyControls();
                        else button.Enabled = !IsDocumentBusy();
                    }
                }
            };
            return button;
        }

        // Preparation keeps the selected playback policy. The reviewed document
        // can propose a lower tempo; only its explicit Apply action commits it.
        private async Task PrepareStableGameInput3161Async()
        {
            if (preparingStableGameInput3161 || IsDocumentBusy() || isClosing || IsDisposed) return;
            var execution = settingsSections311.FirstOrDefault(section => section.Id == "execution");
            if (execution != null && execution.Dirty)
            {
                OpenSettingsSection311("execution");
                SetSettingsStatus311("Примените или отмените изменения раздела, затем повторите подготовку к игре.", false);
                return;
            }
            preparingStableGameInput3161 = true;
            try
            {
                if (!await FlushEditorAsync() || IsDocumentBusy() || isClosing || IsDisposed) return;
                displayedTimingAnalysis = null;
                RefreshTimingModeHint(); RefreshOutputSummary(); RefreshDeviceTimingFields();
                SetDocumentBusyControls();
                if (!Autoplayer.HasPlayableSong)
                {
                    SetGameDeliveryStatus3161("Откройте композицию, чтобы проверить подготовку к игре.", false);
                    return;
                }
                long revision = Autoplayer.CurrentDocumentRevision;
                await RunReadOnlyOperationAsync(async token =>
                {
                    try
                    {
                        TimingAnalysisLabel.Text = "Проверяю партию с текущими настройками…";
                        SetGameDeliveryStatus3161("Проверяю подготовку к игре. Игра начнётся только после отдельного запуска.", false);
                        var analysis = await stableGameInputAnalyzer3161(token);
                        token.ThrowIfCancellationRequested();
                        if (isClosing || IsDisposed || revision != Autoplayer.CurrentDocumentRevision)
                            throw new OperationCanceledException("Композиция изменилась во время подготовки.");
                        ShowTimingAnalysis(analysis);
                        // First-run guidance overlays the composition card until
                        // the first playback. Preparation must reveal its tempo
                        // before that playback; this does not dismiss saved help.
                        CollapseStudioGuide39();
                        SetGameDeliveryStatus3161("Подготовка к игре: "
                            + (analysis.PlaybackMode == KeyboardPlaybackMode.ReliableInput ? "начальный темп " : "темп ")
                            + analysis.EffectiveTempoPercent.ToString("0.##")
                            + "%. " + (analysis.IsOverloaded ? "Для этой партии остаётся перегрузка. Проверьте дорожки и темп."
                                : "Подготовка завершена. Для отправки нажмите «Играть в игре»."), analysis.IsOverloaded);
                        await OfferKeyboardArrangement3175Async(analysis, revision, token);
                    }
                    catch (OperationCanceledException)
                    {
                        if (!isClosing && !IsDisposed && revision == Autoplayer.CurrentDocumentRevision)
                        { RefreshTimingModeHint(); SetGameDeliveryStatus3161("Подготовка к игре отменена. Настройки и композиция сохранены.", false); }
                    }
                    catch (Exception error)
                    {
                        if (!isClosing && !IsDisposed && revision == Autoplayer.CurrentDocumentRevision)
                        {
                            TimingAnalysisLabel.Text = "Не удалось подготовить партию к игре: " + error.Message;
                            TimingAnalysisLabel.ForeColor = StudioTheme.Error;
                            SetGameDeliveryStatus3161(TimingAnalysisLabel.Text, true);
                        }
                    }
                }, SetGameDeliveryStatus3161);
            }
            finally
            {
                preparingStableGameInput3161 = false;
                if (!isClosing && !IsDisposed) SetDocumentBusyControls();
            }
        }

        private void SetGameDeliveryStatus3161(string message, bool error)
        {
            SetPlaylistStatus(message, error);
            if (currentSettingsSection311 != null && currentSettingsSection311.Id == "execution")
                SetSettingsStatus311(message, error);
        }
    }
}
