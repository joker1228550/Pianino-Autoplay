using System;
using System.Drawing;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private readonly StudioSaveState3130 studioSaveState3130 = new StudioSaveState3130();
        private Label studioSaveStatus3130;
        private StudioSaveCheckpoint3130 currentSaveCheckpoint3130, pendingSaveCheckpoint3130;
        private bool studioSaveWorker3130, studioLibraryProbe3130;
        private long studioObservedRevision3130 = long.MinValue;
        private int studioObservedGeneration3130 = int.MinValue, studioObservedEdit3130 = int.MinValue;
        private int studioLibraryProbeGeneration3130;
        private string studioObservedAssociation3130, studioValidatedLibraryPath3130, studioLibraryProbedPath3130, studioSaveInspectionError3130;
        private string studioLibraryInspectionError3130;

        private sealed class StudioSaveCheckpoint3130
        {
            internal StudioSaveOwner3130 Owner;
            internal SongDocument Document;
            internal string Notation;
            internal long Observation;
            private Task<string> fingerprint;
            internal Task<string> FingerprintAsync(CancellationToken token)
            {
                // Accessed only by the UI owner. Every captured payload is hashed
                // at most once even when a history/library write shares it.
                return fingerprint ?? (fingerprint = Task.Run(() =>
                {
                    token.ThrowIfCancellationRequested();
                    string value = StudioSaveFingerprint3130.Compute(Document, Notation);
                    token.ThrowIfCancellationRequested(); return value;
                }, token));
            }
        }

        private Control CreateStudioSaveStatus3130()
        {
            if (studioSaveStatus3130 != null) return studioSaveStatus3130;
            studioSaveStatus3130 = new Label { Name = "StudioSaveStatus3130", Dock = DockStyle.Fill,
                Text = "Композиция не открыта", AutoSize = false, AutoEllipsis = true,
                TextAlign = ContentAlignment.MiddleLeft, Margin = Padding.Empty,
                AccessibleName = "Состояние сохранения композиции" };
            StudioTheme.Secondary(studioSaveStatus3130, true);
            return studioSaveStatus3130;
        }

        private void RefreshStudioSaveStatus3130()
        {
            if (studioSaveStatus3130 == null || IsDisposed || isClosing || restoringStudioDraft || isLoading || temporaryDocumentPlaying || isSelectionPlaying) return;
            long revision = Autoplayer.CurrentDocumentRevision;
            string association = currentPlaylistEntryPath ?? "";
            if (currentSaveCheckpoint3130 == null || revision != studioObservedRevision3130
                || documentGeneration != studioObservedGeneration3130 || historyEditRevision != studioObservedEdit3130
                || !string.Equals(association, studioObservedAssociation3130, StringComparison.OrdinalIgnoreCase))
                CaptureStudioSaveCheckpoint3130(null);
            if (!studioSaveWorker3130 && currentSaveCheckpoint3130 != null && studioSaveState3130.Kind == StudioSaveKind3130.Checking)
            {
                pendingSaveCheckpoint3130 = currentSaveCheckpoint3130;
                Task unused = RunStudioSaveFingerprint3130Async();
            }
            RefreshStudioSaveCaption3130();
            ProbeStudioLibraryBaseline3130();
        }

        private StudioSaveCheckpoint3130 CaptureStudioSaveCheckpoint3130(SongDocument document, string notation = null)
        {
            long revision = Autoplayer.CurrentDocumentRevision;
            SongDocument snapshot = document ?? Autoplayer.CaptureViewSnapshot(out revision);
            if (document != null) revision = Autoplayer.CurrentDocumentRevision;
            string effective = notation ?? (editorDirty || editorHasError ? GetNotationViewSource(NoteTextBox) : snapshot.Notes) ?? "";
            var owner = new StudioSaveOwner3130(documentGeneration, revision, effective);
            string rawAssociation = currentPlaylistEntryPath ?? "";
            string association = StudioLibraryAssociation3130();
            studioValidatedLibraryPath3130 = association;
            bool content = !string.IsNullOrWhiteSpace(effective) || snapshot.TimedNotes.Count > 0 || snapshot.MidiEvents.Count > 0;
            long observation = studioSaveState3130.Observe(owner, association, content);
            studioObservedRevision3130 = revision; studioObservedGeneration3130 = documentGeneration;
            studioObservedEdit3130 = historyEditRevision; studioObservedAssociation3130 = rawAssociation;
            if (currentSaveCheckpoint3130 != null && currentSaveCheckpoint3130.Observation == observation)
                return currentSaveCheckpoint3130;
            var checkpoint = new StudioSaveCheckpoint3130 { Owner = owner, Document = snapshot, Notation = effective, Observation = observation };
            currentSaveCheckpoint3130 = checkpoint;
            if (content)
            {
                pendingSaveCheckpoint3130 = checkpoint;
                if (!studioSaveWorker3130) { Task unused = RunStudioSaveFingerprint3130Async(); }
            }
            else pendingSaveCheckpoint3130 = null;
            RefreshStudioSaveCaption3130();
            return checkpoint;
        }

        private async Task RunStudioSaveFingerprint3130Async()
        {
            studioSaveWorker3130 = true;
            try
            {
                while (!isClosing && !IsDisposed && pendingSaveCheckpoint3130 != null)
                {
                    var checkpoint = pendingSaveCheckpoint3130; pendingSaveCheckpoint3130 = null;
                    try
                    {
                        string fingerprint = await checkpoint.FingerprintAsync(lifetimeCancellation.Token);
                        if (isClosing || IsDisposed) return;
                        if (isLoading || restoringStudioDraft || temporaryDocumentPlaying || isSelectionPlaying) continue;
                        RefreshStudioSaveStatus3130();
                        if (studioSaveState3130.Publish(checkpoint.Observation, fingerprint)) studioSaveInspectionError3130 = null;
                    }
                    catch (OperationCanceledException) { if (isClosing || IsDisposed) return; }
                    catch (Exception error)
                    {
                        if (studioSaveState3130.Fail(checkpoint.Observation)) studioSaveInspectionError3130 = error.Message;
                    }
                    if (!isClosing && !IsDisposed) RefreshStudioSaveCaption3130();
                }
            }
            finally { studioSaveWorker3130 = false; }
        }

        private async Task MarkStudioLibrarySaved3130Async(StudioSaveCheckpoint3130 checkpoint, string savedPath)
        {
            if (checkpoint == null || string.IsNullOrEmpty(savedPath) || isClosing || IsDisposed || isLoading || restoringStudioDraft || temporaryDocumentPlaying || isSelectionPlaying) return;
            try
            {
                RefreshStudioSaveStatus3130();
                if (!Equals(studioSaveState3130.Owner, checkpoint.Owner)) return;
                string fingerprint = await checkpoint.FingerprintAsync(lifetimeCancellation.Token);
                if (isClosing || IsDisposed || isLoading || restoringStudioDraft || temporaryDocumentPlaying || isSelectionPlaying) return;
                RefreshStudioSaveStatus3130();
                if (studioSaveState3130.LibraryWritten(checkpoint.Owner, savedPath, fingerprint))
                {
                    studioLibraryProbeGeneration3130++;
                    studioLibraryProbedPath3130 = savedPath;
                    studioLibraryInspectionError3130 = studioSaveInspectionError3130 = null;
                    studioSaveState3130.Publish(studioSaveState3130.Observation, fingerprint);
                    RefreshStudioSaveCaption3130();
                }
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { if (!isClosing && !IsDisposed) { studioSaveInspectionError3130 = error.Message; RefreshStudioSaveCaption3130(); } }
        }

        private async Task MarkStudioDraftSaved3130Async(StudioSaveCheckpoint3130 checkpoint)
        {
            if (checkpoint == null || isClosing || IsDisposed || isLoading || restoringStudioDraft || temporaryDocumentPlaying || isSelectionPlaying) return;
            try
            {
                RefreshStudioSaveStatus3130();
                if (!Equals(studioSaveState3130.Owner, checkpoint.Owner)) return;
                string fingerprint = await checkpoint.FingerprintAsync(lifetimeCancellation.Token);
                if (isClosing || IsDisposed || isLoading || restoringStudioDraft || temporaryDocumentPlaying || isSelectionPlaying) return;
                RefreshStudioSaveStatus3130();
                if (studioSaveState3130.DraftWritten(checkpoint.Owner, fingerprint))
                {
                    studioSaveInspectionError3130 = null;
                    studioSaveState3130.Publish(studioSaveState3130.Observation, fingerprint);
                    RefreshStudioSaveCaption3130();
                }
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { if (!isClosing && !IsDisposed) { studioSaveInspectionError3130 = error.Message; RefreshStudioSaveCaption3130(); } }
        }

        private async Task MarkStudioFileSaved3130Async(StudioSaveCheckpoint3130 checkpoint, string savedPath)
        {
            if (checkpoint == null || string.IsNullOrEmpty(savedPath) || isClosing || IsDisposed || isLoading || restoringStudioDraft || temporaryDocumentPlaying || isSelectionPlaying) return;
            try
            {
                RefreshStudioSaveStatus3130();
                if (!Equals(studioSaveState3130.Owner, checkpoint.Owner)) return;
                string fingerprint = await checkpoint.FingerprintAsync(lifetimeCancellation.Token);
                if (isClosing || IsDisposed || isLoading || restoringStudioDraft || temporaryDocumentPlaying || isSelectionPlaying) return;
                RefreshStudioSaveStatus3130();
                if (studioSaveState3130.FileWritten(checkpoint.Owner, savedPath, fingerprint))
                {
                    studioSaveInspectionError3130 = null;
                    studioSaveState3130.Publish(studioSaveState3130.Observation, fingerprint);
                    RefreshStudioSaveCaption3130();
                }
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { if (!isClosing && !IsDisposed) { studioSaveInspectionError3130 = error.Message; RefreshStudioSaveCaption3130(); } }
        }

        private void NotifyStudioDocumentReplaced3130()
        {
            studioLibraryProbeGeneration3130++;
            studioSaveState3130.ReplaceDocument();
            currentSaveCheckpoint3130 = pendingSaveCheckpoint3130 = null;
            studioValidatedLibraryPath3130 = studioLibraryProbedPath3130 = studioSaveInspectionError3130 = studioLibraryInspectionError3130 = null;
            // The caller is completing a replacement and may still be updating
            // the editor/metadata. Capture the complete state on the next refresh.
            RefreshStudioSaveCaption3130();
        }

        // Loading a library entry or recovering a previous session does not
        // imply that its current working state equals the persisted file.
        private void NotifyStudioLibraryLoaded3130()
        { InvalidateStudioLibrarySaved3130(); }

        private void InvalidateStudioLibrarySaved3130()
        {
            studioLibraryProbeGeneration3130++;
            studioSaveState3130.InvalidateLibrary(); studioLibraryProbedPath3130 = studioLibraryInspectionError3130 = null;
            currentSaveCheckpoint3130 = null;
            RefreshStudioSaveStatus3130();
        }

        private string StudioLibraryAssociation3130()
        {
            if (string.IsNullOrEmpty(currentPlaylistEntryPath) || playlistLibrary == null) return "";
            try { return CurrentPlaylistAssociation39() == null ? "" : currentPlaylistEntryPath; }
            catch (Exception error) when (error is ArgumentException || error is IOException || error is UnauthorizedAccessException || error is InvalidOperationException)
            { studioLibraryInspectionError3130 = "Не удалось сверить запись библиотеки: " + error.Message; return ""; }
        }

        private void ProbeStudioLibraryBaseline3130()
        {
            string path = studioValidatedLibraryPath3130;
            if (studioLibraryProbe3130 || string.IsNullOrEmpty(path)
                || string.Equals(studioLibraryProbedPath3130, path, StringComparison.OrdinalIgnoreCase)) return;
            studioLibraryProbe3130 = true; studioLibraryProbedPath3130 = path;
            int generation = ++studioLibraryProbeGeneration3130;
            Task unused = ReadStudioLibraryBaseline3130Async(path, generation);
        }

        private async Task ReadStudioLibraryBaseline3130Async(string path, int generation)
        {
            try
            {
                string fingerprint = await Task.Run(() =>
                {
                    lifetimeCancellation.Token.ThrowIfCancellationRequested();
                    if (!File.Exists(path)) return null;
                    SongDocument saved = SongDocumentCodec.Load(path);
                    return StudioSaveFingerprint3130.Compute(saved, saved.Notes);
                }, lifetimeCancellation.Token);
                if (isClosing || IsDisposed) return;
                // Association guards are separate from document hashes: the
                // same notes imported from another source are not a library save.
                if (generation == studioLibraryProbeGeneration3130 && string.Equals(path, StudioLibraryAssociation3130(), StringComparison.OrdinalIgnoreCase)
                    && string.Equals(path, studioLibraryProbedPath3130, StringComparison.OrdinalIgnoreCase))
                    if (studioSaveState3130.LoadLibraryBaseline(path, fingerprint)) studioLibraryInspectionError3130 = null;
                RefreshStudioSaveCaption3130();
            }
            catch (OperationCanceledException) { }
            catch (Exception error)
            {
                if (!isClosing && !IsDisposed && generation == studioLibraryProbeGeneration3130
                    && string.Equals(path, StudioLibraryAssociation3130(), StringComparison.OrdinalIgnoreCase))
                { studioLibraryInspectionError3130 = "Не удалось сверить файл библиотеки: " + error.Message; RefreshStudioSaveCaption3130(); }
            }
            finally { studioLibraryProbe3130 = false; }
        }

        private void RefreshStudioSaveCaption3130()
        {
            if (studioSaveStatus3130 == null || studioSaveStatus3130.IsDisposed) return;
            string caption, detail;
            switch (studioSaveState3130.Kind)
            {
                case StudioSaveKind3130.Empty: caption = "Композиция не открыта"; detail = "Откройте MIDI или добавьте ноты."; break;
                case StudioSaveKind3130.Checking: caption = "Проверяю сохранение…"; detail = "Сверяю текущую партию и её сохранённые параметры."; break;
                case StudioSaveKind3130.LibrarySaved: caption = "Сохранено в плейлисте"; detail = "Ноты, дорожки и параметры текущей партии совпадают с сохранённой версией в плейлисте."; break;
                case StudioSaveKind3130.FileSaved: caption = "Сохранено в файл"; detail = "Ноты, дорожки и параметры текущей партии сохранены в файл: " + studioSaveState3130.SavedFilePath; break;
                case StudioSaveKind3130.DraftSaved: caption = "Черновик сохранён"; detail = "Текущее состояние защищено историей. Нажмите «Сохранить в плейлист», чтобы добавить композицию в список или сохранить изменения в её записи."; break;
                default: caption = "Есть изменения"; detail = "Текущая партия ещё не подтверждена сохранённым состоянием. Нажмите «Сохранить в плейлист», чтобы добавить композицию в список или сохранить изменения в её записи."; break;
            }
            if (studioSaveStatus3130.Text != caption) studioSaveStatus3130.Text = caption;
            string tooltip = detail + (string.IsNullOrWhiteSpace(studioSaveInspectionError3130) ? "" : Environment.NewLine + studioSaveInspectionError3130);
            if (!string.IsNullOrWhiteSpace(studioLibraryInspectionError3130)) tooltip += Environment.NewLine + studioLibraryInspectionError3130;
            if (studioSaveStatus3130.AccessibleDescription != tooltip)
            { studioSaveStatus3130.AccessibleDescription = tooltip; toolTip1.SetToolTip(studioSaveStatus3130, tooltip); }
        }
    }
}
