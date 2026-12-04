using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Threading;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;

// Compile as the existing friend test assembly together with the unmodified
// KeyboardCorpusRunner. Private song bytes stay outside the repository and CI.
internal static class PrivateArrangementProbe3177
{
    private const BindingFlags Hidden = BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Static | BindingFlags.Instance;
    private static readonly JavaScriptSerializer Json = new JavaScriptSerializer { MaxJsonLength = 20000000, RecursionLimit = 200 };
    private static int Main(string[] args)
    {
        if (args.Length != 2) throw new ArgumentException("song-file new-output");
        string input = Path.GetFullPath(args[0]), output = Path.GetFullPath(args[1]);
        if (Directory.Exists(output)) throw new IOException("Choose a new report directory");
        Directory.CreateDirectory(output);
        string inputHash = Hash(input);
        SongDocument source = SongDocumentCodec.Load(input);
        string original = Json.Serialize(source), midi = Json.Serialize(source.MidiEvents), workspace = Json.Serialize(source.MusicWorkspace);
        var records = new List<Dictionary<string, object>>();
        foreach (var mode in new[] { KeyboardPlaybackMode.PreserveTempo, KeyboardPlaybackMode.ReliableInput })
        {
            var preparedResult = KeyboardArrangement3175.Prepare(source, CancellationToken.None, mode);
            var prepared = preparedResult.Prepared;
            if (Json.Serialize(source) != original || Json.Serialize(prepared.Document.MidiEvents) != midi
                || Json.Serialize(prepared.Document.MusicWorkspace) != workspace
                || preparedResult.OriginalNoteCount != preparedResult.ResultNoteCount + preparedResult.MergedAttacks
                || preparedResult.MaximumShiftMs > preparedResult.WindowMs + .000001)
                throw new InvalidDataException("Preparation damaged original data or exceeded its declared grouping window");
            string saved = Path.Combine(output, mode + ".autoplay");
            SongDocumentCodec.SaveAtomic(saved, prepared.Document);
            var restored = SongDocumentCodec.Load(saved);
            object roundTrip = typeof(KeyboardCorpusRunner).GetMethod("VerifyRoundTrip", Hidden).Invoke(null, new object[] { prepared.Document, restored });
            var timeline = PlaybackTimeline.Create(prepared, false);
            var plan = KeyboardPlaybackPlan.Create(timeline, prepared.Document, true, mode);
            var clock = (IPlaybackClock)Activator.CreateInstance(typeof(KeyboardCorpusRunner).GetNestedType("VirtualClock", Hidden), true);
            var sinkType = typeof(KeyboardCorpusRunner).GetNestedType("RecordingKeyboard", Hidden);
            var sink = (IKeyboardSink)Activator.CreateInstance(sinkType, Hidden, null, new object[] { clock }, null);
            var midiSinkType = typeof(KeyboardCorpusRunner).GetNestedType("ForbiddenMidiSink", Hidden);
            var midiSink = (IMidiSink)Activator.CreateInstance(midiSinkType, true);
            var row = new Dictionary<string, object> {
                { "mode", mode.ToString() }, { "source_notes", preparedResult.OriginalNoteCount },
                { "prepared_notes", preparedResult.ResultNoteCount }, { "merged_attacks", preparedResult.MergedAttacks },
                { "shifted_attacks", preparedResult.ShiftedAttacks }, { "maximum_shift_ms", preparedResult.MaximumShiftMs },
                { "analysis", plan.Analysis }, { "round_trip_max_difference_ms", roundTrip },
                { "original_midi_and_workspace_preserved", true }, { "real_keyboard_used", false }, { "game_audio_verified", false }
            };
            bool rejected = false;
            try
            {
                var engine = new PlaybackEngine(prepared, sink, true, () => true, CancellationToken.None,
                    _ => { }, _ => { }, _ => { }, clock, PlaybackOutputRoute.Keyboard, midiSink, -1, true, null, mode, plan);
                if (plan.Analysis.IsOverloaded) throw new InvalidDataException("An overloaded plan was accepted");
                engine.RunAsync(false).GetAwaiter().GetResult();
                object expected = typeof(KeyboardCorpusRunner).GetMethod("ExpectedAttacks", Hidden).Invoke(null, new object[] { prepared });
                foreach (object attack in (IEnumerable)expected)
                {
                    var time = attack.GetType().GetField("TimeMs", Hidden);
                    time.SetValue(attack, (double)time.GetValue(attack) * plan.Analysis.AutomaticTempoScale);
                }
                typeof(KeyboardCorpusRunner).GetMethod("VerifyTrace", Hidden).Invoke(null, new object[] {
                    expected, plan, sink, clock, timeline.DurationMs * plan.Analysis.AutomaticTempoScale, row });
            }
            catch (AutoplayerException)
            {
                if (!plan.Analysis.IsOverloaded || ((ICollection)sinkType.GetField("Events", Hidden).GetValue(sink)).Count != 0) throw;
                rejected = true;
            }
            if ((int)midiSinkType.GetField("Calls", Hidden).GetValue(midiSink) != 0 || Hash(input) != inputHash)
                throw new InvalidDataException("A physical output was attempted or the private source changed");
            row["status"] = rejected ? "safely_rejected_overloaded_before_output" : "replay_verified";
            records.Add(row);
        }
        File.WriteAllText(Path.Combine(output, "summary.json"), Json.Serialize(new {
            passed = true, source_sha256 = inputHash, application_sha256 = Hash(typeof(SongDocument).Assembly.Location),
            native_windows = Environment.OSVersion.Platform == PlatformID.Win32NT, mono = Type.GetType("Mono.Runtime") != null,
            records = records, scope = "Production Prepare for game and playback engine, saved private composition, both existing keyboard modes, virtual clock and recording devices. No live game or native audio output."
        }));
        Console.WriteLine("PASS: private composition prepared, saved/reloaded and checked in both keyboard modes; original input preserved.");
        return 0;
    }
    private static string Hash(string path)
    { using (var h = SHA256.Create()) using (var stream = File.OpenRead(path)) return BitConverter.ToString(h.ComputeHash(stream)).Replace("-", "").ToLowerInvariant(); }
}
