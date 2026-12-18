// Compile in the verified 3.18.7 assembly with /main:LegacyProbe.
// No WinForms startup, playback, catalog requests or installed user profile.
using System;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class LegacyProbe
{
    private static readonly CancellationToken Token = CancellationToken.None;

    private static void Check(bool ok, string reason)
    {
        if (!ok) throw new InvalidOperationException(reason);
    }

    private static WorkspaceStoragePaths Isolate(string root)
    {
        Directory.CreateDirectory(root);
        Check(!ApplicationCacheStorage311.HasReparseAncestor(root)
            && !Directory.EnumerateFileSystemEntries(root).Any(), "An empty private profile is required");
        Environment.SetEnvironmentVariable("PIANINO_PROFILE_ROOT", root);
        foreach (string key in new[] { "SETTINGS", "PLAYLIST", "BROWSER", "LOGS" })
            Environment.SetEnvironmentVariable("PIANINO_" + key + "_PROFILE", Path.Combine(root, key.ToLowerInvariant()));
        Environment.SetEnvironmentVariable("PIANINO_OFFLINE_METADATA", "1");
        Environment.SetEnvironmentVariable("PIANINO_UPDATE_HEALTH_TOKEN", null);
        Environment.SetEnvironmentVariable("PIANINO_UPDATE_HEALTH_DIRECTORY", null);

        // TemporaryCache and automatic covers belong to the application
        // directory in 3.18.7 even when the settings profile is explicit.
        string app = Directory.CreateDirectory(Path.Combine(root, "app")).FullName;
        string local = Directory.CreateDirectory(Path.Combine(root, "local")).FullName;
        WorkspaceStorage.Initialize(app, local, Token);
        var paths = WorkspaceStorage.Current;
        string prefix = root.TrimEnd(Path.DirectorySeparatorChar) + Path.DirectorySeparatorChar;
        Check(paths.ExplicitProfile && paths.CacheError == null
            && new[] { paths.Settings, paths.Playlist, paths.Metadata, paths.AutomaticCovers,
                paths.TemporaryCache, paths.Originals, OriginalMidiArchive.DirectoryPath }
            .All(p => Path.GetFullPath(p).StartsWith(prefix, StringComparison.OrdinalIgnoreCase)),
            "Profile or cache outside test root, or unavailable cache");
        return paths;
    }

    private static SongMetadataService Metadata(WorkspaceStoragePaths paths)
    {
        return new SongMetadataService(paths.Metadata,
            (title, artist, token) => Task.FromResult<SongMetadata>(null),
            (request, token) => Task.FromResult<SongMetadata>(null),
            (url, token) => Task.FromResult<byte[]>(null), paths.AutomaticCovers);
    }

    private static LibraryBundleManifest Manifest(string file)
    {
        using (var stream = File.OpenRead(file))
        using (var zip = new ZipArchive(stream, ZipArchiveMode.Read))
        using (var reader = new StreamReader(zip.GetEntry("library.json").Open(), Encoding.UTF8))
            return new JavaScriptSerializer().Deserialize<LibraryBundleManifest>(reader.ReadToEnd());
    }

    private static string[] Snapshot(string root)
    {
        return Directory.GetFiles(root, "*", SearchOption.AllDirectories)
            .OrderBy(p => p, StringComparer.Ordinal)
            .Select(p => p + "|" + File.GetLastWriteTimeUtc(p).Ticks + "|" + OriginalMidiArchive.Hash(File.ReadAllBytes(p)))
            .ToArray();
    }

    private static void CheckLibrary(PlaylistLibrary library, PlaylistWorkspace workspace, SongMetadataService metadata,
        LibraryBundleManifest source)
    {
        var entries = library.Entries;
        Check(entries.Select(e => e.Title).SequenceEqual(new[] { "Мой дуэт", "Финал" }), "Library order or title");
        Check(entries[0].TitleIsCustom && entries[0].Tags.Contains("тема"), "Custom title or tag");
        for (int i = 0; i < entries.Length; i++)
            Check(OriginalMidiArchive.Hash(File.ReadAllBytes(library.ResolvePath(entries[i]))) == source.Songs[i].FileHash,
                "Song bytes changed");
        var sets = workspace.Snapshot.Collections;
        Check(sets.Count == 2 && sets.Single(c => c.Name == "Пауза").EntryIds.Count == 0
            && sets.Single(c => c.Name == "Сцена").EntryIds.SequenceEqual(new[] { entries[1].Id, entries[0].Id }),
            "Missing empty collection or incorrect manual order");
        var record = metadata.ReadAsync(SongMetadataRequest.ForLibraryEntry(entries[0], library.DirectoryPath), Token)
            .GetAwaiter().GetResult();
        Check(record.IsUserTitle && record.Title == entries[0].Title && record.HasCover
            && OriginalMidiArchive.Hash(record.CoverBytes) == source.Songs[0].CoverHash, "Appearance changed");
        string original = Directory.GetFiles(OriginalMidiArchive.DirectoryPath, "*.mid").Single();
        Check(source.Songs[0].OriginalIncluded && entries[0].OriginalMidiSha256 == source.Songs[0].Entry.OriginalMidiSha256
            && OriginalMidiArchive.Hash(File.ReadAllBytes(original)) == entries[0].OriginalMidiSha256,
            "Original MIDI changed");
    }

    private static void Run(string root, string input, string output, string native)
    {
        Check(!File.Exists(output) && !Directory.Exists(output), "Export destination already exists");
        var paths = Isolate(root);
        var source = Manifest(input);
        Check(source.Version == 1 && source.Songs.Count == 2 && source.Collections.Count == 2
            && Manifest(native).Version == 2, "Unexpected test fixtures");
        var library = new PlaylistLibrary(paths.Playlist);
        var workspace = new PlaylistWorkspace(paths.Playlist);
        var metadata = Metadata(paths);
        Func<PlaylistEntry, SongMetadataRequest> request = e => SongMetadataRequest.ForLibraryEntry(e, paths.Playlist);
        for (int pass = 0; pass < 2; pass++)
        {
            var result = LibraryBundleService.ImportAsync(input, library, workspace, metadata, request, Token)
                .GetAwaiter().GetResult();
            Check(!result.HasIncomplete && result.Items.Count == 2 && result.MetadataWarnings == 0
                && result.Added == (pass == 0 ? 2 : 0) && result.Existing == 2 - result.Added
                && result.Collections == (pass == 0 ? 2 : 0),
                "Unexpected import result: " + result.CollectionWarning + " " +
                string.Join(", ", result.Items.Select(item => item.Error)));
            // Reopen the on-disk data before the duplicate import and export.
            library = new PlaylistLibrary(paths.Playlist);
            workspace = new PlaylistWorkspace(paths.Playlist);
            metadata = Metadata(paths);
            CheckLibrary(library, workspace, metadata, source);
        }

        var before = Snapshot(root);
        try
        {
            LibraryBundleService.ImportAsync(native, library, workspace, metadata, request, Token)
                .GetAwaiter().GetResult();
            throw new InvalidOperationException("3.18.7 accepted Neon 2");
        }
        catch (InvalidDataException error)
        {
            Check(error.Message == "Неизвестный формат переносимой библиотеки.", "Unexpected rejection: " + error.Message);
        }
        Check(before.SequenceEqual(Snapshot(root)), "Rejected Neon 2 archive changed profile files");
        CheckLibrary(library, workspace, metadata, source);
        // Exercise the pinned legacy writer, not a hand-authored repeat flag.
        library.SetPlaybackOptions(PlaylistRepeatMode.One, true);
        library = new PlaylistLibrary(paths.Playlist);
        Check(library.Repeat == "One" && library.Shuffle, "Playback options not persisted");
        CheckLibrary(library, workspace, metadata, source);
        var entries = library.Entries;
        workspace.SaveSession(new PlaylistSessionState {
            Revision = 7, OpenedId = entries[0].Id, SelectedId = entries[1].Id,
            PositionMs = 125.5, Search = "PN_PRIVATE_SESSION_SEARCH", Sort = 2, TopIndex = 1
        });
        workspace = new PlaylistWorkspace(paths.Playlist);
        Check(workspace.SessionSnapshot3130.OpenedId == entries[0].Id &&
            workspace.SessionSnapshot3130.PositionMs == 125.5, "Legacy session writer did not persist");
        // Exact legacy sheet bytes, independent primary/backup fixtures.
        File.Copy(library.ResolvePath(entries[0]), Path.Combine(paths.Settings, "lastsession.autoplay"));
        File.Copy(library.ResolvePath(entries[1]), Path.Combine(paths.Settings, "lastsession.autoplay.bak"));
        // Actual DraftHistory and StudioVersionHistory writer, outside the
        // normal migration profile. Keep an incomplete Unicode raw draft.
        string draftFixture = Path.Combine(Path.GetDirectoryName(root), "draft-fixture");
        var draftHistory = new DraftHistory(Path.Combine(draftFixture, "draft"));
        var versions = new StudioVersionHistory(Path.Combine(draftFixture, "versions"));
        var initialDraft = new StudioDraft {
            Document = SongDocumentCodec.Load(library.ResolvePath(entries[0])),
            RawNotation = "tu", HasRawDraft = false, Title = "Первый черновик",
            Source = "C:/PN_PRIVATE_DRAFT_SOURCE/old.mid"
        };
        using (var staged = draftHistory.Stage(initialDraft, Token)) staged.Commit();
        versions.Save(initialDraft, "Старая версия", Token);
        var rawDraft = new StudioDraft {
            Document = SongDocumentCodec.Load(library.ResolvePath(entries[1])),
            RawNotation = "; Черновик 🎹\r\n[tu", HasRawDraft = true,
            Title = "Несохранённый текст", Source = "C:/PN_PRIVATE_DRAFT_SOURCE/raw.mid",
            ManualMidiBackup = initialDraft.Document,
            ManualMidiPlaylistPath = "C:/PN_PRIVATE_DRAFT_SOURCE/old.mid"
        };
        using (var staged = draftHistory.Stage(rawDraft, Token)) staged.Commit();
        var row = versions.Save(rawDraft, "Вручную", Token);
        Check(row != null && draftHistory.Load().HasRawDraft &&
            draftHistory.Load().RawNotation == rawDraft.RawNotation && versions.List().Count == 2,
            "Legacy draft/history writer did not persist");
        StorageCase(Path.Combine(Path.GetDirectoryName(root), "Storage-portable"),
            request(entries[0]), metadata.ReadAsync(request(entries[0]), Token).GetAwaiter().GetResult().CoverBytes);
        AudioEvidenceCase(Path.Combine(Path.GetDirectoryName(root), "Audio-evidence-fixture"));
        LibraryBundleService.ExportAsync(output, library, workspace, library.Entries, metadata, request, Token)
            .GetAwaiter().GetResult();
        var saved = Manifest(output);
        // 3.18.7 accepts an empty collection but filters it on export.
        Check(saved.Version == 1 && saved.Collections.Count == 1 && saved.Collections[0].Name == "Сцена"
            && saved.Collections[0].EntryIds.SequenceEqual(saved.Songs.AsEnumerable().Reverse().Select(s => s.Entry.Id))
            && saved.Songs.Select(s => s.FileHash).SequenceEqual(source.Songs.Select(s => s.FileHash))
            && saved.Songs[0].Title == "Мой дуэт" && saved.Songs[0].UserTitle
            && saved.Songs[0].CoverHash == source.Songs[0].CoverHash && saved.Songs[0].OriginalIncluded,
            "3.18.7 export differs from the imported library");
    }

    // Actual writer and scope resolver, no network or live profile.
    private static void StorageCase(string app, SongMetadataRequest request, byte[] png)
    {
        string settings = Directory.CreateDirectory(Path.Combine(app, "UserData")).FullName;
        string playlist = Directory.CreateDirectory(Path.Combine(settings, "playlist")).FullName;
        string scope = WorkspaceStorage.CacheScope(app, settings, playlist);
        string cache = Path.Combine(app, "Cache", "profiles", scope);
        string catalog = Path.Combine(cache, "catalog");
        string covers = Path.Combine(cache, "covers");
        var disk = new OnlineCatalogDiskStore(Path.Combine(playlist, "catalog"), cacheDirectory: catalog);
        for (int page = 1; page <= 2; page++)
        {
            var query = new OnlineSequencerCatalogQuery { Search = "PN_PRIVATE_CACHE_QUERY", Page = page };
            var value = new OnlineSequencerCatalogPage { Page = page };
            value.Items.Add(new OnlineSequencerCatalogItem { Id = 100 + page, Title = "Тест", Author = "Автор", Downloads = 7 });
            disk.StorePage(query, value, Token);
        }
        var store = new SongMetadataStore(Path.Combine(settings, "workspace", "metadata"), automaticCoverDirectory: covers);
        Check(SongMetadataStore.ValidCover(png), "Storage fixture cover missing");
        store.Remember(request, new SongMetadata { CoverBytes = png, Title = "Автообложка" }, null, true);
        Check(Directory.GetFiles(catalog, "*.page.json").Length == 2 &&
            Directory.GetFiles(covers, "auto-*.image").Length == 1, "Legacy cache fixtures missing");
        File.WriteAllText(Path.Combine(Path.GetDirectoryName(app), "portable-cache-scope.txt"), scope, new UTF8Encoding(false));
    }

    // Use the actual pinned WAV writer and take store, without opening
    // a device or launching a model. Queue data is the real legacy DTO.
    private static void AudioEvidenceCase(string root)
    {
        const string id = "00000000000000000000000000000187";
        var store = new GameAudioDiagnosticStore3173(Path.Combine(root, "takes"));
        byte[] pcm = { 255,127,0,128, 232,3,24,252, 208,7,48,248, 184,11,72,244 };
        GameAudioCaptureResult3173 details;
        using (var writer = new GameAudioWaveWriter3173(store.AudioPath(id), 44100, 44100,
            1, GameAudioCaptureScope3173.SystemMix, 0))
        {
            writer.AddPacket(pcm, 4, 0, 0, 10000453, 44106, 44108);
            details = writer.Complete(44108, false);
        }
        Check(details.FramesWritten == 8 && details.InsertedSilenceFrames == 4,
            "Pinned waveform timeline fixture changed");
        var take = new GameAudioTake3173 {
            Id = id, CreatedUtc = DateTime.UtcNow.ToString("o"),
            State = "interrupted", AnalysisEngine = SongRecognitionEngines3171.BasicPitch,
            Error = "PN_PRIVATE_AUDIO_ERROR",
            Capture = new GameAudioCaptureInfo3173 {
                Source = "PN_PRIVATE_AUDIO_SOURCE", ProcessName = "PN_PRIVATE_PROCESS",
                ProcessIsolated = false, CapturedDurationMs = 8.0 * 1000.0 / 44100,
                ClippedFraction = details.ClippedFraction, Discontinuities = details.Discontinuities,
                AnalysisEngine = SongRecognitionEngines3171.BasicPitch
            },
            CaptureDetails = details
        };
        store.CommitCapturedAudio(take);
        Check(store.Load(id).AudioBytes == 76, "Legacy audio binding not persisted");
        // Deliberately stale, structurally valid MIDI; no inference performed.
        byte[] midi = { 77,84,104,100,0,0,0,6,0,0,0,1,0,96,
            77,84,114,107,0,0,0,12,0,144,60,64,96,128,60,0,0,255,47,0 };
        File.WriteAllBytes(store.RecognizedMidiPath(id), midi);
        string queue = Directory.CreateDirectory(Path.Combine(root, "song-recognition")).FullName;
        var rows = new SongRecognitionQueueData3170();
        for (int i = 1; i <= 4; i++)
        {
            string job = i.ToString("x32");
            rows.Jobs.Add(new SongRecognitionJob3170 {
                Id = job, SourceUrl = "https://www.youtube.com/watch?v=PN_PRIVATE_",
                Title = "PN_PRIVATE_TITLE", StageText = "PN_PRIVATE_STAGE",
                Error = "PN_PRIVATE_ERROR", SourceMidiPath = "C:/PN_PRIVATE_PATH.mid",
                State = i <= 2 ? SongRecognitionState3170.Ready :
                    i == 3 ? SongRecognitionState3170.Recognizing : SongRecognitionState3170.Interrupted,
                Attempt = i, NoteCount = i <= 2 ? 1 : 0,
                Options = new SongRecognitionOptions3170 {
                    AnalysisEngine = i == 2 ? SongRecognitionEngines3171.Dettato : SongRecognitionEngines3171.BasicPitch
                },
                UsesPianoProjection = i == 2, PianoNoteCount = i == 2 ? (int?)1 : null,
                MelodicNoteCount = i == 2 ? (int?)1 : null
            });
        }
        string result = Directory.CreateDirectory(Path.Combine(queue, "results", rows.Jobs[0].Id)).FullName;
        File.WriteAllBytes(Path.Combine(result, "transcription.mid"), midi);
        var serializer = new JavaScriptSerializer();
        File.WriteAllText(Path.Combine(queue, "queue.json"), serializer.Serialize(rows), new UTF8Encoding(false));
        rows.Jobs.RemoveAt(3);
        File.WriteAllText(Path.Combine(queue, "queue.json.bak"), serializer.Serialize(rows), new UTF8Encoding(false));
        File.WriteAllBytes(Path.Combine(queue, "queue.lock"), new byte[0]);
        Console.WriteLine("PASS AudioEvidenceCase actual WAV/take writers and recognition DTO");
    }

    private static void HoldAudioLease(string file, string ready, string release)
    {
        // Same access and sharing as the legacy WAV writer.
        using (var stream = new FileStream(file, FileMode.Open, FileAccess.ReadWrite, FileShare.Read))
        {
            File.WriteAllText(ready, "held");
            var deadline = DateTime.UtcNow.AddSeconds(25);
            while (!File.Exists(release))
            {
                Check(DateTime.UtcNow < deadline, "Audio fixture lease timed out");
                Thread.Sleep(20);
            }
        }
    }

    private static void HoldCacheLease(string directory, string ready, string release)
    {
        using (ApplicationCacheStorage311.AcquireLease(directory))
        {
            File.WriteAllText(ready, "held");
            var deadline = DateTime.UtcNow.AddSeconds(25);
            while (!File.Exists(release))
            {
                Check(DateTime.UtcNow < deadline, "Cache test lease timed out");
                Thread.Sleep(20);
            }
        }
    }

    // A separate, entirely synthetic profile, using the real metadata store.
    private static void MetadataCase(string root, string input, string receipt)
    {
        var paths = Isolate(root);
        var library = new PlaylistLibrary(paths.Playlist);
        var workspace = new PlaylistWorkspace(paths.Playlist);
        var metadata = Metadata(paths);
        Func<PlaylistEntry, SongMetadataRequest> request = e => SongMetadataRequest.ForLibraryEntry(e, paths.Playlist);
        var imported = LibraryBundleService.ImportAsync(input, library, workspace, metadata, request, Token)
            .GetAwaiter().GetResult();
        Check(!imported.HasIncomplete && library.Entries.Length == 2, "Metadata fixture import");
        var entries = library.Entries;
        var store = new SongMetadataStore(paths.Metadata, automaticCoverDirectory: paths.AutomaticCovers);
        var first = request(entries[0]);
        byte[] png = store.Read(first).CoverBytes;
        Check(SongMetadataStore.ValidCover(png), "Fixture artwork missing");
        store.Remember(first, new SongMetadata { CoverBytes = png, Title = "Автообложка" }, null, true);
        var automatic = store.SetCoverHidden(first, false);
        Check(automatic.HasCover && !automatic.IsUserCover, "Automatic cover fixture");

        var second = request(entries[1]);
        string stable = Path.Combine(paths.Metadata, SongMetadataStore.Hash(second.Identity) + ".json");
        // Remove only the isolated fixture's stable metadata. Write an older
        // record through the original store, without triggering its adoption.
        foreach (string p in new[] { stable, stable + ".bak" })
            if (File.Exists(p)) File.Delete(p);
        var old = new SongMetadataRequest { Source = second.LegacySource, FilePath = second.FilePath };
        Check(old.Identity != second.Identity, "Legacy identity must differ");
        store.SetUserTitle(old, "Прежнее название");
        var fallback = store.SetUserCover(old, png);
        Check(fallback.IsUserTitle && fallback.IsUserCover && fallback.HasCover && !File.Exists(stable),
            "Legacy record was not isolated");
        string scope = WorkspaceStorage.CacheScope(paths.Application, paths.Settings, paths.Playlist);
        Check(Path.GetFileName(paths.CacheProfile) == scope, "Cache scope mismatch");
        var rows = new[] {
            new { Id = entries[0].Id, Title = automatic.Title, CoverHash = OriginalMidiArchive.Hash(automatic.CoverBytes),
                UserCover = automatic.IsUserCover, UserTitle = automatic.IsUserTitle },
            new { Id = entries[1].Id, Title = fallback.Title, CoverHash = OriginalMidiArchive.Hash(fallback.CoverBytes),
                UserCover = fallback.IsUserCover, UserTitle = fallback.IsUserTitle }
        };
        var proof = new { Scope = scope, Rows = rows };
        File.WriteAllText(receipt, new JavaScriptSerializer().Serialize(proof), new UTF8Encoding(false));
        Console.WriteLine("PASS MetadataCase scoped automatic cover and legacy manual cover");
    }

    private static string DoubleBits(double value)
    {
        return unchecked((ulong)BitConverter.DoubleToInt64Bits(value))
            .ToString("x16", System.Globalization.CultureInfo.InvariantCulture);
    }

    // Pure catalog oracle: only the pinned parser and keyboard adapter run.
    // No WorkspaceStorage initialization, browser, profile, playback or device.
    private static void CatalogSequenceCase(string input, string receipt, string sourceUrl)
    {
        Check(sourceUrl == "https://onlinesequencer.net/318701", "Unexpected catalog oracle URL");
        Check(!File.Exists(receipt) && !Directory.Exists(receipt), "Catalog oracle output already exists");
        byte[] bytes = File.ReadAllBytes(input);
        DateTime modified = File.GetLastWriteTimeUtc(input);
        string sourceHash;
        using (var sha = System.Security.Cryptography.SHA256.Create())
            sourceHash = BitConverter.ToString(sha.ComputeHash(bytes)).Replace("-", "").ToLowerInvariant();
        Check(bytes.Length == 46 && (
            sourceHash == "6c975efab5714e6d49da2ef5c8f6b2eff2d6dc5fc9f573631fc4cd471cbb95f9" ||
            sourceHash == "3a24eaab9fb1337c283605afa3677371f9a70ffa61f397e9688cb439e4812db1"),
            "Unexpected tiny sequence fixture");
        var parsed = OnlineSequencerImporter.Parse(bytes, "Fixture material", sourceUrl, Token);
        bool canceled = false, malformed = false;
        using (var stop = new CancellationTokenSource())
        {
            stop.Cancel();
            try { OnlineSequencerImporter.Parse(bytes, "Fixture material", sourceUrl, stop.Token); }
            catch (OperationCanceledException) { canceled = true; }
        }
        try { OnlineSequencerImporter.Parse(new byte[] { 0x12, 0x40, 0x08 }, "", "", Token); }
        catch (InvalidDataException) { malformed = true; }
        Check(canceled && malformed, "Catalog oracle failed to refuse canceled or malformed input");
        Check(bytes.SequenceEqual(File.ReadAllBytes(input)) && File.GetLastWriteTimeUtc(input) == modified,
            "Catalog oracle changed its source");
        var proof = new {
            schema = "pianino.catalog-sequence.legacy.v1",
            assembly_version = typeof(LegacyProbe).Assembly.GetName().Version.ToString(),
            source_sha256 = sourceHash, original_bytes = bytes.Length,
            source_url = parsed.SourceUrl, base_bpm = parsed.SuggestedBpm,
            native_notes = parsed.NativeNoteCount, duration_ms = parsed.DurationMs,
            duration_ms_bits = DoubleBits(parsed.DurationMs),
            raw_events = parsed.MidiEvents.Select(m => new {
                time_ms = m.TimeMs, time_ms_bits = DoubleBits(m.TimeMs),
                status = m.Status, data1 = m.Data1, data2 = m.Data2
            }).ToArray(),
            // Keep this projection separately. Native source attacks must
            // never be compared to folded/merged keyboard TimedNotes.
            keyboard = new {
                notation = parsed.ConvertedNotation, octave = parsed.KeyboardOctaveOffset,
                notes = parsed.TimedNotes.Select(n => new {
                    start_ms = n.StartMs, duration_ms = n.DurationMs,
                    start_ms_bits = DoubleBits(n.StartMs), duration_ms_bits = DoubleBits(n.DurationMs),
                    pitch = n.MidiNoteNumber, velocity = n.Velocity
                }).ToArray()
            },
            warnings = parsed.Warnings,
            canceled_refused = canceled, malformed_refused = malformed,
            source_unchanged = true, profile_opened = false,
            live_network = false, physical_audio = false, physical_input = false
        };
        using (var output = new FileStream(receipt, FileMode.CreateNew, FileAccess.Write, FileShare.None))
        using (var writer = new StreamWriter(output, new UTF8Encoding(false)))
            writer.Write(new JavaScriptSerializer().Serialize(proof));
        Console.WriteLine("PASS CatalogSequenceCase 46 bytes, BPM " + parsed.SuggestedBpm + ", exact f64 raw clocks and separate keyboard projection");
    }

    public static int Main(string[] args)
    {
        try
        {
            Check(args.Length == 4, "Expected profile, v1 input, new export, Neon 2 input");
            if (args[0] == "--audio-lease")
            {
                HoldAudioLease(Path.GetFullPath(args[1]), Path.GetFullPath(args[2]), Path.GetFullPath(args[3]));
                return 0;
            }
            if (args[0] == "--cache-lease")
            {
                HoldCacheLease(Path.GetFullPath(args[1]), Path.GetFullPath(args[2]), Path.GetFullPath(args[3]));
                return 0;
            }
            if (args[0] == "--metadata")
            {
                MetadataCase(Path.GetFullPath(args[1]), Path.GetFullPath(args[2]), Path.GetFullPath(args[3]));
                return 0;
            }
            if (args[0] == "--catalog-virtual")
            {
                LegacyVirtualProbe.Run(Path.GetFullPath(args[1]), Path.GetFullPath(args[2]), args[3]);
                return 0;
            }
            if (args[0] == "--catalog-sequence")
            {
                CatalogSequenceCase(Path.GetFullPath(args[1]), Path.GetFullPath(args[2]), args[3]);
                return 0;
            }
            Run(Path.GetFullPath(args[0]), Path.GetFullPath(args[1]), Path.GetFullPath(args[2]), Path.GetFullPath(args[3]));
            Console.WriteLine("PASS LegacyProbe 3.18.7 added=2 repeated=2 collectionsIn=2 collectionsOut=1 cover=1 original=1 v2Rejected=1");
            return 0;
        }
        catch (Exception error)
        {
            Console.Error.WriteLine(error);
            return 1;
        }
    }
}
