using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Utilities;

internal static class ManualPiano31710RegressionTests
{
    internal static void Run(Action<bool, string> check)
    {
        MappingAndEdges(check);
        ClockAndPause(check);
        PassiveHook(check);
        CompleteMidiRange(check);
        RecordedAudio(check);
    }

    private static void MappingAndEdges(Action<bool, string> check)
    {
        // Independent expected chromatic/natural pitch sequence. The physical
        // key is its virtual-key code, never a layout-dependent typed symbol.
        const string physical = "1234567890qwertyuiopasdfghjklzxcvbnm";
        int[] naturals = { 0, 2, 4, 5, 7, 9, 11 };
        var observed = new HashSet<int>();
        for (int index = 0; index < physical.Length; index++)
        {
            int vk = char.ToUpperInvariant(physical[index]);
            int pitch = 36 + index / 7 * 12 + naturals[index % 7];
            var session = new ManualPianoSession31710();
            var white = session.KeyDown(vk, false, false);
            check(white != null && white.MidiNote == pitch && white.BaseCharacter == physical[index] && !white.High
                && ReferenceEquals(session.KeyUp(vk), white) && session.ActiveCount == 0,
                "31710 physical white VK " + vk + " down/up preserves MIDI " + pitch);
            observed.Add(white.MidiNote);
            bool black = index < physical.Length - 1 && index % 7 != 2 && index % 7 != 6;
            if (!black) continue;
            var high = session.KeyDown(vk, true, false);
            check(high != null && high.MidiNote == pitch + 1 && high.High && ReferenceEquals(session.KeyUp(vk), high),
                "31710 Shift physical VK " + vk + " down/up preserves MIDI " + (pitch + 1) + " without keyboard-layout symbols");
            observed.Add(high.MidiNote);
        }
        check(observed.SetEquals(Enumerable.Range(36, 61)), "31710 every one of the 61 VirtualPiano MIDI pitches C2–C7 has a physical key combination");

        var keys = new ManualPianoSession31710();
        var first = keys.KeyDown((int)Keys.D2, true, false);
        var second = keys.KeyDown((int)Keys.Q, false, false);
        for (int repeat = 0; repeat < 1000; repeat++) keys.KeyDown((int)Keys.D2, false, false);
        check(keys.AttackCount == 2 && keys.ActiveCount == 2 && first.MidiNote == 39 && second.MidiNote == 53,
            "31710 two-key chords remain held while a thousand autorepeats create no extra attacks or Shift changes");
        keys.KeyUp((int)Keys.LShiftKey);
        check(ReferenceEquals(keys.KeyUp((int)Keys.D2), first) && keys.ActiveKeys().Single() == second,
            "31710 releasing Shift before the note releases the original latched black pitch without releasing a chord neighbour");
        check(keys.KeyDown((int)Keys.W, false, false, true) == null && keys.KeyUp((int)Keys.Q, true) == null && keys.ActiveCount == 1,
            "31710 injected down/up events neither create notes nor release a physical note");
        check(keys.KeyDown((int)Keys.A, false, true) == null && keys.KeyDown((int)Keys.A, false, false) == null,
            "31710 a note initially pressed with Ctrl/Alt/Win cannot become an attack merely by releasing the modifier");
        keys.KeyUp((int)Keys.A);
        check(keys.KeyDown((int)Keys.A, false, false) != null && keys.KeyDown((int)Keys.NumPad1, false, false) == null,
            "31710 a fresh unmodified physical edge is accepted and unrelated numpad keys stay outside the piano mapping");
        keys.End();
        check(keys.ActiveCount == 0 && keys.KeyDown((int)Keys.S, false, false) == null && keys.KeyUp((int)Keys.Q) == null,
            "31710 ending a manual session clears every held pitch and rejects late input");
    }

    private static void ClockAndPause(Action<bool, string> check)
    {
        double now = 100;
        var session = new ManualPianoSession31710("Clock fixture", 17, 1000, () => now);
        var pressed = session.KeyDown((int)Keys.A, false, false);
        now = 350; session.SetPaused(true); double paused = session.PositionMs;
        now = 800;
        check(paused == 250 && session.PositionMs == paused && session.ActiveCount == 0 && session.IsPaused,
            "31710 pause freezes elapsed musical time and immediately releases the whole manual chord");
        session.KeyDown((int)Keys.S, false, false); session.SetPaused(false);
        check(session.KeyDown((int)Keys.A, false, false) == null && session.KeyDown((int)Keys.S, false, false) == null,
            "31710 held keys from before/during pause cannot reattack after resume without a real key-up");
        now = 950;
        check(session.PositionMs == 400 && !session.IsPaused && session.SongName == "Clock fixture" && session.DocumentRevision == 17,
            "31710 resume retains the same selected-song identity and advances from the retained position");
        now = 900;
        check(session.PositionMs == 400, "31710 a backward clock observation cannot move the manual playhead backwards");
        session.KeyUp((int)Keys.A); session.KeyUp((int)Keys.S);
        check(session.KeyDown((int)Keys.S, true, false) != null, "31710 a release and new press after resume starts a new latched note");
        now = 5000;
        check(session.PositionMs == 1000, "31710 the reference playhead stops at the selected composition duration");
        session.End(); now += 1000;
        check(session.IsEnded && session.PositionMs == 1000 && session.ActiveCount == 0,
            "31710 Stop freezes the playhead and clears notes while preserving the session's score reference");
    }

    private static void PassiveHook(Action<bool, string> check)
    {
        using (var hook = new GlobalKeyboardHook(false))
        {
            var edges = new List<GlobalKeyboardHook.PhysicalKeyEventArgs31710>();
            hook.PhysicalKeyChanged31710 += (sender, edge) => edges.Add(edge);
            Func<int, Keys, uint, bool> send = (message, key, flags) => hook.ProcessKeyMessage(message,
                new GlobalKeyboardHook.KeyboardHookData { VirtualKey = (uint)key, Flags = flags });
            bool swallowed = send(0x100, Keys.LShiftKey, 0) | send(0x100, Keys.D2, 0);
            for (int i = 0; i < 1000; i++) swallowed |= send(0x100, Keys.D2, 0);
            send(0x101, Keys.LShiftKey, 0); send(0x101, Keys.D2, 0);
            check(!swallowed && edges.Count == 4 && edges[1].IsDown && edges[1].Shift && !edges[3].Shift,
                "31710 the global observer forwards physical piano keys unchanged and emits only real down/up edges");
            int count = edges.Count;
            send(0x100, Keys.Q, 0x10); send(0x101, Keys.Q, 0x02);
            check(edges.Count == count, "31710 injected events are filtered before the passive piano observer");
            send(0x100, Keys.LControlKey, 0); send(0x100, Keys.W, 0); send(0x101, Keys.W, 0); send(0x101, Keys.LControlKey, 0);
            check(edges[edges.Count - 3].OtherModifier && !hook.PhysicalModifiersDown,
                "31710 piano events carry physical modifier state and key-up leaves the hook clean");
            hook.HookedKeys.Add(Keys.F3);
            hook.KeyDown += (sender, args) => args.Handled = true;
            check(send(0x100, Keys.F3, 0) && send(0x101, Keys.F3, 0),
                "31710 adding passive note observation preserves the existing handled shortcut key pair");
        }
    }

    private static void CompleteMidiRange(Action<bool, string> check)
    {
        string path = Path.Combine(Path.GetTempPath(), "manual-all-61-" + Guid.NewGuid().ToString("N") + ".mid");
        try
        {
            using (var track = new MemoryStream())
            {
                // Format 0, quarter = 480 ticks, 120 BPM. Every key has one
                // distinct onset and release; no density-reduction is needed.
                byte[] tempo = { 0, 0xff, 0x51, 3, 7, 0xa1, 0x20 }; track.Write(tempo, 0, tempo.Length);
                for (int pitch = 36; pitch <= 96; pitch++)
                {
                    byte[] note = { 0, 0x90, (byte)pitch, 100, 0x83, 0x60, 0x80, (byte)pitch, 0 };
                    track.Write(note, 0, note.Length);
                }
                byte[] end = { 0, 0xff, 0x2f, 0 }; track.Write(end, 0, end.Length);
                using (var file = File.Create(path))
                {
                    byte[] header = Encoding.ASCII.GetBytes("MThd"); file.Write(header, 0, header.Length);
                    Big(file, 6, 4); Big(file, 0, 2); Big(file, 1, 2); Big(file, 480, 2);
                    byte[] marker = Encoding.ASCII.GetBytes("MTrk"); file.Write(marker, 0, marker.Length);
                    Big(file, (int)track.Length, 4); track.Position = 0; track.CopyTo(file);
                }
            }
            MidiImportResult imported = MidiImporter.ConvertMidiFile(path, new List<int> { 0 });
            var expected = Enumerable.Range(36, 61).ToArray();
            check(imported.NativeNoteCount == 61 && imported.TimedNotes.Select(note => note.MidiNoteNumber).SequenceEqual(expected)
                && imported.KeyboardSkippedNoteCount == 0 && imported.SkippedOutOfRangeCount == 0 && imported.KeyboardOctaveFoldedNoteCount == 0,
                "31710 synthetic MIDI import preserves all 61 in-range pitches and reports no skips or octave folding");
            var document = new SongDocument { Notes = SongDocumentCodec.BuildTimedNotation(imported.TimedNotes),
                TimedNotes = imported.TimedNotes, MidiEvents = imported.MidiEvents, DurationMs = imported.DurationMs,
                MidiSourceName = imported.MidiSourceName, KeyboardAdaptationVersion = imported.KeyboardAdaptationVersion };
            PlaybackTimeline timeline = PlaybackTimeline.Create(SongDocumentCodec.Prepare(document), false, CancellationToken.None);
            var session = new ManualPianoSession31710(timeline, "Все 61 клавиша", 42, document.Notes);
            check(ReferenceEquals(session.Timeline, timeline) && timeline.Voices.Count == 61
                && timeline.Voices.Select(voice => voice.Event.MidiNoteNumber).SequenceEqual(expected),
                "31710 the exact imported manual/HUD timeline contains every MIDI pitch 36–96 without silent note loss");
            check(timeline.Voices.All(voice => { char physical; return ManualPianoSession31710.TryGetBaseCharacter((int)voice.Key.NoteToPlay, out physical)
                    && PianoKeyboardLayout.GetMidiNote(PianoKeyboardLayout.WhiteKeys.IndexOf(physical), voice.Key.IsHighNote) == voice.Event.MidiNoteNumber; })
                && session.DurationMs == timeline.DurationMs && session.SourceNotation == document.Notes,
                "31710 score pitches, physical-key projection and the manual/HUD clock use one complete selected composition");
        }
        finally { if (File.Exists(path)) File.Delete(path); }
    }

    private static void RecordedAudio(Action<bool, string> check)
    {
        PianoSampleBank315 bank = PianoSampleBank315.GetShared(CancellationToken.None);
        var mixer = new ManualPianoMixer31710(bank); var pcm = new short[ManualPianoAudio31710.FramesPerBuffer];
        mixer.NoteOn(65, 60); mixer.NoteOn(65, 60); mixer.NoteOn(66, 64);
        bool audible = false;
        for (int i = 0; i < 12; i++) { mixer.Read(pcm, .8f); audible |= pcm.Any(sample => sample != 0); }
        check(audible && mixer.ActiveVoices == 2, "31710 a manual chord renders actual recorded piano samples without duplicate held-key voices");
        mixer.Read(pcm, 0); mixer.Read(pcm, 0);
        check(pcm.All(sample => sample == 0), "31710 changing manual preview volume to zero takes effect on the existing stream");
        mixer.NoteOff(65); mixer.NoteOff(66);
        for (int i = 0; i < 200; i++) mixer.Read(pcm, .8f);
        check(mixer.ActiveVoices == 0 && pcm.All(sample => sample == 0), "31710 every key-up releases its recorded voice and leaves silence after its release tail");
        for (int i = 0; i < 200; i++) mixer.NoteOn(i, 60);
        check(mixer.ActiveVoices == ManualPianoMixer31710.MaximumVoices, "31710 sustained manual/release voices remain bounded under input bursts");
        mixer.Silence(); mixer.Read(pcm, 1);
        check(mixer.ActiveVoices == 0 && pcm.All(sample => sample == 0), "31710 pause/focus cleanup immediately clears all manual PCM voices");

        RecordedAudioStress3182(bank, check);
        var device = new Device(); var audio = new ManualPianoAudio31710(() => device, token => bank);
        using (var cancellation = new CancellationTokenSource())
        {
            Task running = audio.RunAsync(cancellation.Token);
            check(audio.Ready.Wait(5000) && device.OpenCount == 1, "31710 manual audio reports Ready only after its single PCM device is open");
            audio.NoteOn(65, 60); audio.Volume = .3f; audio.NoteOff(65); audio.Silence();
            cancellation.Cancel();
            try { running.GetAwaiter().GetResult(); } catch (OperationCanceledException) { }
            audio.Dispose(); audio.Dispose();
            check(device.Disposed == 1 && device.Resets >= 1 && device.OpenThread == device.DisposeThread,
                "31710 cancellation releases the PCM device once on its owner worker, including repeated Dispose");
        }
        foreach (bool failOpen in new[] { true, false })
        {
            var broken = new Device { FailOpen = failOpen, FailWrite = !failOpen };
            var failedAudio = new ManualPianoAudio31710(() => broken, token => bank);
            Task failedRun = failedAudio.RunAsync(CancellationToken.None);
            bool reported = false;
            try { failedRun.GetAwaiter().GetResult(); }
            catch (InvalidOperationException error) { reported = error.Message == (failOpen ? "fixture open failure" : "fixture write failure"); }
            bool readyCorrect = failOpen ? failedAudio.Ready.IsFaulted : failedAudio.Ready.Status == TaskStatus.RanToCompletion;
            if (failedAudio.Ready.IsFaulted) { var observedFailure = failedAudio.Ready.Exception; }
            failedAudio.Dispose();
            check(reported && readyCorrect && broken.Disposed == 1 && broken.Resets >= 1 && broken.OpenThread == broken.DisposeThread,
                "31710 " + (failOpen ? "Open" : "Write") + " failure is reported and releases the failed PCM device on its owner thread");
        }
    }

    private static void RecordedAudioStress3182(PianoSampleBank315 bank, Action<bool, string> check)
    {
        var mixer = new ManualPianoMixer31710(bank);
        var pcm = new short[ManualPianoAudio31710.FramesPerBuffer];
        var samples = new List<short>();
        double worstMs = 0, totalMs = 0;
        int maximum = 0, audibleBlocks = 0, boundaryMaximum = 0, adjacentMaximum = 0;
        short previous = 0; bool hasPrevious = false;
        for (int i = 0; i < 61; i++) mixer.NoteOn(i, 36 + i);
        for (int block = 0; block < 125; block++)
        {
            if (block == 25 || block == 50)
                for (int i = 0; i < 61; i++) { mixer.NoteOff(i); mixer.NoteOn(i, 36 + i); }
            if (block == 75) for (int i = 0; i < 61; i++) mixer.NoteOff(i);
            long start = System.Diagnostics.Stopwatch.GetTimestamp();
            mixer.Read(pcm, 1);
            double ms = (System.Diagnostics.Stopwatch.GetTimestamp() - start) * 1000.0 / System.Diagnostics.Stopwatch.Frequency;
            worstMs = Math.Max(worstMs, ms); totalMs += ms;
            if (pcm.Any(x => Math.Abs((int)x) > 40)) audibleBlocks++;
            if (hasPrevious) boundaryMaximum = Math.Max(boundaryMaximum, Math.Abs((int)pcm[0] - previous));
            for (int i = 0; i < pcm.Length; i++)
            {
                maximum = Math.Max(maximum, Math.Abs((int)pcm[i]));
                if (i > 0) adjacentMaximum = Math.Max(adjacentMaximum, Math.Abs((int)pcm[i] - pcm[i - 1]));
            }
            previous = pcm[pcm.Length - 1]; hasPrevious = true;
            samples.AddRange(pcm);
        }
        check(ManualPianoAudio31710.FramesPerBuffer == PianoPcmRenderer.FramesPerBuffer,
            "3182 manual PCM uses 20ms buffers like the recorded automatic preview");
        check(maximum > 100 && maximum <= 29491 && audibleBlocks >= 75 && mixer.ActiveVoices == 0,
            "3182 all 61 pitches and rapid repeated chords retain audible PCM and release without clipping");
        check(boundaryMaximum <= adjacentMaximum + 1,
            "3182 PCM block seams introduce no larger step than the actual recorded waveform");
        check(totalMs < 125 * 20,
            "3182 dense recorded-piano mixing stays faster than real time: avg " + (totalMs / 125).ToString("F2") + " ms; max " + worstMs.ToString("F2"));
        string directory = Environment.GetEnvironmentVariable("PIANINO_MANUAL31710_SCREENSHOTS");
        if (!string.IsNullOrEmpty(directory))
        {
            Directory.CreateDirectory(directory);
            using (var writer = new BinaryWriter(File.Create(Path.Combine(directory, "manual-audio3182.wav"))))
            {
                int bytes = checked(samples.Count * 2);
                writer.Write(Encoding.ASCII.GetBytes("RIFF")); writer.Write(36 + bytes);
                writer.Write(Encoding.ASCII.GetBytes("WAVEfmt ")); writer.Write(16); writer.Write((ushort)1); writer.Write((ushort)1);
                writer.Write(PianoPcmRenderer.SampleRate); writer.Write(PianoPcmRenderer.SampleRate * 2);
                writer.Write((ushort)2); writer.Write((ushort)16); writer.Write(Encoding.ASCII.GetBytes("data")); writer.Write(bytes);
                foreach (short sample in samples) writer.Write(sample);
            }
        }
    }

    private sealed class Device : IPreviewAudioDevice
    {
        internal int OpenCount, Resets, Disposed, OpenThread, DisposeThread;
        internal bool FailOpen, FailWrite;
        public long PlayedFrames { get { return 0; } }
        public void Open(int sampleRate, int framesPerBuffer)
        { OpenCount++; OpenThread = Thread.CurrentThread.ManagedThreadId; if (FailOpen) throw new InvalidOperationException("fixture open failure"); }
        public void Write(short[] samples, int count, CancellationToken cancellation)
        { if (FailWrite) throw new InvalidOperationException("fixture write failure"); cancellation.WaitHandle.WaitOne(2); cancellation.ThrowIfCancellationRequested(); }
        public void Drain(CancellationToken cancellation, Action<long> reportPosition) { }
        public void Reset() { Resets++; }
        public void Dispose() { Disposed++; DisposeThread = Thread.CurrentThread.ManagedThreadId; }
    }
    private static void Big(Stream stream, int value, int bytes)
    { for (int index = bytes - 1; index >= 0; index--) stream.WriteByte((byte)(value >> (index * 8))); }
}
