using System;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private Keys pauseKey;
        private readonly StudioButton studioPauseButton31710 = new StudioButton { Name = "StudioPause31710",
            Text = "Пауза", ReservedCaptions = new[] { "Пауза", "Продолжить", "Переход в игру…" },
            AccessibleName = "Пауза или продолжение текущей композиции" };
        private readonly System.Windows.Forms.Timer gamePauseTimer31710 = new System.Windows.Forms.Timer { Interval = 100 };
        private bool gamePauseResumePending31710;
        private IntPtr gamePauseTarget31710;
        private uint gamePauseTargetProcess31710;
        private Keys gamePauseTooltipKey31710;

        private void InitializeGamePause31710()
        {
            studioPauseButton31710.Click += async (sender, args) =>
            {
                try { await ToggleActivePause31710Async(CapturePauseOwner31710()); }
                catch (Exception error) { if (!isClosing) SetPlaylistStatus("Не удалось переключить паузу: " + error.Message, true); }
            };
            gamePauseTimer31710.Tick += (sender, args) => RefreshGamePauseControls31710();
            gamePauseTimer31710.Start();
            Disposed += (sender, args) => { gamePauseTimer31710.Stop(); gamePauseTimer31710.Dispose(); };
            RefreshGamePauseControls31710();
        }

        // Atomic reference reads only; this method also runs on the hook thread.
        private object CapturePauseOwner31710()
        {
            object manual = ManualPianoSessionIdentity31710;
            if (manual != null) return manual;
            PlaybackEngine game = Autoplayer.ActiveTransport31710;
            if (game != null) return game;
            object local = Volatile.Read(ref localPreviewCancellation);
            return local ?? Volatile.Read(ref songRecognitionPreviewCancellation3170);
        }

        private bool CanKeepGamePause3183(IntPtr target, uint process)
        {
            return studioTransportAllowed && !isClosing && target != IntPtr.Zero && process != 0
                && process != PlaybackWindows.CurrentProcessId && PlaybackWindows.IsUsableWindow(target)
                && PlaybackWindows.GetProcessId(target) == process;
        }

        private async Task ToggleActivePause31710Async(object acceptedOwner)
        {
            if (acceptedOwner == null || !ReferenceEquals(acceptedOwner, CapturePauseOwner31710())
                || isClosing || gamePauseResumePending31710) return;
            if (ReferenceEquals(acceptedOwner, ManualPianoSessionIdentity31710))
            { await ToggleManualPianoPause31710Async(); RefreshGamePauseControls31710(); return; }
            if (ReferenceEquals(acceptedOwner, Volatile.Read(ref songRecognitionPreviewCancellation3170)))
            { await ToggleSongRecognitionPreview3172Async(); RefreshGamePauseControls31710(); return; }
            var engine = acceptedOwner as PlaybackEngine;
            if (engine == null)
            { await ToggleLocalPreviewPauseAsync(); RefreshGamePauseControls31710(); return; }
            if (!engine.IsPaused31710)
            {
                engine.RequestPause31710(); RefreshGamePauseControls31710();
                SetPlaylistStatus("Пауза. Текущие клавиши отпущены; " + pauseKey + " продолжит с этой позиции.", false);
                return;
            }
            var cancellation = playbackCancellation;
            if (cancellation == null) return;
            gamePauseResumePending31710 = true; RefreshGamePauseControls31710();
            try
            {
                if (!IsSelectedKeyboardTargetValid() || gamePauseTarget31710 != selectedKeyboardTarget
                    || gamePauseTargetProcess31710 != selectedKeyboardTargetProcess)
                    throw new InvalidOperationException("Прежнее окно игры недоступно. Нажмите «Стоп» и выберите окно заново.");
                await CapturePlaybackTargetAsync(gamePauseTarget31710, cancellation.Token);
                cancellation.Token.ThrowIfCancellationRequested();
                if (!ReferenceEquals(engine, Autoplayer.ActiveTransport31710)) return;
                if (IsCapturedTargetCurrent(gamePauseTarget31710, gamePauseTargetProcess31710) && engine.Resume31710())
                    SetPlaylistStatus("Исполнение продолжено с сохранённой позиции.", false);
                else if (engine.IsPaused31710)
                    SetPlaylistStatus("Пауза сохранена. Вернитесь в выбранное окно и нажмите " + pauseKey + ".", false);
            }
            finally { gamePauseResumePending31710 = false; RefreshGamePauseControls31710(); }
        }

        private void RefreshGamePauseControls31710()
        {
            if (IsDisposed || studioPauseButton31710.IsDisposed) return;
            bool gamePaused = Autoplayer.IsPaused31710;
            bool previewPaused = (localPreviewSession as ILocalPreviewTransport)?.IsPaused == true
                || (songRecognitionPreviewSession3170 as ILocalPreviewTransport)?.IsPaused == true;
            bool paused = IsManualPianoActive31710 ? IsManualPianoPaused31710 : gamePaused || previewPaused;
            studioPauseButton31710.Text = gamePauseResumePending31710 ? "Переход в игру…" : paused ? "Продолжить" : "Пауза";
            studioPauseButton31710.Enabled = !isClosing && !gamePauseResumePending31710 && CapturePauseOwner31710() != null;
            if (gamePauseTooltipKey31710 != pauseKey)
            {
                gamePauseTooltipKey31710 = pauseKey;
                toolTip1.SetToolTip(studioPauseButton31710, pauseKey + " — пауза / продолжение. «Стоп» завершает исполнение.");
            }
            // The visible global transport and navigation status must reflect the
            // acknowledged F3 owner immediately, without waiting for the shell timer.
            RefreshNeonPlayback3180();
        }
    }
}
