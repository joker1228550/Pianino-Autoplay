using System;
using System.IO;
using System.Threading;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal static class SongFileImport3173
    {
        // Raw MIDI has no execution-profile field. Match the ordinary MIDI-import
        // path by retaining the profile captured with the current document, while
        // loading every musical/timing value from the incoming file. Project files
        // own their profile (including null) and must not inherit another song's.
        internal static PreparedSongDocument Prepare(string path, KeyboardExecutionProfile activeExecutionProfile,
            CancellationToken token, bool requirePlayable = false)
        {
            token.ThrowIfCancellationRequested();
            PreparedSongDocument prepared = PlaylistDocumentImporter.Prepare(path, token, requirePlayable);
            string extension = Path.GetExtension(path);
            if (string.Equals(extension, ".mid", StringComparison.OrdinalIgnoreCase)
                || string.Equals(extension, ".midi", StringComparison.OrdinalIgnoreCase))
                prepared.Document.ExecutionProfile = KeyboardExecutionProfile.CopyValidated(activeExecutionProfile);
            token.ThrowIfCancellationRequested();
            return prepared;
        }
    }
}
