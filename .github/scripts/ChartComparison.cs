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
            var tracks = new System.Collections.Generic.List<int> {0};
            if (Path.GetFileName(path).StartsWith("duet-", StringComparison.Ordinal)) tracks.Add(1);
            var midi = MidiImporter.ConvertMidiFile(path, tracks);
            return new SongDocument {
                Notes = midi.ConvertedNotation, NormalDelayMs = midi.SuggestedNormalDelayMs,
                TimingReferenceNormalMs = midi.SuggestedNormalDelayMs,
                FastDelayMs = midi.SuggestedFastDelayMs, TimedNotes = midi.TimedNotes,
                DurationMs = midi.DurationMs, MidiEvents = midi.MidiEvents,
                MusicWorkspace = midi.MusicWorkspace, KeyboardOctaveOffset = midi.KeyboardOctaveOffset
            };
        }

        static PerformanceProfile3187 Measured(string name, double rate, int travel,
            double gap, double offset, params string[] chords)
        {
            var record = new PerformanceSkillRecord3187 {
                Layout = PerformanceTimeline3187.LayoutIdentity, Schema = 1,
                TestedUtc = "2026-12-16T01:00:00.1234567Z", TimingOffsetMs = offset,
                TimingSpreadMs = 14, Correct = 37, Total = 45, Wrong = 2,
                ChordKeys = Math.Max(1, chords.Select(TrainingChord3187.Count).DefaultIfEmpty().Max()),
                VerifiedChords = chords, NotesPerSecond = rate, RepeatGapMs = gap, MaxTravel = travel
            };
            return Save(name, record);
        }

        // Replay the original owned-dialog exercise as data. No keyboard hook.
        static PerformanceProfile3187 Exercise(string name, double lag)
        {
            var groups = PerformanceTimeline3187.Exercise();
            if (groups.Length != 72) throw new Exception("Exercise changed");
            var run = new CalibrationRun3187(groups);
            var aborted = new CalibrationRun3187(groups);
            var utc = new DateTime(2026,12,16,1,2,3,DateTimeKind.Utc);
            var layout = PerformanceTimeline3187.LayoutIdentity;
            PerformanceSkillRecord3187 record;
            foreach (var group in groups) {
                if (name=="rolled" && group.Rate==8) continue;
                double t = group.Time + lag;
                if (name=="noisy" && group.Rate>0) {
                    run.Observe(49,36,true,t-8);
                    run.Observe(49,36,false,t-7);
                }
                foreach (var note in group.Notes) {
                    run.Observe(note.Key,note.Pitch,true,t);
                    aborted.Observe(note.Key,note.Pitch,true,t);
                    if (name=="rolled") run.Observe(note.Key,note.Pitch,false,t);
                    t+=3;
                }
                foreach (var note in group.Notes) {
                    run.Observe(note.Key,note.Pitch,false,t);
                    aborted.Observe(note.Key,note.Pitch,false,t);
                }
            }
            aborted.Abort();
            if (aborted.TryComplete(aborted.EndMs,layout,utc,out record) ||
                run.TryComplete(run.EndMs-1,layout,utc,out record) ||
                !run.TryComplete(run.EndMs,layout,utc,out record)) throw new Exception("Calibration lifecycle");
            var profile = Save(name,record);
            if (run.TryComplete(run.EndMs+1,layout,utc,out record)) throw new Exception("Repeat");
            return profile;
        }

        static PerformanceProfile3187 Save(string name, PerformanceSkillRecord3187 record)
        {
            var profile = record.Build(PerformanceTimeline3187.LayoutIdentity);
            var json = new System.Web.Script.Serialization.JavaScriptSerializer().Serialize(record);
            File.WriteAllText(name + ".json", json, new System.Text.UTF8Encoding(false));
            Console.WriteLine("SKILL_JSON {0} {1}", name, json);
            return profile;
        }

        static void Main(string[] args)
        {
            CultureInfo.CurrentCulture = CultureInfo.InvariantCulture;
            var skills = new[] {
                Measured("precise", 4, 1, 350, -12.3456789),
                Measured("chord", 8, 12, 120, 38.625, "0:56,84", "0:57,89", "1:84,89"),
                Measured("wide", 12, 60, 70, 0, "0:49,56,57,84,89", "0:65,83", "1:84,89"),
                Measured("bounded", 6, 12, 130, 90, "0:56,57,84,89"),
                Exercise("stable", 20.125), Exercise("rolled", 15.25), Exercise("noisy", -16.75)
            };
            foreach (var path in args)
            {
                var token = CancellationToken.None;
                var song = Load(path);
                var analysis = PerformanceSongAnalysis3187.Build(song, 1, token);
                var profile = PerformanceProfile3187.Conservative();
                foreach (var speed in new[] {100,85,70,50})
                {
                    var notes = PerformanceTrainingTempo3187.Scale(analysis.Notes, speed, token);
                    for (int level=0; level<5; level++)
                    {
                        for (int i=0; i<skills.Length; ++i) {
                            var skill = skills[i];
                            var assigned = PerformancePlanner3187.Plan(notes, skill, (PerformanceLevel3187)level, token);
                            int n = assigned.Count(a=>a.Owner==NoteOwner3187.User);
                            string digest = n==0 || n==assigned.Length ? "EXCLUDED"
                                : PerformanceChartIdentity3187.Create(assigned, level, skill.TimingOffsetMs).Hash;
                            Console.WriteLine("SKILL {0} {1} {2} {3} {4} {5} {6} {7}", Path.GetFileName(path),
                                speed, level, i, digest, n, assigned.Length-n,
                                string.Concat(assigned.Select(a=>a.Owner==NoteOwner3187.User ? "U" : "P")));
                        }
                        var plan = PerformancePlanner3187.Plan(notes, profile, (PerformanceLevel3187)level, token);
                        int played = plan.Count(a=>a.Owner==NoteOwner3187.User);
                        string key = played==0 || played==plan.Length ? "EXCLUDED"
                            : PerformanceChartIdentity3187.Create(plan,level,0).Hash;
                        Console.WriteLine("LEVEL {0} {1} {2} {3} {4} {5}", Path.GetFileName(path),
                            speed, level, key, played, plan.Length-played);
                    }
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
