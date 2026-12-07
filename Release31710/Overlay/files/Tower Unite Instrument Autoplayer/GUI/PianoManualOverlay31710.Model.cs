using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    // This model has no native input, game process or audio dependency. Its clock
    // is supplied by the existing manual session; painting never advances it.
    internal sealed class PianoManualOverlaySettings31710
    {
        public PianoManualOverlaySettings31710() { }
        public bool Enabled { get; set; } = true;
        public double CenterX { get; set; } = .45;
        public double Top { get; set; } = .085;
        public double Width { get; set; } = .45;
        public double Height { get; set; } = .36;
        public double Scale { get; set; } = 1;
        public double Opacity { get; set; } = .9;
        public double LookAheadMs { get; set; } = 4000;

        internal PianoManualOverlaySettings31710 ValidatedCopy()
        {
            return new PianoManualOverlaySettings31710 {
                Enabled = Enabled, CenterX = Bound(CenterX, .05, .95, .45),
                Top = Bound(Top, 0, .8, .085), Width = Bound(Width, .3, .9, .45),
                Height = Bound(Height, .2, .65, .36), Scale = Bound(Scale, .75, 1.6, 1),
                Opacity = Bound(Opacity, .35, 1, .9), LookAheadMs = Bound(LookAheadMs, 1500, 8000, 4000)
            };
        }

        private static double Bound(double value, double minimum, double maximum, double fallback)
        { return double.IsNaN(value) || double.IsInfinity(value) ? fallback : Math.Max(minimum, Math.Min(maximum, value)); }

        internal static PianoManualOverlaySettings31710 Load(string path)
        {
            try
            {
                if (!File.Exists(path) || new FileInfo(path).Length > 16384) return new PianoManualOverlaySettings31710();
                return (new JavaScriptSerializer { MaxJsonLength = 16384 }.Deserialize<PianoManualOverlaySettings31710>(
                    File.ReadAllText(path)) ?? new PianoManualOverlaySettings31710()).ValidatedCopy();
            }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException
                || error is ArgumentException || error is InvalidOperationException)
            { return new PianoManualOverlaySettings31710(); }
        }

        internal void Save(string path)
        {
            string directory = Path.GetDirectoryName(Path.GetFullPath(path));
            Directory.CreateDirectory(directory);
            string temporary = Path.Combine(directory, ".overlay-" + Guid.NewGuid().ToString("N") + ".tmp");
            try
            {
                File.WriteAllText(temporary, new JavaScriptSerializer().Serialize(ValidatedCopy()));
                if (File.Exists(path)) File.Replace(temporary, path, null);
                else File.Move(temporary, path);
            }
            finally { if (File.Exists(temporary)) File.Delete(temporary); }
        }
    }

    internal sealed class PianoManualOverlayKey31710
    {
        internal readonly int MidiNote;
        internal readonly char PhysicalKey;
        internal readonly bool IsBlack;
        internal readonly RectangleF Bounds;
        internal PianoManualOverlayKey31710(int pitch, char key, bool black, RectangleF bounds)
        { MidiNote = pitch; PhysicalKey = key; IsBlack = black; Bounds = bounds; }
        internal float CenterX { get { return Bounds.Left + Bounds.Width / 2; } }
    }

    internal sealed class PianoManualOverlayLayout31710
    {
        internal readonly Size Size;
        internal readonly float Scale, Padding, StrikeY;
        internal readonly RectangleF Header, Road, Keyboard, Footer;
        internal readonly PianoManualOverlayKey31710[] Keys;
        private readonly Dictionary<int, PianoManualOverlayKey31710> byPitch;

        internal PianoManualOverlayLayout31710(Size size)
        {
            if (size.Width < 120 || size.Height < 100) throw new ArgumentOutOfRangeException(nameof(size));
            Size = size;
            // Text retains a physical-size floor at 720p/768p. Reducing the
            // note-road height is preferable to losing a key or shrinking labels.
            Scale = Math.Max(.78f, Math.Min(size.Width / 864f, size.Height / 388f));
            Padding = 12 * Scale;
            float headerHeight = 32 * Scale, footerHeight = 23 * Scale, keyHeight = 54 * Scale;
            Header = new RectangleF(Padding, 5 * Scale, size.Width - Padding * 2, headerHeight);
            Footer = new RectangleF(Padding, size.Height - footerHeight, size.Width - Padding * 2, footerHeight);
            Keyboard = new RectangleF(Padding, Footer.Top - keyHeight - 4 * Scale,
                size.Width - Padding * 2, keyHeight);
            StrikeY = Keyboard.Top - 5 * Scale;
            Road = new RectangleF(Padding, Header.Bottom + 7 * Scale,
                size.Width - Padding * 2, Math.Max(1, StrikeY - Header.Bottom - 7 * Scale));
            var keys = new List<PianoManualOverlayKey31710>();
            float whiteWidth = Keyboard.Width / PianoKeyboardLayout.WhiteKeys.Length;
            for (int index = 0; index < PianoKeyboardLayout.WhiteKeys.Length; index++)
            {
                int pitch = PianoKeyboardLayout.GetMidiNote(index, false);
                char physical = PianoKeyboardLayout.WhiteKeys[index];
                keys.Add(new PianoManualOverlayKey31710(pitch, physical, false,
                    new RectangleF(Keyboard.Left + index * whiteWidth, Keyboard.Top, whiteWidth, Keyboard.Height)));
                if (PianoKeyboardLayout.HasBlackKeyAfter(index))
                    keys.Add(new PianoManualOverlayKey31710(pitch + 1, physical, true,
                        new RectangleF(Keyboard.Left + (index + 1) * whiteWidth - whiteWidth * .32f,
                            Keyboard.Top, whiteWidth * .64f, Keyboard.Height * .64f)));
            }
            Keys = keys.OrderBy(key => key.MidiNote).ToArray();
            byPitch = Keys.ToDictionary(key => key.MidiNote);
        }

        internal PianoManualOverlayKey31710 FindKey(int midiNote)
        { PianoManualOverlayKey31710 key; return byPitch.TryGetValue(midiNote, out key) ? key : null; }

        internal float NoteHeadWidth(int midiNote)
        {
            var key = FindKey(midiNote);
            if (key == null) return 0;
            int index = midiNote - PianoKeyboardLayout.LowestMidiNote;
            float distance = float.MaxValue;
            if (index > 0) distance = Math.Min(distance, key.CenterX - Keys[index - 1].CenterX);
            if (index + 1 < Keys.Length) distance = Math.Min(distance, Keys[index + 1].CenterX - key.CenterX);
            float preferred = key.Bounds.Width * (key.IsBlack ? .9f : .66f);
            // Semitone centers are closer than white-key widths. Reserve a real
            // gap so even a 61-note chord has 61 distinguishable note heads.
            return Math.Max(.5f, Math.Min(preferred, distance - 2 * Scale));
        }

        internal static Rectangle Place(Rectangle viewport, PianoManualOverlaySettings31710 source)
        {
            if (viewport.Width <= 0 || viewport.Height <= 0) return Rectangle.Empty;
            var settings = (source ?? new PianoManualOverlaySettings31710()).ValidatedCopy();
            int margin = Math.Min(8, Math.Min(viewport.Width, viewport.Height) / 20);
            // The same 36 white keys remain visible on ultrawide displays. A
            // centered 16:9 width basis prevents excessively stretched keys.
            double widthBasis = Math.Min(viewport.Width, viewport.Height * 16.0 / 9.0);
            int width = Math.Min(viewport.Width - margin * 2,
                Math.Max(Math.Min(648, viewport.Width - margin * 2),
                    (int)Math.Round(widthBasis * settings.Width * settings.Scale)));
            int height = Math.Min(viewport.Height - margin * 2,
                Math.Max(Math.Min(204, viewport.Height - margin * 2),
                    (int)Math.Round(viewport.Height * settings.Height * settings.Scale)));
            width = Math.Max(1, width); height = Math.Max(1, height);
            int x = viewport.Left + (int)Math.Round(viewport.Width * settings.CenterX - width / 2.0);
            int y = viewport.Top + (int)Math.Round(viewport.Height * settings.Top);
            x = Math.Max(viewport.Left + margin, Math.Min(viewport.Right - width - margin, x));
            y = Math.Max(viewport.Top + margin, Math.Min(viewport.Bottom - height - margin, y));
            return new Rectangle(x, y, width, height);
        }
    }

    internal sealed class PianoManualOverlayNote31710
    {
        internal readonly int SourceId, Index, MidiNote;
        internal readonly double StartMs, DurationMs;
        internal readonly char PhysicalKey;
        internal readonly bool High;
        internal double EndMs { get { return StartMs + DurationMs; } }
        internal PianoManualOverlayNote31710(int id, int pitch, double start, double duration, char physical, bool high, int index = -1)
        { SourceId = id; Index = index; MidiNote = pitch; StartMs = start; DurationMs = duration; PhysicalKey = physical; High = high; }
    }

    internal sealed class PianoManualOverlayScore31710
    {
        private readonly PianoManualOverlayNote31710[] notes;
        private readonly double[] maximumEnd;
        private readonly Dictionary<int, PianoManualOverlayNote31710[]> lanes;
        internal int Count { get { return notes.Length; } }
        internal const double RecentMs = 360;
        internal const double MatchWindowMs = ManualPianoStepGuide31710.EarlyWindowMs;

        internal PianoManualOverlayScore31710(IEnumerable<PianoManualOverlayNote31710> source,
            CancellationToken cancellation = default(CancellationToken))
        {
            if (source == null) throw new ArgumentNullException(nameof(source));
            cancellation.ThrowIfCancellationRequested();
            notes = ValidNotes(source, cancellation)
                .OrderBy(note => note.StartMs).ThenBy(note => note.MidiNote).ThenBy(note => note.SourceId)
                .Select((note, index) => {
                    if ((index & 1023) == 0) cancellation.ThrowIfCancellationRequested();
                    return new PianoManualOverlayNote31710(note.SourceId, note.MidiNote,
                        note.StartMs, note.DurationMs, note.PhysicalKey, note.High, index);
                }).ToArray();
            cancellation.ThrowIfCancellationRequested();
            maximumEnd = new double[Math.Max(1, notes.Length * 4)];
            if (notes.Length > 0) BuildMaximumEnd(1, 0, notes.Length, cancellation);
            cancellation.ThrowIfCancellationRequested();
            lanes = notes.GroupBy(note => note.MidiNote).ToDictionary(group => group.Key, group => group.ToArray());
        }

        private static IEnumerable<PianoManualOverlayNote31710> ValidNotes(IEnumerable<PianoManualOverlayNote31710> source, CancellationToken cancellation)
        {
            int index = 0;
            foreach (var note in source)
            {
                if ((index++ & 1023) == 0) cancellation.ThrowIfCancellationRequested();
                if (note != null && note.MidiNote >= PianoKeyboardLayout.LowestMidiNote && note.MidiNote <= PianoKeyboardLayout.HighestMidiNote
                    && Finite(note.StartMs) && Finite(note.DurationMs) && Finite(note.EndMs) && note.StartMs >= 0 && note.DurationMs >= 0)
                    yield return note;
            }
        }

        internal static PianoManualOverlayScore31710 FromTimeline(PlaybackTimeline timeline,
            CancellationToken cancellation = default(CancellationToken))
        {
            if (timeline == null) return new PianoManualOverlayScore31710(new PianoManualOverlayNote31710[0], cancellation);
            return new PianoManualOverlayScore31710(timeline.Voices.Where(voice => voice != null && voice.Event != null)
                .Select(voice => {
                    int pitch = ManualPianoStepGuide31710.ResolvePitch(voice);
                    bool high; char physical = PhysicalCharacter(pitch, out high);
                    return new PianoManualOverlayNote31710(voice.Id, pitch, voice.Event.StartMs,
                        voice.Event.DurationMs, physical, high);
                }), cancellation);
        }

        private static char PhysicalCharacter(int midiNote, out bool high)
        {
            high = false;
            // Display a playable key from the canonical 61-note profile. Saved
            // legacy E-sharp/B-sharp aliases keep their source identity intact.
            for (int index = 0; index < PianoKeyboardLayout.WhiteKeys.Length; index++)
            {
                int pitch = PianoKeyboardLayout.GetMidiNote(index, false);
                if (pitch == midiNote) return PianoKeyboardLayout.WhiteKeys[index];
                if (PianoKeyboardLayout.HasBlackKeyAfter(index) && pitch + 1 == midiNote)
                { high = true; return PianoKeyboardLayout.WhiteKeys[index]; }
            }
            return '?';
        }

        internal PianoManualOverlayNote31710[] Visible(double positionMs, double aheadMs, int limit, out bool truncated)
        {
            if (!Finite(positionMs) || !Finite(aheadMs) || limit < 1)
            { truncated = false; return new PianoManualOverlayNote31710[0]; }
            var result = new List<PianoManualOverlayNote31710>(Math.Min(limit, 128));
            bool more = false;
            if (notes.Length > 0) Query(1, 0, notes.Length, positionMs - RecentMs,
                positionMs + Math.Max(0, aheadMs), limit, result, ref more);
            truncated = more;
            return result.ToArray();
        }

        // The session is the only authority for accepting an attack. A held
        // gate must never accidentally color a nearby future repeat because it
        // happens to be closer to a timestamp.
        internal int MarkAccepted(int pitch, double startMs, bool[] played)
        {
            PianoManualOverlayNote31710[] lane;
            if (!Finite(startMs) || played == null || played.Length != notes.Length || !lanes.TryGetValue(pitch, out lane)) return 0;
            int marked = 0;
            for (int index = LowerBound(lane, startMs); index < lane.Length && lane[index].StartMs == startMs; index++)
            {
                var note = lane[index];
                if (played[note.Index]) continue;
                played[note.Index] = true; marked++;
            }
            return marked;
        }

        internal void RestoreProgress(ManualPianoSession31710 session, bool[] played)
        {
            if (session == null || played == null || played.Length != notes.Length) return;
            foreach (var note in notes) played[note.Index] = session.HasCompletedPitch(note.StartMs, note.MidiNote);
        }

        private static int LowerBound(PianoManualOverlayNote31710[] source, double time)
        {
            int left = 0, right = source.Length;
            while (left < right)
            { int middle = left + (right - left) / 2; if (source[middle].StartMs < time) left = middle + 1; else right = middle; }
            return left;
        }

        private double BuildMaximumEnd(int node, int left, int right, CancellationToken cancellation)
        {
            if ((node & 1023) == 0) cancellation.ThrowIfCancellationRequested();
            if (right - left == 1) return maximumEnd[node] = notes[left].EndMs;
            int middle = left + (right - left) / 2;
            return maximumEnd[node] = Math.Max(BuildMaximumEnd(node * 2, left, middle, cancellation), BuildMaximumEnd(node * 2 + 1, middle, right, cancellation));
        }

        private void Query(int node, int left, int right, double lower, double upper, int limit,
            List<PianoManualOverlayNote31710> result, ref bool more)
        {
            if (more || maximumEnd[node] < lower || notes[left].StartMs > upper) return;
            if (right - left == 1)
            { if (result.Count == limit) more = true; else result.Add(notes[left]); return; }
            int middle = left + (right - left) / 2;
            Query(node * 2, left, middle, lower, upper, limit, result, ref more);
            Query(node * 2 + 1, middle, right, lower, upper, limit, result, ref more);
        }

        private static bool Finite(double value) { return !double.IsNaN(value) && !double.IsInfinity(value); }
    }

    internal sealed class PianoManualOverlayFrame31710
    {
        internal string SongName = "Ручной режим", PauseKey = "F3", StopKey = "F4";
        internal double PositionMs, DurationMs, LookAheadMs = 4000;
        internal bool Paused, Loading, Dense, WaitingForInput;
        internal int RequiredInGroup, CompletedInGroup;
        internal PianoManualOverlayNote31710[] Notes = new PianoManualOverlayNote31710[0];
        internal bool[] Played = new bool[0];
        internal HashSet<int> Held = new HashSet<int>();
        internal HashSet<int> Remaining = new HashSet<int>();
        internal bool IsPlayed(PianoManualOverlayNote31710 note)
        { return note.Index >= 0 && note.Index < Played.Length && Played[note.Index]; }
        internal static string TimeText(double milliseconds)
        {
            double safe = double.IsNaN(milliseconds) || double.IsInfinity(milliseconds) ? 0 : Math.Max(0, milliseconds);
            var time = TimeSpan.FromMilliseconds(Math.Min(24 * 60 * 60 * 1000, safe));
            return ((int)time.TotalMinutes).ToString("00", CultureInfo.InvariantCulture) + ":" + time.Seconds.ToString("00", CultureInfo.InvariantCulture);
        }
    }

    internal static class PianoManualOverlayVisibility31710
    {
        internal static bool ShouldShow(bool enabled, bool sessionReady, bool localPreview, bool ended,
            IntPtr target, IntPtr foreground, bool targetExists, bool targetVisible, bool minimized, Rectangle client)
        {
            return enabled && sessionReady && !localPreview && !ended && target != IntPtr.Zero
                && foreground == target && targetExists && targetVisible && !minimized
                && client.Width >= 320 && client.Height >= 240;
        }
    }
}
