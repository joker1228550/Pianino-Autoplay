using System;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private DraftHistory studioDraftHistory;
        private DraftHistory.PreparedDraft playlistInitialDraft;
        private bool restoringStudioDraft;
        private ToolStripMenuItem restoreStudioDraftItem;

        private DraftHistory GetStudioDraftHistory()
        {
            if (studioDraftHistory != null) return studioDraftHistory;
            string profile = WorkspaceStorage.Current.Playlist;
            return studioDraftHistory = new DraftHistory(Path.Combine(profile, "draft"));
        }
        private StudioDraft CaptureStudioDraft(SongDocument document)
        {
            if (restoringStudioDraft) return null;
            bool raw = editorDirty || editorHasError;
            string notation = raw ? GetNotationViewSource(NoteTextBox) : document.Notes;
            if (string.IsNullOrWhiteSpace(notation) && document.TimedNotes.Count == 0 && document.MidiEvents.Count == 0
                && manualConversionBackup == null) return null;
            return new StudioDraft { Document = document, RawNotation = notation ?? "", HasRawDraft = raw,
                Title = lastLoadedSongTitle, PlaylistPath = currentPlaylistEntryPath, Source = currentPlaylistSource,
                Kind = currentPlaylistKind, CustomizedPauses = new string(manuallyCustomizedPauseChars.OrderBy(c => c).ToArray()),
                ManualMidiBackup = manualConversionBackup, ManualMidiPlaylistPath = manualConversionPlaylistPath };
        }
        private Task<DraftHistory.PreparedDraft> StageStudioDraftAsync(StudioDraft draft, CancellationToken token)
        {
            if (draft == null) return Task.FromResult<DraftHistory.PreparedDraft>(null);
            var history = GetStudioDraftHistory();
            return Task.Run(() =>
            {
                if (studioVersionHistory != null)
                {
                    try { studioVersionHistory.Save(draft, "Перед заменой композиции", token); }
                    catch (OperationCanceledException) { throw; }
                    catch (Exception error) { System.Diagnostics.Trace.TraceWarning("История: " + error.Message); }
                }
                return history.Stage(draft, token);
            }, token);
        }
        private Task RestoreStudioDraftAsync() { return RestoreStudioHistoryEntry39Async(null); }

        private async Task RestoreStudioHistoryEntry39Async(string versionId)
        {
            if (IsDocumentBusy()) return;
            var history = GetStudioDraftHistory();
            if (versionId == null && !history.HasDraft) { SetPlaylistStatus("Сохранённого черновика пока нет.", false); return; }
            long revision;
            SongDocument before = Autoplayer.CaptureImportSnapshot(out revision);
            StudioDraft current = CaptureStudioDraft(before);
            int generation = documentGeneration;
            await RunReadOnlyOperationAsync(async token =>
            {
                PreparedSongDocument previous = null;
                PreparedStudioDraft loaded = await Task.Run(() =>
                {
                    token.ThrowIfCancellationRequested();
                    PreparedStudioDraft value = versionId == null ? history.LoadPrepared() : studioVersionHistory.LoadPrepared(versionId);
                    token.ThrowIfCancellationRequested();
                    previous = SongDocumentCodec.Prepare(before);
                    token.ThrowIfCancellationRequested();
                    return value;
                }, token);
                token.ThrowIfCancellationRequested();
                StudioDraft draft = loaded.Draft;
                using (var replacement = await StageStudioDraftAsync(current, token))
                {
                    token.ThrowIfCancellationRequested();
                    if (isClosing || IsDisposed || generation != documentGeneration)
                        throw new OperationCanceledException("Текущая композиция изменилась во время восстановления черновика.");
                    bool committed = false;
                    try
                    {
                        Autoplayer.RestorePreparedDocument(loaded.PreparedDocument, revision); committed = true;
                        replacement?.Commit();
                    }
                    catch
                    {
                        if (committed)
                            try { Autoplayer.RestorePreparedDocument(previous, revision + 1); }
                            catch (OperationCanceledException) { }
                        throw;
                    }
                }
                restoringStudioDraft = true;
                try
                {
                    ForgetManualConversion();
                    manualConversionBackup = draft.ManualMidiBackup;
                    manualConversionPlaylistPath = draft.ManualMidiPlaylistPath;
                    lastLoadedSongTitle = draft.Title;
                    currentPlaylistEntryPath = draft.PlaylistPath;
                    SetCurrentPlaylistSource(draft.Source, draft.Kind);
                    manuallyCustomizedPauseChars.Clear();
                    foreach (char character in draft.CustomizedPauses ?? "") manuallyCustomizedPauseChars.Add(character);
                    lastSuggestedNormalDelayMs = null;
                    documentGeneration++;
                    isLoading = true;
                    try { UpdateEverything(); }
                    finally { isLoading = false; }
                    editorDirty = editorHasError = false;
                    if (draft.HasRawDraft)
                    {
                        isLoading = true;
                        SetNotationViewText(NoteTextBox, draft.RawNotation);
                        SetNotationViewText(PianoOnlineNoteTextBox, draft.RawNotation);
                        isLoading = false;
                        editorDirty = true;
                        // Parsing while importBusy is true is intentionally deferred until cleanup.
                    }
                    MainSongMetaLabel.Text = draft.Title ?? "";
                    RefreshDocumentModeControls(); RefreshPlaylistSongsList();
                    Task unused = UpdateMainSongCoverAsync(draft.Title, "");
                    tabControl1.SelectedTab = MainTabPage;
                    SetPlaylistStatus((versionId == null ? "Черновик возвращён: " : "Версия восстановлена: ") + (draft.Title ?? "композиция") + ". Исходные тайминги и настройки восстановлены.", false);
                }
                finally { restoringStudioDraft = false; }
            }, SetPlaylistStatus);
            if (editorDirty && !isClosing) MakeSong();
            SetDocumentBusyControls();
        }

        private Task ClearStudioDocumentAsync()
        {
            if (IsDocumentBusy()) return Task.FromResult(0);
            editorParseTimer.Stop();
            SongDocument previous = Autoplayer.CaptureDocument();
            StudioDraft draft = CaptureStudioDraft(previous);
            return RunReadOnlyOperationAsync(async token =>
            {
                using (var staged = await StageStudioDraftAsync(draft, token))
                {
                    token.ThrowIfCancellationRequested();
                    try { Autoplayer.ClearAllNotes(); staged?.Commit(); }
                    catch { Autoplayer.RestoreDocument(previous); throw; }
                }
                ForgetManualConversion(); lastLoadedSongTitle = null; currentPlaylistEntryPath = null;
                SetCurrentPlaylistSource(null, null); lastSuggestedNormalDelayMs = null;
                documentGeneration++; UpdateNoteBox(); ErrorLabel.Hide();
                Task unused = UpdateMainSongCoverAsync(null, null);
                RefreshDocumentModeControls();
                SetPlaylistStatus("Партитура очищена. Предыдущий черновик доступен: Плейлист → Действия → Вернуть черновик.", false);
            }, SetPlaylistStatus);
        }
    }
}
