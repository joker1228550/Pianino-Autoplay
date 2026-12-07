using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;
using DarkUI.Controls;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    // Adaptation of the MIT-licensed DarkUI Example controls. All button roles
    // retain the upstream interaction model with Pianino's shared surface/focus.
    // One themed list control preserves native keyboard/dropdown behavior while
    // DarkUI owns painting of the closed value and every popup row.
    internal sealed class StudioComboBox : DarkComboBox
    {
        internal StudioComboBox()
        {
            ((ComboBox)this).DropDownStyle = ComboBoxStyle.DropDownList;
            AccessibleRole = AccessibleRole.ComboBox;
            IntegralHeight = true;
            MaxDropDownItems = 12;
        }
        public new ComboBoxStyle DropDownStyle
        {
            get { return ((ComboBox)this).DropDownStyle; }
            set { ((ComboBox)this).DropDownStyle = value; }
        }
        protected override void OnFontChanged(EventArgs e)
        {
            base.OnFontChanged(e);
            if (Font != null) ItemHeight = Math.Max(Font.Height + StudioVisuals312.Scale(6, StudioTheme.DpiScale(this)), 18);
        }
        protected override void OnPaint(PaintEventArgs e)
        {
            float scale = StudioTheme.DpiScale(this);
            Color textColor = Enabled ? StudioTheme.Text : StudioTheme.Disabled;
            e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
            e.Graphics.Clear(StudioVisuals312.BackgroundFor(Parent));
            var surface = new RectangleF(.5f * scale, .5f * scale, Math.Max(0, Width - scale), Math.Max(0, Height - scale));
            StudioNeonVisuals3180.Gradient(e.Graphics, surface, StudioTheme.Input, Color.FromArgb(14, 22, 38), 7 * scale);
            StudioNeonVisuals3180.Outline(e.Graphics, surface, 7 * scale,
                Focused && ShowFocusCues ? StudioTheme.Accent : StudioTheme.Border,
                Focused && ShowFocusCues ? StudioTheme.AccentSecondary : StudioTheme.Border, false, scale);
            int arrow = Math.Min(Height, StudioVisuals312.Scale(20, scale));
            int inset = StudioVisuals312.Scale(6, scale);
            StudioIcons3150.Draw(e.Graphics, new Rectangle(Math.Max(0, Width - arrow - inset), (Height - arrow) / 2, arrow, arrow),
                StudioIcon3150.ChevronDown, Enabled ? StudioTheme.Accent : StudioTheme.Disabled);
            TextRenderer.DrawText(e.Graphics, SelectedItem == null ? Text : GetItemText(SelectedItem), Font,
                new Rectangle(inset, 0, Math.Max(0, Width - arrow - inset * 3), Height), textColor,
                TextFormatFlags.SingleLine | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
        }

        protected override void OnDrawItem(DrawItemEventArgs e)
        {
            if (e.Index < 0 || e.Index >= Items.Count) return;
            bool selected = (e.State & (DrawItemState.Selected | DrawItemState.Focus)) != 0;
            using (var fill = new SolidBrush(selected ? StudioTheme.Selection : StudioTheme.Raised)) e.Graphics.FillRectangle(fill, e.Bounds);
            TextRenderer.DrawText(e.Graphics, GetItemText(Items[e.Index]), Font, Rectangle.Inflate(e.Bounds, -7, 0),
                !Enabled ? StudioTheme.Disabled : selected ? StudioTheme.Accent : StudioTheme.Text,
                TextFormatFlags.SingleLine | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
            if ((e.State & DrawItemState.Focus) != 0) ControlPaint.DrawFocusRectangle(e.Graphics,
                Rectangle.Inflate(e.Bounds, -1, -1), StudioTheme.Focus, StudioTheme.Selection);
        }
    }

    internal enum StudioButtonRole { Normal, Primary, Stop }

    internal static class StudioTextMeasurement3151
    {
        internal static TextFormatFlags Flags(bool wrap)
        { return TextFormatFlags.NoPrefix | (wrap ? TextFormatFlags.WordBreak : TextFormatFlags.SingleLine); }

        internal static Size Measure(IDeviceContext dc, string caption, Font font, int width, bool wrap)
        {
            return string.IsNullOrEmpty(caption) ? Size.Empty : TextRenderer.MeasureText(dc, caption, font,
                new Size(Math.Max(1, width), int.MaxValue), Flags(wrap));
        }

        internal static Graphics ExistingGraphics(Control control)
        {
            // Do not create a control/window handle during construction just to
            // measure text. The first real ancestor DC replaces this fallback.
            Control owner = control;
            while (owner != null && !owner.IsHandleCreated) owner = owner.Parent;
            return owner == null ? Graphics.FromHwnd(IntPtr.Zero) : owner.CreateGraphics();
        }
    }

    // The exact rectangles and flags consumed by OnPaint. A fit check concerns
    // the full caption even when an explicitly enabled ellipsis would hide it.
    internal sealed class StudioButtonLayout3151
    {
        internal Rectangle ContentBounds { get; }
        internal Rectangle TextBounds { get; }
        internal Rectangle IconBounds { get; }
        internal Size NaturalTextSize { get; }
        internal Size TextSize { get; }
        internal Font TextFont { get; }
        internal TextFormatFlags TextFlags { get; }
        internal TextFormatFlags MeasureFlags { get; }
        internal bool FitsCaption { get; }
        internal bool HasIcon { get { return !IconBounds.IsEmpty; } }
        internal bool UsesEllipsis { get; }

        internal StudioButtonLayout3151(Rectangle content, Rectangle text, Rectangle icon,
            Size naturalTextSize, Size textSize, TextFormatFlags textFlags, TextFormatFlags measureFlags,
            bool fitsCaption, bool usesEllipsis, Font textFont)
        {
            ContentBounds = content; TextBounds = text; IconBounds = icon;
            NaturalTextSize = naturalTextSize; TextSize = textSize;
            TextFont = textFont;
            TextFlags = textFlags; MeasureFlags = measureFlags;
            FitsCaption = fitsCaption; UsesEllipsis = usesEllipsis;
        }
    }

    internal sealed class StudioButton : DarkButton
    {
        private StudioButtonRole role;
        internal StudioButtonRole Role
        {
            get { return role; }
            set { if (role == value) return; role = value; Invalidate(); }
        }
        internal bool Compact { get; set; }
        internal Font RenderFont3151 { get { return Font; } }
        private bool wrapCaption;
        // Action captions are one line unless the owner deliberately provides
        // enough height for a wrapped caption. Explicit line breaks also opt in.
        internal bool WrapCaption
        {
            get { return wrapCaption; }
            set
            {
                if (wrapCaption == value) return;
                wrapCaption = value; Invalidate(); Parent?.PerformLayout(this, nameof(WrapCaption));
            }
        }
        private StudioIcon3150 glyph3150;
        internal StudioIcon3150 Glyph3150
        {
            get { return glyph3150; }
            set
            {
                if (glyph3150 == value) return;
                bool measured = glyph3150 == StudioIcon3150.None || value == StudioIcon3150.None;
                glyph3150 = value; Invalidate();
                if (measured) Parent?.PerformLayout(this, nameof(Glyph3150));
            }
        }
        private bool selected;
        internal bool Selected
        {
            get { return selected; }
            set { if (selected == value) return; selected = value; Invalidate();
                if (IsHandleCreated) AccessibilityNotifyClients(AccessibleEvents.StateChange, -1); }
        }
        // Reserve transport labels at the same width. Playback state changes
        // must not make the surrounding action row wrap or move its neighbors.
        internal string[] ReservedCaptions { get; set; }

        internal StudioButton()
        {
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint
                | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw, true);
            Height = StudioTheme.ButtonHeight;
            Font = StudioTheme.ButtonFont;
            Padding = new Padding(12, 4, 12, 4);
            MinimumSize = new Size(28, 28);
            ((Button)this).TextAlign = ContentAlignment.MiddleCenter;
        }

        public new FlatStyle FlatStyle { get { return ((Button)this).FlatStyle; } set { ((Button)this).FlatStyle = value; } }
        public new FlatButtonAppearance FlatAppearance { get { return ((Button)this).FlatAppearance; } }
        public new bool UseVisualStyleBackColor { get { return ((Button)this).UseVisualStyleBackColor; } set { ((Button)this).UseVisualStyleBackColor = value; } }
        public new bool AutoEllipsis { get { return ((Button)this).AutoEllipsis; } set { ((Button)this).AutoEllipsis = value; } }
        public new ContentAlignment TextAlign { get { return ((Button)this).TextAlign; } set { ((Button)this).TextAlign = value; } }

        protected override void OnPaint(PaintEventArgs e)
        {
            // Only painting changes. The native button interaction, accessible
            // action and measured/reserved-caption layout remain production code.
            e.Graphics.Clear(StudioVisuals312.BackgroundFor(Parent));
            e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
            float scale = StudioTheme.DpiScale(this);
            bool primary = Role == StudioButtonRole.Primary, destructive = Role == StudioButtonRole.Stop;
            bool hot = ButtonState == DarkControlState.Hover, pressed = ButtonState == DarkControlState.Pressed;
            var bounds = new RectangleF(3 * scale, 3 * scale, Math.Max(0, Width - 6 * scale), Math.Max(0, Height - 6 * scale));
            Color first = primary ? Color.FromArgb(91, 246, 242) : destructive ? Color.FromArgb(48, 24, 44)
                : Selected ? Color.FromArgb(26, 65, 79) : Color.FromArgb(29, 43, 68);
            Color second = primary ? Color.FromArgb(92, 184, 239) : destructive ? Color.FromArgb(30, 18, 34)
                : Selected ? Color.FromArgb(33, 38, 72) : Color.FromArgb(18, 28, 48);
            if (!Enabled) { first = Color.FromArgb(22, 31, 49); second = Color.FromArgb(16, 24, 39); }
            else if (pressed) { first = StudioNeonVisuals3180.Mix(first, StudioTheme.Background, .16f); second = StudioNeonVisuals3180.Mix(second, StudioTheme.Background, .12f); }
            else if (hot) { first = StudioNeonVisuals3180.Mix(first, Color.White, .09f); second = StudioNeonVisuals3180.Mix(second, StudioTheme.AccentSecondary, .10f); }
            StudioNeonVisuals3180.Gradient(e.Graphics, bounds, first, second, 10 * scale, primary || Selected ? 8 : 90);
            Color line = !Enabled ? StudioTheme.Border : destructive ? StudioTheme.Error
                : primary || hot || Selected || Focused ? StudioTheme.Accent : Color.FromArgb(74, 108, 143);
            Color end = primary || hot || Selected || Focused ? StudioTheme.AccentSecondary : Color.FromArgb(57, 73, 104);
            StudioNeonVisuals3180.Outline(e.Graphics, bounds, 10 * scale, line, end,
                Enabled && (primary || hot || Selected || Focused), scale);
            if (Width > 28 * scale)
                using (var shine = new Pen(Color.FromArgb(primary ? 65 : 18, Color.White), Math.Max(1, scale)))
                    e.Graphics.DrawLine(shine, 14 * scale, 5 * scale, Width - 14 * scale, 5 * scale);
            Color foreground = !Enabled ? StudioTheme.Disabled : primary ? Color.FromArgb(5, 24, 39)
                : destructive ? StudioTheme.Error : Selected ? StudioTheme.Accent : StudioTheme.Text;
            StudioButtonLayout3151 layout = GetContentLayout3151(e.Graphics);
            if (layout.HasIcon)
            {
                if (Glyph3150 != StudioIcon3150.None) StudioIcons3150.Draw(e.Graphics, layout.IconBounds, Glyph3150, foreground);
                else e.Graphics.DrawImage(Image, layout.IconBounds);
            }
            int chevron = Glyph3150 == StudioIcon3150.None && (Text == "‹" || Text == "←") ? -1
                : Glyph3150 == StudioIcon3150.None && (Text == "›" || Text == "→") ? 1 : 0;
            if (chevron != 0)
            {
                float cx = Width / 2f, cy = Height / 2f + (pressed ? scale : 0);
                using (var pen = new Pen(foreground, Math.Max(1.5f, 2 * scale))
                    { StartCap = LineCap.Round, EndCap = LineCap.Round, LineJoin = LineJoin.Round })
                    e.Graphics.DrawLines(pen, new[] { new PointF(cx - chevron * 3 * scale, cy - 5 * scale),
                        new PointF(cx + chevron * 3 * scale, cy), new PointF(cx - chevron * 3 * scale, cy + 5 * scale) });
            }
            else if (layout.TextBounds.Width > 0 && layout.TextBounds.Height > 0 && !string.IsNullOrEmpty(Text))
                TextRenderer.DrawText(e.Graphics, Text, layout.TextFont, layout.TextBounds, foreground, layout.TextFlags);
            if (Focused && ShowFocusCues)
                using (var path = StudioVisuals312.Rounded(new RectangleF(6 * scale, 6 * scale,
                    Math.Max(0, Width - 12 * scale), Math.Max(0, Height - 12 * scale)), 7 * scale))
                using (var pen = new Pen(primary ? StudioTheme.Background : StudioTheme.Focus, Math.Max(1, scale))
                    { DashStyle = DashStyle.Dot }) e.Graphics.DrawPath(pen, path);
        }

        private bool WrapsCaption3151(string caption)
        { return WrapCaption || caption.IndexOf('\r') >= 0 || caption.IndexOf('\n') >= 0; }

        private TextFormatFlags CaptionMeasureFlags3151(string caption)
        {
            // Retain GDI's default glyph-overhang padding in both measurement
            // and drawing. NoPadding in only the icon measurement made the
            // painted text rectangle smaller than DrawText's actual need.
            return StudioTextMeasurement3151.Flags(WrapsCaption3151(caption));
        }

        private Size MeasureCaption3151(IDeviceContext dc, string caption, int width)
        {
            return StudioTextMeasurement3151.Measure(dc, caption, RenderFont3151, width, WrapsCaption3151(caption));
        }

        private TextFormatFlags HorizontalFlags3151()
        {
            switch (TextAlign)
            {
                case ContentAlignment.TopLeft: case ContentAlignment.MiddleLeft: case ContentAlignment.BottomLeft:
                    return TextFormatFlags.Left;
                case ContentAlignment.TopRight: case ContentAlignment.MiddleRight: case ContentAlignment.BottomRight:
                    return TextFormatFlags.Right;
                default: return TextFormatFlags.HorizontalCenter;
            }
        }

        private int VerticalOffset3151(int available, int height)
        {
            int spare = Math.Max(0, available - height);
            switch (TextAlign)
            {
                case ContentAlignment.TopLeft: case ContentAlignment.TopCenter: case ContentAlignment.TopRight: return 0;
                case ContentAlignment.BottomLeft: case ContentAlignment.BottomCenter: case ContentAlignment.BottomRight: return spare;
                default: return spare / 2;
            }
        }

        private int IconWidth3151(float scale)
        { return Glyph3150 == StudioIcon3150.None && Image == null ? 0 : StudioVisuals312.Scale(20, scale); }

        private bool IconFits3151(string caption, Size natural, int contentWidth, int icon, int gap)
        {
            if (icon <= 0 || icon > contentWidth) return false;
            if (caption.Length == 0) return true;
            // A decorative icon may yield to a full single-line action label.
            // Explicit wrapping reserves a real adjacent text column instead.
            return WrapsCaption3151(caption) ? contentWidth > icon + gap : natural.Width + icon + gap <= contentWidth;
        }

        internal StudioButtonLayout3151 GetContentLayout3151(Graphics graphics)
        {
            if (graphics == null) throw new ArgumentNullException(nameof(graphics));
            string caption = Text ?? "";
            bool wrap = WrapsCaption3151(caption);
            TextFormatFlags measureFlags = CaptionMeasureFlags3151(caption);
            TextFormatFlags horizontal = HorizontalFlags3151();
            TextFormatFlags flags = measureFlags | horizontal | TextFormatFlags.PreserveGraphicsClipping;
            if (AutoEllipsis) flags |= TextFormatFlags.EndEllipsis;
            int left = Math.Min(ClientSize.Width, Padding.Left), top = Math.Min(ClientSize.Height, Padding.Top);
            var content = new Rectangle(left, top, Math.Max(0, ClientSize.Width - left - Padding.Right),
                Math.Max(0, ClientSize.Height - top - Padding.Bottom));
            Size natural = MeasureCaption3151(graphics, caption, int.MaxValue);
            Rectangle text = content, iconBounds = Rectangle.Empty;
            float scale = StudioTheme.DpiScale(this);
            int icon = Math.Min(content.Height, IconWidth3151(scale));
            int gap = caption.Length == 0 ? 0 : StudioVisuals312.Scale(7, scale);
            if (IconFits3151(caption, natural, content.Width, icon, gap))
            {
                int combined = Math.Min(content.Width, natural.Width + icon + gap);
                int groupLeft = horizontal == TextFormatFlags.Left ? content.Left
                    : horizontal == TextFormatFlags.Right ? content.Right - combined : content.Left + (content.Width - combined) / 2;
                iconBounds = new Rectangle(groupLeft, content.Top + VerticalOffset3151(content.Height, icon), icon, icon);
                text = new Rectangle(groupLeft + icon + gap, content.Top, Math.Max(0, combined - icon - gap), content.Height);
            }
            Size measured = wrap ? MeasureCaption3151(graphics, caption, text.Width) : natural;
            bool fits = caption.Length == 0 || (text.Width > 0 && text.Height > 0
                && measured.Width <= text.Width && measured.Height <= text.Height);
            if (wrap)
            {
                // GDI only honours DT_VCENTER together with DT_SINGLELINE.
                // Centre the measured multiline block ourselves instead.
                int height = Math.Min(text.Height, measured.Height);
                text = new Rectangle(text.Left, text.Top + VerticalOffset3151(text.Height, height), text.Width, height);
            }
            else
            {
                switch (TextAlign)
                {
                    case ContentAlignment.TopLeft: case ContentAlignment.TopCenter: case ContentAlignment.TopRight: break;
                    case ContentAlignment.BottomLeft: case ContentAlignment.BottomCenter: case ContentAlignment.BottomRight:
                        flags |= TextFormatFlags.Bottom; break;
                    default: flags |= TextFormatFlags.VerticalCenter; break;
                }
            }
            return new StudioButtonLayout3151(content, text, iconBounds, natural, measured, flags, measureFlags,
                fits, AutoEllipsis && !fits, RenderFont3151);
        }

        public override Size GetPreferredSize(Size proposedSize)
        {
            using (Graphics graphics = StudioTextMeasurement3151.ExistingGraphics(this))
            {
                float scale = StudioTheme.DpiScale(this);
                int icon = IconWidth3151(scale), gap = StudioVisuals312.Scale(7, scale);
                var captions = new System.Collections.Generic.List<string> { Text ?? "" };
                if (ReservedCaptions != null) foreach (string caption in ReservedCaptions) captions.Add(caption ?? "");
                var naturalSizes = new Size[captions.Count];
                int naturalWidth = StudioVisuals312.Scale(28, scale);
                for (int index = 0; index < captions.Count; index++)
                {
                    string caption = captions[index];
                    Size natural = MeasureCaption3151(graphics, caption, int.MaxValue);
                    naturalSizes[index] = natural;
                    naturalWidth = Math.Max(naturalWidth, natural.Width + Padding.Horizontal + icon
                        + (icon > 0 && caption.Length > 0 ? gap : 0));
                }
                int width = proposedSize.Width > 0 ? Math.Min(naturalWidth, proposedSize.Width) : naturalWidth;
                int available = Math.Max(0, width - Padding.Horizontal), textHeight = 0;
                for (int index = 0; index < captions.Count; index++)
                {
                    string caption = captions[index];
                    Size natural = naturalSizes[index];
                    int reserve = IconFits3151(caption, natural, available, icon, gap) ? icon + (caption.Length == 0 ? 0 : gap) : 0;
                    Size measured = WrapsCaption3151(caption) ? MeasureCaption3151(graphics, caption, available - reserve) : natural;
                    textHeight = Math.Max(textHeight, measured.Height);
                }
                return new Size(width, Math.Max(StudioVisuals312.Scale(Compact ? 28 : StudioTheme.ButtonHeight, scale),
                    Math.Max(textHeight, icon) + Padding.Vertical + StudioVisuals312.Scale(Compact ? 2 : 8, scale)));
            }
        }

        protected override AccessibleObject CreateAccessibilityInstance()
        { return new StudioButtonAccessibility3140(this); }
        private sealed class StudioButtonAccessibility3140 : ButtonBase.ButtonBaseAccessibleObject
        {
            private readonly StudioButton button;
            internal StudioButtonAccessibility3140(StudioButton button) : base(button) { this.button = button; }
            public override string DefaultAction { get { return "Нажать"; } }
            public override AccessibleRole Role { get { return AccessibleRole.PushButton; } }
            public override void DoDefaultAction() { if (button.Enabled) button.PerformClick(); }
            public override AccessibleStates State
            { get { return base.State | (button.Selected ? AccessibleStates.Selected : AccessibleStates.None); } }
        }
    }

    internal sealed class StudioSectionPanel : DarkSectionPanel
    {
        // Preserve the DarkUI container contract while giving headings and
        // content a quiet surface rather than a second full rectangular frame.
        public StudioSectionPanel()
        {
            // DarkSectionPanel already enables OptimizedDoubleBuffer, so setting
            // DoubleBuffered again would not restore the panel's background flag.
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint
                | ControlStyles.OptimizedDoubleBuffer, true);
            Resize += (sender, args) => UpdateHeaderSpace();
            FontChanged += (sender, args) => UpdateHeaderSpace();
        }

        private int HeaderHeight { get { return Math.Max((int)(36 * StudioTheme.DpiScale(this)), Font.Height + 16); } }
        private void UpdateHeaderSpace()
        {
            int inset = Math.Max(8, (int)(12 * StudioTheme.DpiScale(this)));
            var next = new Padding(inset, string.IsNullOrWhiteSpace(SectionHeader) ? inset : HeaderHeight, inset, inset);
            if (((Panel)this).Padding != next) ((Panel)this).Padding = next;
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            int h = HeaderHeight;
            e.Graphics.Clear(StudioVisuals312.BackgroundFor(Parent));
            StudioVisuals312.Surface(e.Graphics, ClientRectangle, StudioTheme.Panel, 10 * StudioTheme.DpiScale(this));
            TextRenderer.DrawText(e.Graphics, SectionHeader, StudioTheme.StrongFont,
                new Rectangle(Padding.Left, 0, Math.Max(0, Width - Padding.Horizontal), h),
                StudioTheme.Text, TextFormatFlags.SingleLine | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
        }
    }
}
