using System;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private async Task OfferKeyboardArrangement3175Async(KeyboardTimingAnalysis current, long revision, CancellationToken token)
        {
            if (current == null || !Autoplayer.AutoTuneKeyboard || current.HoldMs >= 20 && !current.IsOverloaded
                && current.AutomaticTempoScale < 1.25) return;
            SongDocument previous = Autoplayer.CaptureDocument();
            if (previous.TimedNotes.Count == 0 || previous.MidiEvents.Count == 0 && previous.MusicWorkspace == null) return;
            var mode = Autoplayer.KeyboardMode;
            int generation = documentGeneration;
            var variant = await Task.Run(() => KeyboardArrangement3175.Prepare(previous, token, mode), token);
            token.ThrowIfCancellationRequested();
            if (isClosing || IsDisposed || revision != Autoplayer.CurrentDocumentRevision || generation != documentGeneration)
                throw new OperationCanceledException("Композиция изменилась во время подготовки варианта.");
            if (variant.ShiftedAttacks == 0 && variant.MergedAttacks == 0) return;
            using (var dialog = new KeyboardArrangementForm3175(previous, variant, PreviewSessionFactory, token))
            {
                if (dialog.ShowDialog(this) != DialogResult.OK) return;
            }
            token.ThrowIfCancellationRequested();
            if (variant.Analysis.IsOverloaded) return;
            using (var draft = await StageStudioDraftAsync(CaptureStudioDraft(previous), token))
            {
                token.ThrowIfCancellationRequested();
                if (isClosing || IsDisposed || revision != Autoplayer.CurrentDocumentRevision || generation != documentGeneration)
                    throw new OperationCanceledException("Композиция изменилась до применения варианта.");
                bool committed = false;
                try
                {
                    Autoplayer.RestorePreparedDocument(variant.Prepared, revision); committed = true;
                    draft?.Commit();
                }
                catch
                {
                    if (committed)
                        try { Autoplayer.RestorePreparedDocument(SongDocumentCodec.Prepare(previous), revision + 1); }
                        catch (OperationCanceledException) { }
                    throw;
                }
            }
            ForgetManualConversion();
            bool previousLoading = isLoading; isLoading = true;
            try { UpdateEverything(); }
            finally { isLoading = previousLoading; }
            documentGeneration++;
            ShowTimingAnalysis(variant.Analysis);
            SetGameDeliveryStatus3161("Клавиатурная партия подготовлена: темп " + variant.Analysis.EffectiveTempoPercent.ToString("0.##")
                + "%, нажатие " + variant.Analysis.HoldMs + " мс. Исходный MIDI сохранён; прежняя партия доступна в истории. "
                + "Для проверки в игре нажмите «Играть в игре».", false);
        }
    }
}
