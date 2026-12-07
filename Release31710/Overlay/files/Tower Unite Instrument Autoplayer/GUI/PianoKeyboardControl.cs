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
        private PianoKeyHighlights3140 midiHighlights;
        private bool hasMidiHighlights;
        private bool manualInputFocus31710;
        private bool physicalKeyLabels31710;
        internal bool PhysicalKeyLabels31710
        {
            get { return physicalKeyLabels31710; }
            set { if (physicalKeyLabels31710 == value) return; physicalKeyLabels31710 = value; Invalidate(); }
        }

        private static readonly Color BackgroundColor = Color.FromArgb(24, 24, 27);
        private static readonly Color WhiteKeyColor = Color.White;
        private static readonly Color BlackKeyColor = Color.FromArgb(32, 32, 36);
        private static readonly Color KeyBorderColor = Color.FromArgb(90, 90, 96);
        private static readonly Color WhiteKeyLabelColor = Color.FromArgb(60, 60, 66);
        private static readonly Color BlackKeyLabelColor = Color.FromArgb(210, 210, 216);
        //Virtual Piano's own accent orange (see the SELECT SONG / JUST PLAY header on the real
        //site) - reused here so a highlighted key reads as "this program's version of the same
        //highlight", not an unrelated colour choice.
        private static readonly Color ActiveColor = StudioTheme.Accent;
        private static readonly Color ActiveHighColor = Color.FromArgb(144, 239, 222);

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
            if (Width <= 0 || Height <= 0)
                return;

            Graphics g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.ClearTypeGridFit;

            int count = Keys.Length;
            float whiteWidth = (float)Width / count;
            float whiteHeight = Height;
            float blackWidth = Math.Max(2f, whiteWidth * 0.62f);
            float blackHeight = whiteHeight * 0.58f;
            float fontSize = Math.Max(6f, Math.Min(13f, whiteWidth * 0.42f));
            float whiteRadius = Math.Min(6f, whiteWidth * 0.25f);
            float blackRadius = Math.Min(4f, blackWidth * 0.25f);

            using (Font keyFont = new Font("Segoe UI", fontSize, FontStyle.Bold))
            using (Brush whiteLabelBrush = new SolidBrush(WhiteKeyLabelColor))
            using (Brush blackLabelBrush = new SolidBrush(BlackKeyLabelColor))
            using (Pen whiteBorder = new Pen(Color.FromArgb(150, 150, 150)))
            using (Pen blackBorder = new Pen(Color.FromArgb(10, 10, 10)))
            using (StringFormat centered = new StringFormat { Alignment = StringAlignment.Center })
            {
                //White keys first, left to right - a soft top-to-bottom gradient (bright white
                //easing into a pale grey) rather than a single flat fill, so they read as glossy
                //physical keys the same way virtualpiano.net's own do, not flat coloured tiles.
                for (int i = 0; i < count; i++)
                {
                    char c = Keys[i];
                    float x = i * whiteWidth;
                    bool legacyShift = activeHighKeys.Contains(c) && !HasBlackKeyAfter(i);
                    bool manualShift = manualHighKeys31710.Contains(c) && !HasBlackKeyAfter(i);
                    bool manual = manualLowKeys31710.Contains(c) || manualCompletedLowKeys31710.Contains(c) || manualShift;
                    bool active = activeLowKeys.Contains(c) || legacyShift || manual;

                    using (GraphicsPath path = RoundedBottomRect(x, 0, whiteWidth - 1, whiteHeight, whiteRadius))
                    {
                        Color top = manual ? Color.FromArgb(236, 75, 91) : active ? ActiveColor : Color.White;
                        Color bottom = manual ? Color.FromArgb(178, 38, 57) : active ? Color.FromArgb(58, 186, 167) : Color.FromArgb(221, 221, 226);
                        using (LinearGradientBrush fill = new LinearGradientBrush(
                            new RectangleF(x, 0, whiteWidth, whiteHeight), top, bottom, LinearGradientMode.Vertical))
                        {
                            g.FillPath(fill, path);
                        }
                        g.DrawPath(whiteBorder, path);
                    }

                    string keyLabel = legacyShift || manualShift ? HighKeyLabel31710(c) : c.ToString();
                    g.DrawString(keyLabel, keyFont, active ? Brushes.White : whiteLabelBrush,
                        x + whiteWidth / 2f, whiteHeight - fontSize * 1.7f, centered);
                }

                //Black keys on top, standard piano C-D-E-F-G-A-B spacing - same idea, a dark
                //gradient rather than a flat fill.
                for (int i = 0; i < count - 1; i++)
                {
                    if (!HasBlackKeyAfter(i))
                        continue;

                    float centerX = (i + 1) * whiteWidth;
                    float bx = centerX - blackWidth / 2f;
                    bool manual = manualHighKeys31710.Contains(Keys[i]) || manualCompletedHighKeys31710.Contains(Keys[i]);
                    bool active = activeHighKeys.Contains(Keys[i]) || manual;

                    using (GraphicsPath path = RoundedBottomRect(bx, 0, blackWidth, blackHeight, blackRadius))
                    {
                        Color top = manual ? Color.FromArgb(236, 75, 91) : active ? ActiveHighColor : Color.FromArgb(60, 60, 64);
                        Color bottom = manual ? Color.FromArgb(178, 38, 57) : active ? Color.FromArgb(57, 170, 155) : Color.FromArgb(12, 12, 14);
                        using (LinearGradientBrush fill = new LinearGradientBrush(
                            new RectangleF(bx, 0, blackWidth, blackHeight), top, bottom, LinearGradientMode.Vertical))
                        {
                            g.FillPath(fill, path);
                        }
                        g.DrawPath(blackBorder, path);
                    }

                    //The label - matching virtualpiano.net's own convention of showing the
                    //uppercase (Shift-held) character on the black key itself, e.g. Q above q.
                    //Missing entirely before this was the actual bug: every white key already
                    //had its own label drawn below, but nothing ever called DrawString for the
                    //black keys at all.
                    g.DrawString(HighKeyLabel31710(Keys[i]), keyFont,
                        manual ? Brushes.White : active ? Brushes.Black : blackLabelBrush,
                        centerX, blackHeight - fontSize * 1.7f, centered);
                }
            }
        }
    }
}
