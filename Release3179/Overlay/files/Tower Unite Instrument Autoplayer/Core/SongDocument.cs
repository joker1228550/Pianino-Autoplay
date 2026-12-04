using System.Collections.Generic;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    /// <summary>A complete, versioned song document. Capture/restore always copy its values.</summary>
    public sealed class SongDocument
    {
        public string Format { get; set; } = "3.2";
        public MusicWorkspaceState MusicWorkspace { get; set; }
        public KeyboardExecutionProfile ExecutionProfile { get; set; }
        public MajesticSustainPlan3179 MajesticSustain { get; set; }
        public string Notes { get; set; } = "";
        public int NormalDelayMs { get; set; } = 200;
        public int FastDelayMs { get; set; } = 100;
        public int SingleKeyHoldMs { get; set; } = 25;
        public int ChordInternalDelayMs { get; set; } = 8;
        public int MaxNotesPerBurst { get; set; } = 5;
        public int BurstGapMs { get; set; } = 15;
        public List<SongDelay> Delays { get; set; } = new List<SongDelay>();
        public List<SongNoteMapping> Mappings { get; set; } = new List<SongNoteMapping>();
        public List<TimedNoteEvent> TimedNotes { get; set; } = new List<TimedNoteEvent>();
        // Exact original channel messages. The keyboard representation above is a separate,
        // potentially range-limited projection and must never replace this stream.
        public List<TimedMidiEvent> MidiEvents { get; set; } = new List<TimedMidiEvent>();
        public string MidiSourceName { get; set; } = "";
        public int KeyboardSkippedNoteCount { get; set; }
        public int KeyboardOctaveOffset { get; set; }
        public int KeyboardAdaptationVersion { get; set; }
        public int KeyboardOctaveFoldedNoteCount { get; set; }
        public int KeyboardRegisterChangedNoteCount { get; set; }
        public int KeyboardMergedUnisonCount { get; set; }
        public int KeyboardZeroLengthNoteCount { get; set; }
        public List<string> MidiImportWarnings { get; set; } = new List<string>();
        public double DurationMs { get; set; }
        public int TimingReferenceNormalMs { get; set; } = 200;
    }

    public sealed class SongDelay
    {
        public char Character { get; set; }
        public int Milliseconds { get; set; }
    }

    public sealed class SongNoteMapping
    {
        public char From { get; set; }
        public char To { get; set; }
    }
}
