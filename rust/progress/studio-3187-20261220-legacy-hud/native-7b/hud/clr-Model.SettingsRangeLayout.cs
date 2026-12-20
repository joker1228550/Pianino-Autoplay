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
    // Version 2 extends the existing profile; the original serialized keys stay readable.
    internal sealed class PianoManualOverlaySettings31710
    {
        internal const double DefaultCenterX = 757.0 / 1673.0;
        internal const double DefaultTop = 80.0 / 940.0;
        internal const double DefaultWidth = 744.0 / 1673.0;
        internal const double DefaultHeight = 337.0 / 940.0;
        public int Version { get; set; } = 2;
        public bool Enabled { get; set; } = true;
        public bool AllKeys { get; set; }
        public double CenterX { get; set; } = DefaultCenterX;
        public double Top { get; set; } = DefaultTop;
        public double Width { get; set; } = DefaultWidth;
        public double Height { get; set; } = DefaultHeight;
        public double Scale { get; set; } = 1;
        public double Opacity { get; set; } = .78;
        public double LookAheadMs { get; set; } = 4000;

        internal PianoManualOverlaySettings31710 ValidatedCopy()
        {
            return new PianoManualOverlaySettings31710 {
                Version = 2, Enabled = Enabled, AllKeys = AllKeys,
                CenterX = Bound(CenterX, 0, 1, DefaultCenterX), Top = Bound(Top, 0, 1, DefaultTop),
                Width = Bound(Width, .25, .9, DefaultWidth), Height = Bound(Height, .18, .75, DefaultHeight),
                Scale = Bound(Scale, .7, 1.4, 1), Opacity = Bound(Opacity, .25, .95, .78),
                LookAheadMs = Bound(LookAheadMs, 2000, 8000, 4000)
            };
        }
        internal void ResetPlacement()
        { CenterX = DefaultCenterX; Top = DefaultTop; Width = DefaultWidth; Height = DefaultHeight; Scale = 1; }
        private static double Bound(double value, double minimum, double maximum, double fallback)
        { return double.IsNaN(value) || double.IsInfinity(value) ? fallback : Math.Max(minimum, Math.Min(maximum, value)); }
        internal static PianoManualOverlaySettings31710 Load(string path)
        {
            try
            {
                if (!File.Exists(path) || new FileInfo(path).Length > 16384) return new PianoManualOverlaySettings31710();
                string json = File.ReadAllText(path);
                var serializer = new JavaScriptSerializer { MaxJsonLength = 16384 };
                var result = serializer.Deserialize<PianoManualOverlaySettings31710>(json) ?? new PianoManualOverlaySettings31710();
                var fields = serializer.Deserialize<Dictionary<string, object>>(json);
                if (fields != null && !fields.ContainsKey("Version"))
                {
                    // Only previous factory defaults migrate to the approved R2 placement/material.
                    // A user's custom anchor, dimensions, auto-show choice and opacity survive.
                    if (result.CenterX == .45) result.CenterX = DefaultCenterX;
                    if (result.Top == .085) result.Top = DefaultTop;
                    if (result.Width == .45) result.Width = DefaultWidth;
                    if (result.Height == .36) result.Height = DefaultHeight;
                    if (result.Opacity == .9) result.Opacity = .78;
                }
                return result.ValidatedCopy();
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

    // Immutable for a complete prepared score: accepting part of a chord never moves a lane.
    internal sealed class PianoManualOverlayRange31710
    {
        internal readonly int FirstWhite, WhiteCount;
        internal static readonly PianoManualOverlayRange31710 Complete = new PianoManualOverlayRange31710(0, 36);
        internal static readonly PianoManualOverlayRange31710 Reference = new PianoManualOverlayRange31710(10, 10);
        internal PianoManualOverlayRange31710(int first, int count)
        {
            if (first < 0 || count < 1 || first + count > PianoKeyboardLayout.WhiteKeys.Length)
                throw new ArgumentOutOfRangeException(nameof(first));
            FirstWhite = first; WhiteCount = count;
        }
        internal static PianoManualOverlayRange31710 ForPitches(IEnumerable<int> pitches)
        {
            int first = 36, last = -1;
            foreach (int pitch in pitches ?? Enumerable.Empty<int>())
            {
                if (pitch < PianoKeyboardLayout.LowestMidiNote || pitch > PianoKeyboardLayout.HighestMidiNote)
                    throw new InvalidOperationException("Подготовленная нота выходит за диапазон C2–C7: " + pitch + ". Проверьте параметры партии.");
                for (int index = 0; index < PianoKeyboardLayout.WhiteKeys.Length; index++)
                {
                    int natural = PianoKeyboardLayout.GetMidiNote(index, false);
                    bool black = PianoKeyboardLayout.HasBlackKeyAfter(index) && pitch == natural + 1;
                    if (pitch != natural && !black) continue;
                    first = Math.Min(first, index); last = Math.Max(last, index + (black ? 1 : 0)); break;
                }
            }
            if (last < 0 || first >= 10 && last <= 19) return Reference;
            int count = Math.Max(10, last - first + 1);
            first = Math.Min(first, PianoKeyboardLayout.WhiteKeys.Length - count);
            return new PianoManualOverlayRange31710(first, count);
        }
        internal double WidthFactor { get { return WhiteCount <= 10 ? 1 : 1 + (WhiteCount - 10) * (1600.0 / 854.0 - 1) / 26; } }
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
        internal readonly PianoManualOverlayRange31710 Range;
        private readonly Dictionary<int, PianoManualOverlayKey31710> byPitch;
        internal PianoManualOverlayLayout31710(Size size) : this(size, PianoManualOverlayRange31710.Complete) { }
        internal PianoManualOverlayLayout31710(Size size, PianoManualOverlayRange31710 range)
        {
            if (size.Width < 120 || size.Height < 100) throw new ArgumentOutOfRangeException(nameof(size));
            Size = size; Range = range ?? PianoManualOverlayRange31710.Reference;
            Scale = size.Height / 337f; Padding = 23 * Scale; StrikeY = 210 * Scale;
            Header = new RectangleF(22 * Scale, 6 * Scale, size.Width - 44 * Scale, 38 * Scale);
            Road = new RectangleF(23 * Scale, 45 * Scale, size.Width - 45 * Scale, 165 * Scale);
            Keyboard = new RectangleF(33 * Scale, 210.7f * Scale, size.Width - 63 * Scale, 75.3f * Scale);
            Footer = new RectangleF(24 * Scale, 301 * Scale, size.Width - 47 * Scale, 27 * Scale);
            var keys = new List<PianoManualOverlayKey31710>();
            float step = Keyboard.Width / Range.WhiteCount, gap = Math.Min(3 * Scale, step * .055f);
            for (int i = 0; i < Range.WhiteCount; i++)
            {
                int index = Range.FirstWhite + i, pitch = PianoKeyboardLayout.GetMidiNote(index, false);
                char physical = PianoKeyboardLayout.WhiteKeys[index];
                keys.Add(new PianoManualOverlayKey31710(pitch, physical, false,
                    new RectangleF(Keyboard.Left + i * step + gap / 2, Keyboard.Top, step - gap, Keyboard.Height)));
                if (PianoKeyboardLayout.HasBlackKeyAfter(index) && i + 1 < Range.WhiteCount)
                {
                    float blackWidth = Math.Min(40 * Scale, step * .59f);
                    keys.Add(new PianoManualOverlayKey31710(pitch + 1, physical, true,
                        new RectangleF(Keyboard.Left + (i + 1) * step - blackWidth / 2, 212.2f * Scale, blackWidth, 37.5f * Scale)));
                }
            }
            Keys = keys.OrderBy(key => key.MidiNote).ToArray(); byPitch = Keys.ToDictionary(key => key.MidiNote);
        }
        internal PianoManualOverlayKey31710 FindKey(int pitch)
        { PianoManualOverlayKey31710 key; return byPitch.TryGetValue(pitch, out key) ? key : null; }
        internal float NoteHeadWidth(int pitch)
        {
            var key = FindKey(pitch); if (key == null) return 0;
            int index = Array.IndexOf(Keys, key); float distance = float.MaxValue;
            if (index > 0) distance = Math.Min(distance, key.CenterX - Keys[index - 1].CenterX);
            if (index + 1 < Keys.Length) distance = Math.Min(distance, Keys[index + 1].CenterX - key.CenterX);
            return Math.Max(.5f, Math.Min(key.Bounds.Width * (key.IsBlack ? .9f : .735f), distance - 2 * Scale));
        }
        internal static RectangleF CompleteButton(Size size)
        { float scale = size.Height / 337f; return new RectangleF(size.Width - 116 * scale, 10 * scale, 93 * scale, 26 * scale); }
        internal static Rectangle Place(Rectangle viewport, PianoManualOverlaySettings31710 source)
        { return Place(viewport, source, source != null && source.AllKeys ? PianoManualOverlayRange31710.Complete : PianoManualOverlayRange31710.Reference); }
        internal static Rectangle Place(Rectangle viewport, PianoManualOverlaySettings31710 source, PianoManualOverlayRange31710 range)
        {
            if (viewport.Width <= 0 || viewport.Height <= 0) return Rectangle.Empty;
            var settings = (source ?? new PianoManualOverlaySettings31710()).ValidatedCopy();
            range = range ?? PianoManualOverlayRange31710.Reference;
            double factor = Math.Min(viewport.Width / 1673.0, viewport.Height / 940.0) * settings.Scale;
            int margin = Math.Min(8, Math.Min(viewport.Width, viewport.Height) / 20);
            double width = settings.Width * 1673 * factor * range.WidthFactor, height = settings.Height * 940 * factor;
            // Preserve the chosen aspect. A broad range is widened before reducing the common scale.
            double shrink = Math.Min(1, Math.Min(Math.Min(viewport.Width * .9, viewport.Width - 2 * margin) / Math.Max(1, width),
                (viewport.Height - 2 * margin) / Math.Max(1, height)));
            int w = Math.Max(1, (int)Math.Round(width * shrink)), h = Math.Max(1, (int)Math.Round(height * shrink));
            int x = viewport.Left + (int)Math.Round(viewport.Width * settings.CenterX - width * shrink / 2.0);
            int y = viewport.Top + (int)Math.Round(viewport.Height * settings.Top);
            x = Math.Max(viewport.Left + margin, Math.Min(viewport.Right - w - margin, x));
            y = Math.Max(viewport.Top + margin, Math.Min(viewport.Bottom - h - margin, y));
            return new Rectangle(x, y, w, h);
        }
        internal static bool IsReadable(Rectangle bounds, PianoManualOverlayRange31710 range)
        {
            if (bounds.Width < 500 || bounds.Height < 226) return false;
            var layout = new PianoManualOverlayLayout31710(bounds.Size, range);
            return layout.Keyboard.Width / layout.Range.WhiteCount >= 18;
        }
        internal static void Remember(Rectangle bounds, Rectangle viewport, PianoManualOverlayRange31710 range, PianoManualOverlaySettings31710 settings)
        {
            if (viewport.Width <= 0 || viewport.Height <= 0 || bounds.Width <= 0 || bounds.Height <= 0) return;
            double factor = Math.Min(viewport.Width / 1673.0, viewport.Height / 940.0) * settings.Scale;
            settings.CenterX = (bounds.Left + bounds.Width / 2.0 - viewport.Left) / viewport.Width;
            settings.Top = (bounds.Top - viewport.Top) / (double)viewport.Height;
            settings.Width = bounds.Width / (1673 * factor * (range ?? PianoManualOverlayRange31710.Reference).WidthFactor);
            settings.Height = bounds.Height / (940 * factor);
        }
    }

}
