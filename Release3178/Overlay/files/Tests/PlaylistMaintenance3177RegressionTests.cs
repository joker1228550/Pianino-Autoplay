using System;
using System.IO;
using System.Threading;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class PlaylistMaintenance3177RegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        string root = Path.Combine(Path.GetTempPath(), "pianino-playlist-maintenance3177-" + Guid.NewGuid().ToString("N"));
        int writes = 0;
        bool reject = false;
        try
        {
            var library = new PlaylistLibrary(root, null, () => { writes++; if (reject) throw new IOException("Controlled index write failure"); });
            var entry = library.AddDocument(new SongDocument { Notes = "a s d" }, "Retained song", "", "Notes", null, CancellationToken.None);
            string index = Path.Combine(root, "library.json");
            string songHash = PlaylistLibrary.HashFile(library.ResolvePath(entry));
            int before = writes;
            string initial = PlaylistLibrary.HashFile(index);
            for (int i = 0; i < 100; i++)
            {
                library.SetError(entry.Id, i % 2 == 0 ? null : "");
                library.SetPlaybackOptions(PlaylistRepeatMode.None, false);
            }
            check(writes == before && PlaylistLibrary.HashFile(index) == initial,
                "unchanged empty errors and playback options cause no index writes and preserve exact bytes");
            library.SetError(entry.Id, "File unavailable");
            library.SetPlaybackOptions(PlaylistRepeatMode.One, true);
            check(writes == before + 2 && new PlaylistLibrary(root).Find(entry.Id).LastError == "File unavailable"
                && new PlaylistLibrary(root).Repeat == "One" && new PlaylistLibrary(root).Shuffle,
                "changed errors and options are persisted and survive reopening");
            before = writes;
            string committed = PlaylistLibrary.HashFile(index);
            string backup = PlaylistLibrary.HashFile(index + ".bak");
            reject = true;
            for (int i = 0; i < 100; i++)
            {
                library.SetError(entry.Id, "File unavailable");
                library.SetPlaybackOptions(PlaylistRepeatMode.One, true);
            }
            check(writes == before && PlaylistLibrary.HashFile(index) == committed
                && PlaylistLibrary.HashFile(index + ".bak") == backup,
                "repeated unchanged notifications do not access the failing write path or churn the recovery backup");
            bool failed = false;
            try { library.SetError(entry.Id, "New error"); } catch (IOException) { failed = true; }
            check(failed && library.Find(entry.Id).LastError == "File unavailable" && PlaylistLibrary.HashFile(index) == committed,
                "a changed error still reports write failure and preserves the committed state");
            failed = false;
            try { library.SetPlaybackOptions(PlaylistRepeatMode.All, false); } catch (IOException) { failed = true; }
            check(failed && library.Repeat == "One" && library.Shuffle && PlaylistLibrary.HashFile(index) == committed,
                "changed playback options still roll back in memory when their atomic write fails");
            reject = false;
            library.SetError(entry.Id, new string('x', 2048) + "first suffix");
            before = writes;
            library.SetError(entry.Id, new string('x', 2048) + "different suffix");
            check(writes == before && new PlaylistLibrary(root).Find(entry.Id).LastError.Length == 2048,
                "no-op comparison uses the actual bounded error representation");
            library.SetError(entry.Id, null);
            check(new PlaylistLibrary(root).Find(entry.Id).LastError == "", "clearing a previous error remains durable");
            bool invalid = false;
            try { library.SetPlaybackOptions((PlaylistRepeatMode)123456, false); } catch (ArgumentOutOfRangeException) { invalid = true; }
            check(invalid, "invalid repeat values remain rejected");
            check(PlaylistLibrary.HashFile(library.ResolvePath(entry)) == songHash && Directory.GetFiles(root, "*.tmp").Length == 0,
                "maintenance never rewrites the song or leaves temporary index files");
        }
        finally { if (Directory.Exists(root)) Directory.Delete(root, true); }
    }
}
