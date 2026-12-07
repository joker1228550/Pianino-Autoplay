using System;
using System.Drawing;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private int studioCountdownSeconds;
        private StudioReadinessPanel3130 studioReadinessPanel3130;
        private Button studioReadinessAction3130;
        private StudioReadyAction3130 studioReadyAction3130;
        private bool studioReadinessActionBusy3130, studioReadinessActionShown3130;

        private Control CreateStudioReadiness3130()
        {
            if (studioReadinessPanel3130 != null) return studioReadinessPanel3130;
            studioReadinessAction3130 = new StudioButton { Name = "StudioReadinessAction3130", Text = "Открыть файл…",
                AccessibleName = "Следующее действие для запуска", Visible = false };
            StudioTheme.Secondary(studioPositionLabel);
            studioReadinessPanel3130 = new StudioReadinessPanel3130(studioPositionLabel, studioReadinessAction3130);
            studioReadinessAction3130.Click += async (s, e) => await PerformStudioReadyAction3130Async();
            return studioReadinessPanel3130;
        }

        private bool HasStudioPlaybackContent()
        {
            int scope = studioExecutionScope == null ? 0 : studioExecutionScope.SelectedIndex;
            if (scope == 2) return !playlistQueryPending311 && PlaylistSongsListBox.Items.Count > 0;
            if (!Autoplayer.HasPlayableSong) return false;
            if (scope != 1) return true;
            int start, length;
            GetNotationSelection(NoteTextBox, out start, out length);
            return length > 0;
        }

        private void RefreshStudioReadiness()
        {
            if (isClosing || IsDisposed || studioPositionLabel == null) return;
            bool contentReady = HasStudioPlaybackContent();
            bool ready = !IsDocumentBusy() && !editorHasError && !editorPreparationPending && contentReady;
            if (PlayButton.Enabled != ready) PlayButton.Enabled = ready;
            var presentation = StudioReadiness3130.Present(new StudioReadinessInput3130
            {
                Preparing = Autoplayer.IsPreparing, Playing = Autoplayer.IsPlaying, CapturingTarget = keyboardTargetCapturePending,
                DocumentPending = importBusy || editorPreparationPending || audioCalibrationPreparing39
                    || (!Autoplayer.IsPlaying && playbackCancellation != null),
                EditorError = editorHasError, ContentReady = contentReady, HasDocument = Autoplayer.HasPlayableSong,
                Scope = studioExecutionScope == null ? 0 : studioExecutionScope.SelectedIndex, PlaylistPending = playlistQueryPending311,
                PreviewActive = IsLocalPreviewActive || IsSongRecognitionPreviewActive3170, TargetValid = IsSelectedKeyboardTargetValid(),
                ShortcutsInstalled = gkh.IsInstalled && startKey != Keys.None && pauseKey != Keys.None && stopKey != Keys.None
                    && startKey != pauseKey && startKey != stopKey && pauseKey != stopKey,
                ShortcutsInitializing = gkh.IsInitializing, ShortcutNames = startKey + "/" + pauseKey + "/" + stopKey,
                Countdown = studioCountdownSeconds,
                Position = FormatPreviewTime(Autoplayer.CurrentPlaybackPositionMs) + " / " + FormatPreviewTime(Autoplayer.CurrentPlaybackDurationMs)
                    + (temporaryDocumentPlaying || isSelectionPlaying ? " · фрагмент" : "")
            });
            studioReadyAction3130 = presentation.Action;
            if (studioPositionLabel.Text != presentation.Text) studioPositionLabel.Text = presentation.Text;
            Color color = presentation.Error ? StudioTheme.Error : StudioTheme.Muted;
            if (studioPositionLabel.ForeColor != color) studioPositionLabel.ForeColor = color;
            if (studioPositionLabel.AccessibleDescription != presentation.Text)
            { studioPositionLabel.AccessibleDescription = presentation.Text; toolTip1.SetToolTip(studioPositionLabel, presentation.Text); }
            if (studioReadinessAction3130 != null)
            {
                bool available = presentation.Action != StudioReadyAction3130.None
                    && !(studioCompactViewport3150 && presentation.Action == StudioReadyAction3130.ChooseGame);
                if (studioReadinessAction3130.Text != presentation.ActionCaption) studioReadinessAction3130.Text = presentation.ActionCaption;
                if (studioReadinessActionShown3130 != available)
                { studioReadinessActionShown3130 = available; studioReadinessAction3130.Visible = available; }
                studioReadinessAction3130.Enabled = available && !studioReadinessActionBusy3130;
                studioReadinessAction3130.AccessibleName = presentation.ActionCaption;
            }
            RefreshStudioSaveStatus3130();
        }

        private async Task PerformStudioReadyAction3130Async()
        {
            if (isClosing || IsDisposed || studioReadinessActionBusy3130 || tabControl1.SelectedTab != MainTabPage) return;
            RefreshStudioReadiness();
            var action = studioReadyAction3130;
            studioReadinessActionBusy3130 = true;
            try
            {
                switch (action)
                {
                    case StudioReadyAction3130.OpenComposition: if (!IsDocumentBusy()) await ChooseCompositionFile3180Async(); break;
                    case StudioReadyAction3130.AddPlaylist: if (!IsDocumentBusy()) await ChoosePlaylistFilesAsync(); break;
                    case StudioReadyAction3130.SelectNotes:
                        if (!IsDocumentBusy()) { await SelectStudioNotationViewAsync(false); NoteTextBox.Select(); NoteTextBox.Focus(); }
                        break;
                    case StudioReadyAction3130.ChooseGame: await ChooseKeyboardTargetAsync(); break;
                    case StudioReadyAction3130.ShowNotationError:
                        if (!IsDocumentBusy())
                        {
                            await SelectStudioNotationViewAsync(false); NoteTextBox.Select(); NoteTextBox.Focus();
                            MessageBox.Show(this, editorErrorMessage ?? "Проверьте запись нот.", "Проверка нот", MessageBoxButtons.OK, MessageBoxIcon.Information);
                        }
                        break;
                    case StudioReadyAction3130.StopPreview:
                        studioShortcutOrder3123.RecordStop();
                        if (IsSongRecognitionPreviewActive3170) await StopSongRecognitionPreview3170Async();
                        else await StopLocalPreviewAsync();
                        break;
                    case StudioReadyAction3130.ShortcutSettings: if (!IsDocumentBusy()) OpenSettingsSection311("execution"); break;
                    case StudioReadyAction3130.Stop: await StopManagedPlaybackAsync(); break;
                }
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { if (!isClosing && !IsDisposed) SetPlaylistStatus(error.Message, true); }
            finally { studioReadinessActionBusy3130 = false; if (!isClosing && !IsDisposed) RefreshStudioReadiness(); }
        }
    }
}
