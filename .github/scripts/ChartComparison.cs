// Entry point in a temporary copy of the verified source. No GUI or device output.
using System;
using System.IO;
using System.Globalization;
using System.Linq;
using System.Threading;
namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal static class ChartComparison
    {
        static SongDocument Load(string path)
        {
            if (Path.GetExtension(path) != ".mid") return SongDocumentCodec.Load(path);
            var midi = MidiImporter.ConvertMidiFile(path, new System.Collections.Generic.List<int> {0});
            return new SongDocument {
                Notes = midi.ConvertedNotation, NormalDelayMs = midi.SuggestedNormalDelayMs,
                TimingReferenceNormalMs = midi.SuggestedNormalDelayMs,
                FastDelayMs = midi.SuggestedFastDelayMs, TimedNotes = midi.TimedNotes,
                DurationMs = midi.DurationMs, MidiEvents = midi.MidiEvents,
                MusicWorkspace = midi.MusicWorkspace, KeyboardOctaveOffset = midi.KeyboardOctaveOffset
            };
        }

        static void Main(string[] args)
        {
            CultureInfo.CurrentCulture = CultureInfo.InvariantCulture;
            foreach (var path in args)
            {
                var token = CancellationToken.None;
                var song = Load(path);
                var analysis = PerformanceSongAnalysis3187.Build(song, 1, token);
                var profile = PerformanceProfile3187.Conservative();
                foreach (var speed in new[] {100,85,70,50})
                {
                    var notes = PerformanceTrainingTempo3187.Scale(analysis.Notes, speed, token);
                    var chart = PerformancePlanner3187.Plan(notes, profile, PerformanceLevel3187.Easy, token);
                    var hash = PerformanceChartIdentity3187.Create(chart,1,0).Hash;
                    Console.WriteLine("REF_CHART {0} {1} {2} {3} {4}", Path.GetFileName(path), speed,
                        hash, chart.Length, chart.Count(a=>a.Owner==NoteOwner3187.User));
                    if (speed == 100)
                        foreach (var a in chart.Take(32))
                            Console.WriteLine("REF_NOTE {0} {1} {2:R} {3:R} {4}", a.Note.Id,
                                a.Note.Pitch, a.Note.Start, a.Note.Duration, a.Owner);
                }
            }
        }
    }
}
