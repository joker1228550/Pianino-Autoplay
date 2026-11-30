using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class GameAudioEvidence3173RegressionTests
{
    internal static void Run(Action<bool, string> check)
    {
        SynchronizationAndRawPitch(check);
        MissingAndDifferentNotes(check);
        RepeatedAttacksAndChords(check);
        AmbiguityAndMissingEvidence(check);
        CaptureHealth(check);
        BoundsAndCancellation(check);
        RawMidiReader(check);
    }

    private static void SynchronizationAndRawPitch(Action<bool, string> check)
    {
        var sent = Score();
        sent[0].MidiNote = 24; sent[1].MidiNote = 108;
        sent[2].Shift = true; sent[2].PhysicalKey = 51; sent[2].Pass = 2;
        var audio = Heard(sent, 237);
        for (int i = 0; i < audio.Count; i++) audio[i].StartMs += new[] { -7, 0, 8, 0 }[i % 4];
        var report = GameAudioEvidenceAnalyzer3173.Analyze(sent, audio, Capture());
        check(report.SynchronizationAvailable && report.Status == "compared" && report.HeardMatches == sent.Count
            && report.NotDetectedNotes == 0 && report.UncertainNotes == 0
            && Math.Abs(report.EstimatedAudioOffsetMs.Value - 237) <= 8,
            "audio evidence aligns independent raw-pitch notes using one bounded constant offset, including low/high notes outside keyboard range");
        check(report.Notes[2].Shift && report.Notes[2].PhysicalKey == 51 && report.Notes[2].Pass == 2
            && report.Notes[2].CaptureTimeMs == sent[2].CaptureTimeMs && report.Notes[2].SongTimeMs == sent[2].SongTimeMs,
            "per-note audio evidence retains successful-sender time, source position, physical key, Shift and pass");
        check(!report.GameConfirmed && report.Evidence.Contains("а не ответ игры") && report.Evidence.Contains("не считается доказанно"),
            "even an exact audio transcription match is never exposed as an internal game acknowledgement");
        string json = new JavaScriptSerializer().Serialize(report);
        check(json.Contains("\"GameConfirmed\":false") && json.Contains("\"MidiNote\":108")
            && json.Contains("\"Outcome\":\"heard_match\"") && !json.Contains("NaN") && !json.Contains("Infinity"),
            "serialized acoustic evidence contains exact pitches and explicit non-confirmation without non-finite metrics");
        int oldPitch = report.Notes[0].MidiNote;
        sent[0].MidiNote = 99; audio[0].MidiNote = 99;
        check(report.Notes[0].MidiNote == oldPitch, "completed evidence owns immutable value snapshots rather than caller note references");
        Counts(report, check, "clean aligned capture");
    }

    private static void MissingAndDifferentNotes(Action<bool, string> check)
    {
        var sent = Score();
        var audio = Heard(sent, 210);
        audio.RemoveAt(2);
        GameAudioObservedNote3173 wrong = audio.Single(note => note.StartMs == sent[5].CaptureTimeMs + 210);
        wrong.MidiNote += 12;
        audio.Add(new GameAudioObservedNote3173 { StartMs = sent[7].CaptureTimeMs + 210, MidiNote = 93, Velocity = 100 });
        var report = GameAudioEvidenceAnalyzer3173.Analyze(sent, audio, Capture());
        check(report.SynchronizationAvailable && report.HeardMatches == sent.Count - 2 && report.NotDetectedNotes == 2
            && report.UnmatchedRecognizedNotes == 2 && report.UncertainNotes == 0,
            "a missing note and an octave error remain distinct unmatched evidence rather than being octave-folded into success");
        GameAudioNoteComparison3173 wrongRow = report.Notes.Single(row => row.Sequence == sent[5].Sequence);
        check(wrongRow.Outcome == "not_detected" && wrongRow.NearbyObservedPitches.Contains(sent[5].MidiNote + 12)
            && wrongRow.Reason.Contains("не доказывает"),
            "an unmatched expected pitch includes nearby heard pitches without diagnosing an unproven game input loss");
        Counts(report, check, "missing and wrong octave");
    }

    private static void RepeatedAttacksAndChords(Action<bool, string> check)
    {
        var sent = Score(); var audio = Heard(sent, 190);
        sent.Add(Sent(20, 6800, 80)); sent.Add(Sent(21, 6840, 80));
        audio.Add(Observed(7010, 80));
        var repeated = GameAudioEvidenceAnalyzer3173.Analyze(sent, audio, Capture());
        check(repeated.SynchronizationAvailable && repeated.HeardMatches == sent.Count - 2
            && repeated.UncertainNotes == 2 && repeated.AmbiguousRecognizedNotes == 1
            && repeated.Notes.Where(row => row.Sequence >= 20).All(row => row.Outcome == "uncertain"),
            "one heard repeated-pitch attack cannot be counted as proof for two nearby successful sends");
        Counts(repeated, check, "dense repeated-pitch capture");

        sent = Score(); audio = Heard(sent, 190);
        sent.Add(Sent(20, 6800, 80)); audio.Add(Observed(6970, 80)); audio.Add(Observed(7010, 80));
        var duplicate = GameAudioEvidenceAnalyzer3173.Analyze(sent, audio, Capture());
        check(duplicate.SynchronizationAvailable && duplicate.UncertainNotes == 1 && duplicate.AmbiguousRecognizedNotes == 2,
            "several plausible heard attacks for one key remain ambiguous rather than selecting a convenient duplicate");
        Counts(duplicate, check, "duplicate recognized attacks");

        sent = Score(); audio = Heard(sent, 190);
        foreach (int pitch in new[] { 60, 64, 67 }) { sent.Add(Sent(30 + pitch, 7600, pitch)); audio.Add(Observed(7790, pitch)); }
        var chord = GameAudioEvidenceAnalyzer3173.Analyze(sent, audio, Capture());
        check(chord.SynchronizationAvailable && chord.HeardMatches == sent.Count
            && chord.Notes.Count(row => row.SongTimeMs == 7500 && row.Outcome == "heard_match") == 3 && !chord.GameConfirmed,
            "separate transcribed pitches can support chord-note matches while the report still disclaims internal game confirmation");
    }

    private static void AmbiguityAndMissingEvidence(Action<bool, string> check)
    {
        var sent = new[] { Sent(1, 1000, 60), Sent(2, 1300, 64), Sent(3, 1700, 67), Sent(4, 2100, 72) }.ToList();
        var heard = Heard(sent, 200); heard.AddRange(Heard(sent, 1200));
        var ambiguous = GameAudioEvidenceAnalyzer3173.Analyze(sent, heard, Capture());
        check(!ambiguous.SynchronizationAvailable && ambiguous.SynchronizationAmbiguous && ambiguous.HeardMatches == 0
            && ambiguous.UncertainNotes == sent.Count && !ambiguous.EstimatedAudioOffsetMs.HasValue,
            "equally supported repeated phrases at two offsets cannot produce a confident synchronization or fabricated matches");
        var tiny = GameAudioEvidenceAnalyzer3173.Analyze(sent.Take(3), Heard(sent.Take(3), 200), Capture());
        check(!tiny.SynchronizationAvailable && tiny.HeardMatches == 0 && tiny.UncertainNotes == 3,
            "fewer than four independent onsets cannot establish synchronization even if all three pitches appear");
        var simultaneous = Enumerable.Range(0, 10).Select(i => Sent(i, 1000, 45 + i)).ToList();
        var oneChord = GameAudioEvidenceAnalyzer3173.Analyze(simultaneous, Heard(simultaneous, 200), Capture());
        check(!oneChord.SynchronizationAvailable && oneChord.UncertainNotes == 10,
            "ten simultaneous pitches count as one temporal observation rather than ten independent synchronization events");
        sent = Score();
        var silent = GameAudioEvidenceAnalyzer3173.Analyze(sent, new GameAudioObservedNote3173[0], Capture());
        check(!silent.SynchronizationAvailable && silent.HeardMatches == 0 && silent.NotDetectedNotes == 0
            && silent.UncertainNotes == sent.Count && silent.Reason.Contains("Модель не обнаружила нот"),
            "silence or a model producing no notes yields uncertainty, not a claim that the game dropped every key");
        var noModel = Capture(); noModel.AnalysisEngine = "";
        var unavailable = GameAudioEvidenceAnalyzer3173.Analyze(sent, Heard(sent, 200), noModel);
        check(unavailable.Status == "unavailable" && unavailable.HeardMatches == 0 && !unavailable.GameConfirmed,
            "missing recognition metadata cannot turn a sent-key trace into an acoustic verification");
    }

    private static void CaptureHealth(Action<bool, string> check)
    {
        var sent = Score(); var heard = Heard(sent, 200);
        foreach (Action<GameAudioCaptureInfo3173> damage in new Action<GameAudioCaptureInfo3173>[] {
            capture => capture.Discontinuities = 1, capture => capture.ClippedFraction = .04, capture => capture.TraceTruncated = true })
        {
            var capture = Capture(); damage(capture);
            var report = GameAudioEvidenceAnalyzer3173.Analyze(sent, heard, capture);
            check(report.Status == "uncertain" && !report.SynchronizationAvailable && report.HeardMatches == 0
                && report.UncertainNotes == sent.Count && !report.GameConfirmed,
                "discontinuity, excessive clipping or truncated send evidence prevents a perfect acoustic verification");
            Counts(report, check, "unhealthy capture");
        }
        var partialCapture = Capture(); partialCapture.PartialCapture = true; partialCapture.CapturedDurationMs = 5000;
        var partial = GameAudioEvidenceAnalyzer3173.Analyze(sent, heard, partialCapture);
        check(partial.Status == "partial" && partial.SynchronizationAvailable && partial.OutsideCaptureNotes > 0
            && partial.ComparedSentNotes + partial.OutsideCaptureNotes == sent.Count
            && partial.HeardMatches == partial.ComparedSentNotes && partial.Reason.Contains("Остальная композиция не проверена"),
            "a healthy incomplete capture compares only its covered notes and excludes its tail from the denominator");
        Counts(partial, check, "partial capture");
        var mixed = Capture(); mixed.ProcessIsolated = false; mixed.Source = "Общий выход Windows";
        var mixReport = GameAudioEvidenceAnalyzer3173.Analyze(sent, heard, mixed);
        check(mixReport.Reason.Contains("других приложений") && !mixReport.GameConfirmed,
            "system-mix evidence explicitly retains source contamination uncertainty even with exact matching pitches");
        var bounded = Score(); bounded.Insert(0, Sent(80, -50, 33)); bounded.Add(Sent(81, 10100, 36));
        var bounds = GameAudioEvidenceAnalyzer3173.Analyze(bounded, Heard(sent, 200), Capture());
        check(bounds.OutsideCaptureNotes == 2 && bounds.ComparedSentNotes == sent.Count,
            "notes sent before capture and after capture are not classified as lost or included in compared-note counts");
    }

    private static void BoundsAndCancellation(Action<bool, string> check)
    {
        var capture = Capture(); var sent = Score(); var heard = Heard(sent, 200);
        using (var stop = new CancellationTokenSource())
        {
            stop.Cancel();
            check(Throws<OperationCanceledException>(() => GameAudioEvidenceAnalyzer3173.Analyze(sent, heard, capture, stop.Token))
                && Throws<OperationCanceledException>(() => GameAudioEvidenceAnalyzer3173.ReadMidi("not-opened.mid", stop.Token)),
                "audio comparison and MIDI parsing honor cancellation before processing or file access");
        }
        var invalid = Score(); invalid[0].CaptureTimeMs = double.NaN;
        check(Throws<InvalidDataException>(() => GameAudioEvidenceAnalyzer3173.Analyze(invalid, heard, capture)),
            "invalid sender timestamps are rejected rather than silently dropped from evidence");
        var brokenAudio = Heard(sent, 200); brokenAudio[0].MidiNote = 128;
        check(Throws<InvalidDataException>(() => GameAudioEvidenceAnalyzer3173.Analyze(sent, brokenAudio, capture)),
            "invalid recognized pitches are rejected without octave correction or concealment");
        check(Throws<InvalidDataException>(() => GameAudioEvidenceAnalyzer3173.Analyze(
            Enumerable.Range(0, GameAudioEvidenceAnalyzer3173.MaximumNotes + 1).Select(i => Sent(i, 1000, 60)), heard, capture)),
            "unbounded or excessive traces are stopped at the fixed evidence input limit");
        var many = GameAudioEvidenceAnalyzer3173.Analyze(
            Enumerable.Range(0, 12010).Select(i => Sent(i, 1000, 60)), new GameAudioObservedNote3173[0], capture);
        check(many.SentTraceNotes == 12010 && many.UncertainNotes == 12010 && many.Notes.Count == 12000
            && many.OmittedNoteDetails == 10 && many.TotalSentAttacks == 12010,
            "bounded exported rows keep all note counts and explicitly disclose omitted detail rows");
        var missingPrefix = Capture(); missingPrefix.TotalSentAttacks = 100000; missingPrefix.TraceTruncated = true;
        var truncated = GameAudioEvidenceAnalyzer3173.Analyze(sent, heard, missingPrefix);
        check(truncated.TotalSentAttacks == 100000 && truncated.SentTraceNotes == sent.Count && truncated.HeardMatches == 0,
            "a bounded trace preserves the total successful-dispatch counter without treating the available subset as complete");
    }

    private static void RawMidiReader(Action<bool, string> check)
    {
        string directory = Path.Combine(Path.GetTempPath(), "piano-audio-evidence-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(directory);
        try
        {
            string path = Path.Combine(directory, "raw.mid");
            using (var body = new MemoryStream())
            {
                Add(body, 0, 0xff, 0x51, 3, 7, 0xa1, 0x20); // 500,000us/quarter.
                Add(body, 0, 0x90, 24, 100); Add(body, 480, 0x80, 24, 0);
                Add(body, 0, 0xff, 0x51, 3, 15, 0x42, 0x40); // 1,000,000us/quarter.
                Add(body, 480, 0x90, 108, 90); Add(body, 480, 0x80, 108, 0);
                Add(body, 0, 0x99, 42, 100); Add(body, 0, 0x89, 42, 0); // GM drums excluded.
                Add(body, 0, 0x90, 127, 0); // Velocity-zero NoteOn is not an attack.
                Add(body, 0, 0x90, 36, 80); Add(body, 240, 0x80, 36, 0);
                Add(body, 0, 0xff, 0x2f, 0);
                using (var output = File.Create(path))
                {
                    Write(output, Encoding.ASCII.GetBytes("MThd")); Write(output, new byte[] { 0, 0, 0, 6, 0, 0, 0, 1, 1, 0xe0 });
                    Write(output, Encoding.ASCII.GetBytes("MTrk")); int length = checked((int)body.Length);
                    Write(output, new byte[] { (byte)(length >> 24), (byte)(length >> 16), (byte)(length >> 8), (byte)length });
                    Write(output, body.ToArray());
                }
            }
            byte[] before = File.ReadAllBytes(path);
            List<GameAudioObservedNote3173> notes = GameAudioEvidenceAnalyzer3173.ReadMidi(path);
            check(notes.Select(note => note.MidiNote).SequenceEqual(new[] { 24, 108, 36 })
                && notes.Select(note => note.StartMs).SequenceEqual(new[] { 0d, 1500d, 2500d }),
                "evidence MIDI reading preserves original low/high pitches and tempo changes, excludes percussion and zero-velocity releases");
            check(before.SequenceEqual(File.ReadAllBytes(path)) && Directory.GetFiles(directory).Length == 1,
                "reading the private evidence MIDI neither rewrites it nor creates a keyboard projection or companion archive");
        }
        finally { Directory.Delete(directory, true); }
    }

    private static List<GameAudioSentNote3173> Score()
    {
        int[] times = { 500, 913, 1481, 1930, 2547, 3109, 3665, 4123, 4769, 5387, 5931, 6367 };
        int[] pitches = { 55, 61, 68, 63, 72, 58, 65, 70, 60, 67, 74, 62 };
        return times.Select((time, index) => Sent(index, time, pitches[index])).ToList();
    }
    private static GameAudioSentNote3173 Sent(int sequence, double time, int pitch)
    { return new GameAudioSentNote3173 { Sequence = sequence, CaptureTimeMs = time, SongTimeMs = Math.Max(0, time - 100), MidiNote = pitch, PhysicalKey = 65, Pass = 1 }; }
    private static GameAudioObservedNote3173 Observed(double time, int pitch)
    { return new GameAudioObservedNote3173 { StartMs = time, MidiNote = pitch, DurationMs = 250, Velocity = 90 }; }
    private static List<GameAudioObservedNote3173> Heard(IEnumerable<GameAudioSentNote3173> sent, double offset)
    { return sent.Select(note => Observed(note.CaptureTimeMs + offset, note.MidiNote)).ToList(); }
    private static GameAudioCaptureInfo3173 Capture()
    { return new GameAudioCaptureInfo3173 { Source = "Selected process tree", ProcessId = 123, ProcessName = "fixture", ProcessIsolated = true, CapturedDurationMs = 10000, AnalysisEngine = "fixture-transcription" }; }
    private static void Counts(GameAudioEvidenceReport3173 report, Action<bool, string> check, string description)
    {
        check(report.SentTraceNotes == report.HeardMatches + report.NotDetectedNotes + report.UncertainNotes + report.OutsideCaptureNotes
            && report.ComparedSentNotes == report.HeardMatches + report.NotDetectedNotes + report.UncertainNotes
            && report.RecognizedNotes == report.HeardMatches + report.UnmatchedRecognizedNotes + report.AmbiguousRecognizedNotes + report.OutsideComparisonRecognizedNotes,
            "sender and recognized-note counts balance without reused or silently omitted attacks: " + description);
    }
    private static bool Throws<T>(Action action) where T : Exception
    { try { action(); return false; } catch (T) { return true; } }
    private static void Add(Stream output, int delta, params byte[] bytes)
    {
        int value = delta & 127;
        while ((delta >>= 7) > 0) value = (value << 8) | ((delta & 127) | 128);
        while (true) { output.WriteByte((byte)value); if ((value & 128) == 0) break; value >>= 8; }
        Write(output, bytes);
    }
    private static void Write(Stream output, byte[] bytes) { output.Write(bytes, 0, bytes.Length); }
}
