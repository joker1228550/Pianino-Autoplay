using System;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private async Task ExportOriginalMidiAsync()
        {
            if (IsDocumentBusy() || !await FlushEditorAsync()) return;
            long revision;
            var state = Autoplayer.CaptureViewSnapshot(out revision).MusicWorkspace;
            if (state == null || !OriginalMidiArchive.IsValidHash(state.OriginalMidiSha256))
            {
                SetPlaylistStatus("Исходный MIDI для этой записи ещё не сохранён. Импортируйте оригинальный MIDI-файл заново.", false);
                return;
            }
            using (var dialog = new SaveFileDialog { InitialDirectory = StudioExportLocation3174.DefaultDirectory, Title = "Сохранить исходный MIDI без изменений", Filter = "MIDI-файл|*.mid",
                FileName = Path.GetFileName(state.OriginalMidiFileName), AddExtension = true, DefaultExt = "mid" })
            {
                if (dialog.ShowDialog(this) != DialogResult.OK) return;
                string destination = dialog.FileName;
                await RunReadOnlyOperationAsync(async token =>
                {
                    await Task.Run(() => OriginalMidiArchive.Export(state.OriginalMidiSha256, destination, token), token);
                    SetPlaylistStatus("Исходный MIDI сохранён побайтно: " + Path.GetFileName(destination) + ". Текущая партия не изменена.", false);
                }, SetPlaylistStatus);
            }
        }
    }
}
