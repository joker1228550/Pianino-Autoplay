using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    // Immutable one-document analysis cache payload. Difficulty selection,
    // re-calibration and repeated opens do not reparse an unchanged revision.
    internal sealed class PerformanceSongAnalysis3187
    {
        internal readonly long Revision;
        internal readonly PerformanceNote3187[] Notes;
        internal readonly PerformanceDifficulty3187 Difficulty;
        internal readonly MidiSourceReport3187 Source;
        private PerformanceSongAnalysis3187(long revision,PerformanceNote3187[] notes,PerformanceDifficulty3187 difficulty,MidiSourceReport3187 source)
        {Revision=revision;Notes=notes;Difficulty=difficulty;Source=source;}
        internal static PerformanceSongAnalysis3187 Build(SongDocument snapshot,long revision,CancellationToken token)
        {
            token.ThrowIfCancellationRequested();
            var prepared=SongDocumentCodec.Prepare(snapshot);
            token.ThrowIfCancellationRequested();
            var original=MidiSourceAnalysis3187.Analyze(prepared.Document.MidiEvents.Select(m=>
                new MidiSourceEvent3187(m.TimeMs,m.Status,m.Data1,m.Data2,m.TrackIndex)),
                PianoKeyboardLayout.LowestMidiNote,PianoKeyboardLayout.HighestMidiNote,token);
            var notes=PerformanceTimeline3187.Notes(PlaybackTimeline.Create(prepared,false,token),token);
            var difficulty=PerformancePlanner3187.Analyze(notes,token);
            return new PerformanceSongAnalysis3187(revision,notes,difficulty,original);
        }
    }

    // The existing prepared keyboard timeline is authoritative. Original MIDI
    // messages and saved notation are never rewritten by this analysis.
    internal static class PerformanceTimeline3187
    {
        private sealed class Key
        {
            internal int Virtual, Position, Modifier;
        }
        private static readonly Dictionary<int, Key> Keys = CreateKeys();
        internal static string LayoutIdentity
        { get { return "piano61-v1:" + PianoKeyboardLayout.WhiteKeys; } }
        private static Dictionary<int, Key> CreateKeys()
        {
            var result = new Dictionary<int, Key>();
            for (int i = 0; i < PianoKeyboardLayout.WhiteKeys.Length; i++)
            {
                int key = char.ToUpperInvariant(PianoKeyboardLayout.WhiteKeys[i]);
                int pitch = PianoKeyboardLayout.GetMidiNote(i, false);
                result.Add(pitch, new Key { Virtual = key, Position = i, Modifier = 0 });
                if (PianoKeyboardLayout.HasBlackKeyAfter(i))
                    result.Add(pitch + 1, new Key { Virtual = key, Position = i, Modifier = 1 });
            }
            return result;
        }
        internal static bool TryPitch(int key, bool shift, out int pitch)
        {
            pitch = 0;
            char character;
            if (!ManualPianoSession31710.TryGetBaseCharacter(key, out character)) return false;
            int i = PianoKeyboardLayout.WhiteKeys.IndexOf(character);
            if (i < 0 || shift && !PianoKeyboardLayout.HasBlackKeyAfter(i)) return false;
            pitch = PianoKeyboardLayout.GetMidiNote(i, shift); return true;
        }
        internal static PerformanceNote3187[] Notes(PlaybackTimeline timeline, CancellationToken token)
        {
            if (timeline == null) throw new ArgumentNullException("timeline");
            var result = new List<PerformanceNote3187>(timeline.Voices.Count);
            foreach (var voice in timeline.Voices)
            {
                if ((result.Count & 1023) == 0) token.ThrowIfCancellationRequested();
                if (voice == null || voice.Event == null) throw new ArgumentException("Пустое событие подготовленной партии.");
                int pitch = ManualPianoStepGuide31710.ResolvePitch(voice);
                if (pitch < 0 || pitch > 127)
                    throw new ArgumentException("Неподдерживаемое событие подготовленной партии.");
                Key mapped; bool supported = Keys.TryGetValue(pitch, out mapped) && !voice.Percussion;
                // This is a conservative melody heuristic, not source track
                // recognition. Full musical phrase attribution remains a later gate.
                double weight = pitch / 127.0 + Math.Max(0, voice.Event.DurationMs) / 1000.0;
                result.Add(new PerformanceNote3187(voice.Id, pitch, supported ? mapped.Virtual : 0,
                    supported ? mapped.Modifier : 0, supported ? mapped.Position : -1,
                    voice.Event.StartMs, voice.Event.DurationMs, Math.Min(10, weight), supported));
            }
            return result.ToArray();
        }
        internal static TrainingGroup3187[] Exercise()
        {
            var groups = new List<TrainingGroup3187>(); long id = 0; double time = 900;
            Action<int,int,int[],bool,double> add = (stage, rate, positions, shift, window) =>
            {
                var notes = new List<PerformanceNote3187>();
                foreach (int i in positions)
                {
                    if (i < 0 || i >= PianoKeyboardLayout.WhiteKeys.Length || shift && !PianoKeyboardLayout.HasBlackKeyAfter(i))
                        throw new InvalidOperationException("Invalid calibration key");
                    int pitch = PianoKeyboardLayout.GetMidiNote(i, shift);
                    Key k = Keys[pitch];
                    notes.Add(new PerformanceNote3187(++id,pitch,k.Virtual,k.Modifier,k.Position,time,40,1));
                }
                groups.Add(new TrainingGroup3187(time,window,rate,stage,notes));
            };
            // Slow, then increasing note density; repeated keys, changes of
            // register and Shift pitches appear in every appropriate stage.
            int[] pattern = { 12,13,13,15,12,17,17,14,16,19,12,12,18,14,20,13 };
            int black = Enumerable.Range(10, 10).First(i => PianoKeyboardLayout.HasBlackKeyAfter(i));
            int[] rates = { 2,4,6,8 };
            for (int stage = 0; stage < rates.Length; stage++)
            {
                int rate = rates[stage]; double spacing = 1000.0 / rate;
                for (int i = 0; i < pattern.Length; i++)
                {
                    bool shift = i == 6 || i == 11;
                    add(stage,rate,new[] { shift ? black : pattern[i] },shift,Math.Min(180,spacing*.46));
                    time += spacing;
                }
                time += 1100;
            }
            // Exact chord combinations, twice per combination. Unknown chords
            // remain automatic even when this test verifies another chord.
            int[][] chords = { new[] {12,14}, new[] {13,16}, new[] {12,14,16}, new[] {15,17,19} };
            foreach (var chord in chords)
                for (int trial = 0; trial < 2; trial++)
                { add(4,0,chord,false,150); time += 800; }
            return groups.ToArray();
        }
    }
}
