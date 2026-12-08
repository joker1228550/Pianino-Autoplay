using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    /// <summary>
    /// A simplified visual piano covering the 36 base keys this program actually understands
    /// (see Autoplayer.VirtualDictionary) - one "white" key per character of
    /// "1234567890qwertyuiopasdfghjklzxcvbnm", with "black" keys drawn in the standard
    /// C-D-E-F-G-A-B pattern (no black key after the 3rd or 7th key of every group of 7) purely
    /// for a recognisable piano look.
    ///
    /// Automatic playback uses the teal layer. Manual sessions independently show
    /// physically held user keys and accepted notes of the current group in red.
    /// This can be the keyboard-focus target for local recorded-piano sound.
    /// Neither layer asserts game receipt.
    /// </summary>
    public class PianoKeyboardControl : Control
    {
        public const string Keys = PianoKeyboardLayout.WhiteKeys;

        private readonly HashSet<char> activeLowKeys = new HashSet<char>();
        private readonly HashSet<char> activeHighKeys = new HashSet<char>();
        private readonly HashSet<char> pendingLowKeys = new HashSet<char>();
        private readonly HashSet<char> pendingHighKeys = new HashSet<char>();
        private readonly HashSet<char> manualLowKeys31710 = new HashSet<char>();
        private readonly HashSet<char> manualHighKeys31710 = new HashSet<char>();
        private readonly HashSet<char> manualCompletedLowKeys31710 = new HashSet<char>();
        private readonly HashSet<char> manualCompletedHighKeys31710 = new HashSet<char>();
        private readonly HashSet<char> manualExpectedLowKeys3182 = new HashSet<char>();
        private readonly HashSet<char> manualExpectedHighKeys3182 = new HashSet<char>();
        private PianoKeyHighlights3140 midiHighlights;
        private bool hasMidiHighlights;
        private bool manualInputFocus31710;
        private bool physicalKeyLabels31710;
        internal bool PhysicalKeyLabels31710
        {
            get { return physicalKeyLabels31710; }
            set { if (physicalKeyLabels31710 == value) return; physicalKeyLabels31710 = value; Invalidate(); }
        }

        // R2 material matches the external overlay. These are rendering tokens;
        // the physical input mapping and active/completed state stay unchanged.
        private static readonly Color BackgroundColor = PianoManualOverlayStyle3180.Background;
        private static readonly Color WhiteKeyLabelColor = Color.FromArgb(12, 24, 39);
        private static readonly Color BlackKeyLabelColor = PianoManualOverlayStyle3180.Text;
        private static readonly Color ActiveColor = PianoManualOverlayStyle3180.Accent;
        private static readonly Color ActiveHighColor = PianoManualOverlayStyle3180.AccentSecondary;

        public PianoKeyboardControl()
        {
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.UserPaint
                | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw, true);
            BackColor = BackgroundColor;
        }

        internal void SetManualInputFocus31710(bool enabled)
        {
            manualInputFocus31710 = enabled;
            SetStyle(ControlStyles.Selectable, enabled); TabStop = enabled;
        }

        protected override void OnMouseDown(MouseEventArgs e)
        { base.OnMouseDown(e); if (manualInputFocus31710) Focus(); }

        protected override bool IsInputKey(System.Windows.Forms.Keys keyData)
        {
            char ignored;
            return manualInputFocus31710 && ManualPianoSession31710.TryGetBaseCharacter((int)(keyData & System.Windows.Forms.Keys.KeyCode), out ignored)
                || base.IsInputKey(keyData);
        }

        protected override void OnKeyDown(KeyEventArgs e)
        {
            base.OnKeyDown(e);
            char ignored;
            if (manualInputFocus31710 && ManualPianoSession31710.TryGetBaseCharacter((int)e.KeyCode, out ignored))
            { e.Handled = true; e.SuppressKeyPress = true; }
        }

        /// <summary>
        /// Replaces the whole highlighted set at once (one call per note/chord, rather than
        /// separate add/remove calls elsewhere) and repaints. Characters are matched
        /// case-insensitively - callers pass whichever of lowKeys/highKeys a given key belongs
        /// to, not both.
        /// </summary>
        public void SetActiveKeys(IEnumerable<char> lowKeys, IEnumerable<char> highKeys)
        {
            hasMidiHighlights = false;
            pendingLowKeys.Clear();
            pendingHighKeys.Clear();
            if (lowKeys != null)
            {
                foreach (char c in lowKeys) pendingLowKeys.Add(char.ToLowerInvariant(c));
            }
            if (highKeys != null)
            {
                foreach (char c in highKeys) pendingHighKeys.Add(char.ToLowerInvariant(c));
            }
            PublishPendingKeys();
        }

        internal void SetActiveMidiNotes(IReadOnlyList<int> notes, bool paused)
        {
            var next = PianoKeyHighlights3140.FromMidi(notes, paused);
            if (hasMidiHighlights && midiHighlights.SameAs(next)) return;
            midiHighlights = next; hasMidiHighlights = true;
            pendingLowKeys.Clear(); pendingHighKeys.Clear();
            for (int index = 0; index < Keys.Length; index++)
            {
                ulong bit = 1UL << index;
                if ((next.Low & bit) != 0) pendingLowKeys.Add(Keys[index]);
                if ((next.High & bit) != 0) pendingHighKeys.Add(Keys[index]);
            }
            PublishPendingKeys();
        }

        private void PublishPendingKeys()
        {
            if (activeLowKeys.SetEquals(pendingLowKeys) && activeHighKeys.SetEquals(pendingHighKeys)) return;
            activeLowKeys.Clear(); activeHighKeys.Clear();
            activeLowKeys.UnionWith(pendingLowKeys); activeHighKeys.UnionWith(pendingHighKeys);
            Invalidate();
        }

        public void ClearActiveKeys()
        {
            hasMidiHighlights = false;
            if (activeLowKeys.Count == 0 && activeHighKeys.Count == 0)
                return; //Nothing to clear - skip the repaint.
            activeLowKeys.Clear();
            activeHighKeys.Clear();
            Invalidate();
        }

        /// <summary>Red means a real user key is held; it does not assert game receipt.</summary>
        internal void SetManualActiveKeys31710(IEnumerable<ManualPianoKey31710> notes)
        {
            var low = new HashSet<char>(); var high = new HashSet<char>();
            if (notes != null)
                foreach (ManualPianoKey31710 note in notes)
                    (note.High ? high : low).Add(note.BaseCharacter);
            if (manualLowKeys31710.SetEquals(low) && manualHighKeys31710.SetEquals(high)) return;
            manualLowKeys31710.Clear(); manualLowKeys31710.UnionWith(low);
            manualHighKeys31710.Clear(); manualHighKeys31710.UnionWith(high);
            Invalidate();
        }

        internal void ClearManualActiveKeys31710()
        {
            if (manualLowKeys31710.Count == 0 && manualHighKeys31710.Count == 0) return;
            manualLowKeys31710.Clear(); manualHighKeys31710.Clear(); Invalidate();
        }

        /// <summary>Accepted pitches of only the current score group; separate from physical holds.</summary>
        internal void SetManualCompletedPitches31710(IEnumerable<int> pitches)
        {
            var low = new HashSet<char>(); var high = new HashSet<char>();
            if (pitches != null)
                foreach (int pitch in pitches)
                    for (int index = 0; index < PianoKeyboardLayout.WhiteKeys.Length; index++)
                    {
                        int natural = PianoKeyboardLayout.GetMidiNote(index, false);
                        if (pitch == natural) { low.Add(PianoKeyboardLayout.WhiteKeys[index]); break; }
                        if (pitch == natural + 1 && PianoKeyboardLayout.HasBlackKeyAfter(index))
                        { high.Add(PianoKeyboardLayout.WhiteKeys[index]); break; }
                    }
            if (manualCompletedLowKeys31710.SetEquals(low) && manualCompletedHighKeys31710.SetEquals(high)) return;
            manualCompletedLowKeys31710.Clear(); manualCompletedLowKeys31710.UnionWith(low);
            manualCompletedHighKeys31710.Clear(); manualCompletedHighKeys31710.UnionWith(high);
            Invalidate();
        }

        internal void SetManualExpectedPitches3182(IEnumerable<int> pitches)
        {
            var low = new HashSet<char>(); var high = new HashSet<char>();
            if (pitches != null)
                foreach (int pitch in pitches)
                    for (int index = 0; index < PianoKeyboardLayout.WhiteKeys.Length; index++)
                    {
                        int natural = PianoKeyboardLayout.GetMidiNote(index, false);
                        if (pitch == natural) { low.Add(PianoKeyboardLayout.WhiteKeys[index]); break; }
                        if (pitch == natural + 1 && PianoKeyboardLayout.HasBlackKeyAfter(index))
                        { high.Add(PianoKeyboardLayout.WhiteKeys[index]); break; }
                    }
            if (manualExpectedLowKeys3182.SetEquals(low) && manualExpectedHighKeys3182.SetEquals(high)) return;
            manualExpectedLowKeys3182.Clear(); manualExpectedLowKeys3182.UnionWith(low);
            manualExpectedHighKeys3182.Clear(); manualExpectedHighKeys3182.UnionWith(high);
            Invalidate();
        }

        /// <summary>
        /// True for the 5 positions per 7-key group that get a black key drawn after them
        /// (indices 0,1,3,4,5 - i.e. everywhere except after "E" and "B", index 2 and 6).
        /// </summary>
        private static bool HasBlackKeyAfter(int whiteKeyIndex)
        {
            return PianoKeyboardLayout.HasBlackKeyAfter(whiteKeyIndex);
        }

        private string HighKeyLabel31710(char key)
        {
            return physicalKeyLabels31710 && char.IsDigit(key) ? "↑" + key
                : PianoKeyboardLayout.GetHighCharacter(key).ToString();
        }

        //Same repeating major-scale spacing as HasBlackKeyAfter above (C,D,E,F,G,A,B = semitones
        //0,2,4,5,7,9,11 from that group's C), used to map "this is white key
        //index 11" into an actual playable MIDI note number.

        /// <summary>
        /// The MIDI note number for a given white key (by its index into Keys), or one semitone
        /// higher (the drawn black key immediately to its right) when isHigh is true - matching
        /// exactly which visual key lights up for a low vs. high (Shift-held) note, so the sound
        /// and the highlight always agree on which "note" just played.
        /// </summary>
        public static int GetMidiNote(int whiteKeyIndex, bool isHigh)
        {
            return PianoKeyboardLayout.GetMidiNote(whiteKeyIndex, isHigh);
        }

        /// <summary>
        /// A rectangle with square top corners and rounded bottom corners - every real piano key
        /// (and virtualpiano.net's own rendering of one) is shaped this way, unlike the plain
        /// rectangles this control drew before.
        /// </summary>
        private static GraphicsPath RoundedBottomRect(float x, float y, float width, float height, float radius)
        {
            radius = Math.Min(radius, Math.Min(width, height) / 2f);
            GraphicsPath path = new GraphicsPath();
            path.AddLine(x, y, x + width, y);
            path.AddLine(x + width, y, x + width, y + height - radius);
            path.AddArc(x + width - radius * 2, y + height - radius * 2, radius * 2, radius * 2, 0, 90);
            path.AddLine(x + width - radius, y + height, x + radius, y + height);
            path.AddArc(x, y + height - radius * 2, radius * 2, radius * 2, 90, 90);
            path.AddLine(x, y + height - radius, x, y);
            path.CloseFigure();
            return path;
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            base.OnPaint(e);
            if (Width <= 0 || Height <= 0) return;

            Graphics g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.AntiAliasGridFit;
            int count = Keys.Length;
            float whiteWidth = (float)Width / count;
            float whiteHeight = Math.Max(1, Height - 1);
            float blackWidth = Math.Max(2f, whiteWidth * .62f);
            float blackHeight = whiteHeight * .58f;
            // Sizes derive from the actual pixel bounds, so native DPI scaling is
            // already represented and must not be multiplied a second time.
            float fontSize = Math.Max(9f, Math.Min(18f, whiteWidth * .53f));
            float blackFontSize = Math.Max(7f, Math.Min(11f, blackWidth * .72f));
            float shiftFontSize = Math.Max(8f, Math.Min(14f, blackWidth * .84f));
            float whiteRadius = Math.Min(6f, whiteWidth * .25f);
            float blackRadius = Math.Min(4.5f, blackWidth * .25f);
            Color redTop = Color.FromArgb(163, 40, 64), redBottom = Color.FromArgb(249, 77, 101);
            Color paleOutline = PianoManualOverlayStyle3180.Mix(ActiveColor, BlackKeyLabelColor, .68f);
            using (Font keyFont = StudioFonts3180.Bold(fontSize))
            using (Font blackFont = StudioFonts3180.Bold(blackFontSize))
            using (Font shiftFont = new Font("Segoe UI Symbol", shiftFontSize, FontStyle.Regular, GraphicsUnit.Pixel))
            using (Brush whiteLabelBrush = new SolidBrush(WhiteKeyLabelColor))
            using (Brush blackLabelBrush = new SolidBrush(BlackKeyLabelColor))
            using (Pen whiteBorder = new Pen(Color.FromArgb(170, paleOutline), 1f))
            using (Pen redBorder = new Pen(Color.FromArgb(245, 255, 137, 147), 1f))
            using (Pen expectedBorder = new Pen(StudioTheme.Accent, 1.8f))
            using (Pen blackBorder = new Pen(Color.FromArgb(175, 87, 124, 160), 1f))
            using (StringFormat centered = new StringFormat {
                Alignment = StringAlignment.Center, LineAlignment = StringAlignment.Center,
                FormatFlags = StringFormatFlags.NoWrap, Trimming = StringTrimming.None })
            {
                for (int i = 0; i < count; i++)
                {
                    char c = Keys[i];
                    float x = i * whiteWidth;
                    bool legacyShift = activeHighKeys.Contains(c) && !HasBlackKeyAfter(i);
                    bool manualShift = manualHighKeys31710.Contains(c) && !HasBlackKeyAfter(i);
                    bool manual = manualLowKeys31710.Contains(c) || manualCompletedLowKeys31710.Contains(c) || manualShift;
                    bool expected = !manual && manualExpectedLowKeys3182.Contains(c);
                    bool active = activeLowKeys.Contains(c) || legacyShift || manual;
                    float bodyWidth = Math.Max(.5f, whiteWidth - 1);
                    using (GraphicsPath path = RoundedBottomRect(x, 0, bodyWidth, whiteHeight, whiteRadius))
                    using (LinearGradientBrush fill = new LinearGradientBrush(new RectangleF(x, 0, whiteWidth, whiteHeight),
                        manual ? redTop : expected ? Color.FromArgb(55, 180, 191) : active ? ActiveColor : Color.FromArgb(70, 91, 115),
                        manual ? redBottom : expected ? StudioTheme.Accent : active ? ActiveHighColor : Color.FromArgb(160, 185, 207), LinearGradientMode.Vertical))
                    {
                        g.FillPath(fill, path);
                        g.DrawPath(manual ? redBorder : expected ? expectedBorder : whiteBorder, path);
                    }
                    if (bodyWidth > 4)
                        using (Pen lip = new Pen(Color.FromArgb(160, manual ? Color.FromArgb(255, 174, 181)
                            : PianoManualOverlayStyle3180.Mix(ActiveColor, ActiveHighColor, .42f)), 1f))
                            g.DrawLine(lip, x + 2, whiteHeight - 2.1f, x + bodyWidth - 2, whiteHeight - 2.1f);
                    string keyLabel = legacyShift || manualShift ? HighKeyLabel31710(c)
                        : physicalKeyLabels31710 ? char.ToUpperInvariant(c).ToString() : c.ToString();
                    g.DrawString(keyLabel, keyFont, manual ? Brushes.White : whiteLabelBrush,
                        new RectangleF(x, whiteHeight - fontSize * 1.85f, bodyWidth, fontSize * 1.6f), centered);
                }

                for (int i = 0; i < count - 1; i++)
                {
                    if (!HasBlackKeyAfter(i)) continue;
                    float centerX = (i + 1) * whiteWidth, bx = centerX - blackWidth / 2f;
                    bool manual = manualHighKeys31710.Contains(Keys[i]) || manualCompletedHighKeys31710.Contains(Keys[i]);
                    bool expected = !manual && manualExpectedHighKeys3182.Contains(Keys[i]);
                    bool active = activeHighKeys.Contains(Keys[i]) || manual;
                    using (GraphicsPath shadow = RoundedBottomRect(bx - .8f, 1.5f, blackWidth + 1.6f, blackHeight, blackRadius))
                    using (Brush brush = new SolidBrush(Color.FromArgb(140, 0, 0, 0))) g.FillPath(brush, shadow);
                    using (GraphicsPath path = RoundedBottomRect(bx, 0, blackWidth, blackHeight, blackRadius))
                    using (LinearGradientBrush fill = new LinearGradientBrush(new RectangleF(bx, 0, blackWidth, blackHeight),
                        manual ? redTop : expected ? Color.FromArgb(35, 122, 145) : active ? ActiveHighColor : Color.FromArgb(22, 36, 61),
                        manual ? PianoManualOverlayRenderer31710.Pressed : expected ? Color.FromArgb(29, 66, 94) : active ? ActiveColor : Color.FromArgb(5, 10, 22), LinearGradientMode.Vertical))
                    {
                        g.FillPath(fill, path);
                        g.DrawPath(manual ? redBorder : expected ? expectedBorder : blackBorder, path);
                    }
                    if (blackWidth > 4)
                        using (Pen highlight = new Pen(Color.FromArgb(125, manual ? Color.FromArgb(255, 174, 181) : ActiveColor), .8f))
                            g.DrawLine(highlight, bx + 2, 1.3f, bx + blackWidth - 2, 1.3f);
                    if (physicalKeyLabels31710)
                    {
                        // Like the full-range overlay, show Shift and its base key
                        // separately; US punctuation is never mistaken for a new key.
                        float labelHeight = Math.Min(blackHeight - 2, shiftFontSize + blackFontSize + 4);
                        float labelTop = Math.Max(1, (blackHeight - labelHeight) / 2);
                        g.DrawString("⇧", shiftFont, expected || manual ? Brushes.White : blackLabelBrush,
                            new RectangleF(bx, labelTop, blackWidth, shiftFontSize + 2), centered);
                        g.DrawString(char.ToUpperInvariant(Keys[i]).ToString(), blackFont, expected || manual ? Brushes.White : blackLabelBrush,
                            new RectangleF(bx, labelTop + shiftFontSize + 2, blackWidth, blackFontSize + 2), centered);
                    }
                    else
                        g.DrawString(HighKeyLabel31710(Keys[i]), blackFont,
                            manual ? Brushes.White : active ? whiteLabelBrush : blackLabelBrush,
                            new RectangleF(bx, blackHeight - blackFontSize * 1.85f, blackWidth, blackFontSize * 1.6f), centered);
                }
            }
        }

    }
}
