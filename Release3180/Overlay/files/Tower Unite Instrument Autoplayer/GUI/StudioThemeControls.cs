using System;
using System.Drawing;
using System.Linq;
using System.Runtime.CompilerServices;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    internal static class StudioTheme
    {
        public static readonly Color Background = Color.FromArgb(8, 13, 25);
        public static readonly Color Panel = Color.FromArgb(17, 26, 45);
        public static readonly Color Raised = Color.FromArgb(25, 38, 62);
        public static readonly Color Input = Color.FromArgb(8, 13, 25);
        public static readonly Color Text = Color.FromArgb(244, 247, 255);
        public static readonly Color Muted = Color.FromArgb(161, 178, 205);
        public static readonly Color Border = Color.FromArgb(47, 65, 92);
        public static readonly Color Accent = Color.FromArgb(88, 245, 245);
        public static readonly Color AccentSecondary = Color.FromArgb(169, 139, 255);
        // Focus/error text retain the established 6:1 control contrast gate.
        // Decorative violet and manual pressed-key red remain the R2 tokens.
        public static readonly Color Focus = Color.FromArgb(176, 148, 255);
        public static readonly Color SubtleBorder = Color.FromArgb(31, 46, 70);
        public static readonly Color Error = Color.FromArgb(255, 103, 136);
        public static readonly Color Danger = Color.FromArgb(255, 91, 126);
        public static readonly Color Warning = Color.FromArgb(255, 208, 119);
        public static readonly Color Success = Color.FromArgb(99, 230, 176);
        public static readonly Color Selection = Color.FromArgb(27, 43, 66);
        public static readonly Color Disabled = Color.FromArgb(101, 118, 144);
        private sealed class TextStyle { internal int Role; }
        private static readonly ConditionalWeakTable<Control, TextStyle> textStyles = new ConditionalWeakTable<Control, TextStyle>();
        private static readonly System.Collections.Generic.Dictionary<int, Font[]> fonts = new System.Collections.Generic.Dictionary<int, Font[]>();
        internal static int TextScalePercent { get; private set; } = 100;
        private static Font[] Fonts
        {
            get
            {
                Font[] value;
                if (!fonts.TryGetValue(TextScalePercent, out value))
                {
                    float scale = TextScalePercent / 100f;
                    value = new[] { ControlFont(StudioFonts3180.Regular(15 * scale)), ControlFont(StudioFonts3180.Medium(15 * scale)),
                        ControlFont(StudioFonts3180.Regular(15 * scale)), ControlFont(StudioFonts3180.Regular(11 * scale)),
                        ControlFont(StudioFonts3180.Display(23 * scale)), ControlFont(StudioFonts3180.Regular(11 * scale)),
                        ControlFont(StudioFonts3180.Display(21 * scale)), ControlFont(StudioFonts3180.Medium(14 * scale)) };
                    fonts.Add(TextScalePercent, value);
                }
                return value;
            }
        }
        public static Font BodyFont { get { return Fonts[0]; } }
        public static Font StrongFont { get { return Fonts[1]; } }
        public static Font NoteFont { get { return Fonts[2]; } }
        public static Font NavigationNumberFont { get { return Fonts[3]; } }
        public static Font TitleFont { get { return Fonts[4]; } }
        public static Font CaptionFont { get { return Fonts[5]; } }
        public static Font BrandFont { get { return Fonts[6]; } }
        public static Font ButtonFont { get { return Fonts[7]; } }
        public static Font MenuFont { get { return Fonts[7]; } }
        private static Font ControlFont(Font pixelFont)
        {
            // Retain the production native-control DPI contract while matching
            // the approved pixel sizes exactly at 96 DPI. Drawing APIs remain px.
            using (pixelFont) return new Font(pixelFont.FontFamily, pixelFont.Size * 72f / 96f, pixelFont.Style, GraphicsUnit.Point);
        }
        internal static void Heading(Control control, bool pageTitle = false)
        { SetTextStyle(control, pageTitle ? 2 : 1); }
        internal static void Secondary(Control control, bool small = false)
        { SetTextStyle(control, small ? 4 : 3); }
        internal static void Prose(Control control) { SetTextStyle(control, 6); }
        internal static void Brand(Control control) { SetTextStyle(control, 5); }
        private static void SetTextStyle(Control control, int role)
        {
            textStyles.GetValue(control, ignored => new TextStyle()).Role = role;
            ApplyTextStyle(control);
        }
        private static void ApplyTextStyle(Control control)
        {
            TextStyle style;
            int role = textStyles.TryGetValue(control, out style) ? style.Role : 0;
            var text = control as TextBoxBase;
            var button = control as Button;
            Font font = role != 6 && (control is NotationEditor || text is RichTextBox || (text != null && text.Multiline)) ? NoteFont
                : control is StudioNavigationButton ? StrongFont : button != null ? ButtonFont
                : role == 1 ? StrongFont : role == 2 ? TitleFont : role == 4 ? CaptionFont : role == 5 ? BrandFont : BodyFont;
            // Apply the final role once. Body -> Note/Strong -> Body oscillation
            // on an unchanged theme raises FontChanged and native text layout.
            if (!Equals(control.Font, font)) control.Font = font;
            control.ForeColor = role == 3 || role == 4 ? Muted : Text;
        }
        internal static void SetTextScale(int percent)
        { TextScalePercent = percent == 110 || percent == 125 ? percent : 100; }
        public static bool Compact { get; internal set; }
        public static int ButtonHeight { get { return Compact ? 32 : 40; } }
        public static int RowHeight { get { return Compact ? 32 : 40; } }
        public static int Space { get { return 8; } }
        public static int ButtonRowHeight { get { return ButtonHeight + 8; } }

        internal static float DpiScale(Control control)
        {
            if (control == null) return 1f;
            if (Environment.OSVersion.Platform == PlatformID.Win32NT) return Math.Max(1f, NativeDpi(control) / 96f) * (TextScalePercent / 100f);
            return Math.Max(1f, control.Font.SizeInPoints / 11.25f);
        }
        [MethodImpl(MethodImplOptions.NoInlining)]
        private static int NativeDpi(Control control) { return control.DeviceDpi; }

        public static void FitButton(Button button)
        {
            button.TextAlign = ContentAlignment.MiddleCenter;
            // StudioButton's constructor already supplies the default padding.
            // Preserve measured owner-authored insets across theme/text-scale
            // changes, especially the 28-40px icon-only transport/menu buttons.
            if (!(button is StudioButton)) button.Padding = new Padding(12, 4, 12, 4);
            button.MinimumSize = new Size(28, 28);
            button.AutoEllipsis = false;
        }

        public static void Apply(Control root)
        {
            var form = root as Form;
            if (form != null) StudioWindowChrome3180.Attach(form);
            ApplyTextStyle(root);
            root.BackColor = root is Form || root is TabPage || root is SplitContainer || root is SplitterPanel ? Background
                : root is TableLayoutPanel || root is FlowLayoutPanel ? Color.Transparent : Panel;
            var tabPage = root as TabPage;
            if (tabPage != null) tabPage.UseVisualStyleBackColor = false;
            var button = root as Button;
            if (button != null)
            {
                button.FlatStyle = FlatStyle.Flat;
                button.FlatAppearance.BorderColor = Border;
                button.FlatAppearance.BorderSize = 0;
                button.FlatAppearance.MouseOverBackColor = Color.FromArgb(36, 54, 82);
                button.FlatAppearance.MouseDownBackColor = Color.FromArgb(28, 43, 67);
                button.UseVisualStyleBackColor = false;
                button.BackColor = DarkUI.Config.Colors.LightBackground;
                button.Cursor = Cursors.Hand;
                FitButton(button);
                button.Paint -= DrawDisabledButton;
                if (!(button is StudioButton)) button.Paint += DrawDisabledButton;
            }
            var text = root as TextBoxBase;
            if (text != null)
            {
                text.BackColor = Input;
                text.ForeColor = Text;
                text.BorderStyle = text.Multiline ? BorderStyle.None : BorderStyle.FixedSingle;
            }
            var list = root as ListBox;
            if (list != null)
            {
                list.BackColor = Input;
                list.ForeColor = Text;
                list.BorderStyle = BorderStyle.None;
                list.IntegralHeight = false;
                list.HorizontalScrollbar = true;
                if (!(list is CheckedListBox))
                {
                    list.DrawItem -= DrawListItem;
                    if (list.Name != "PlaylistSongsListBox" && list.Name != "QueueRows3140"
                        && list.Name != "NeonQueueList3180" && !(list is QuickActionList3140))
                    {
                        list.DrawMode = DrawMode.OwnerDrawFixed;
                        list.ItemHeight = Math.Max(StudioVisuals312.Scale(RowHeight, DpiScale(list)), list.Font.Height + 12);
                        list.DrawItem += DrawListItem;
                    }
                    else list.HorizontalScrollbar = false;
                }
            }
            var combo = root as ComboBox;
            if (combo != null) { combo.FlatStyle = FlatStyle.Flat; combo.BackColor = Input; combo.ForeColor = Text; }
            var number = root as NumericUpDown;
            if (number != null) { number.BackColor = Input; number.ForeColor = Text; number.BorderStyle = BorderStyle.FixedSingle; }
            var link = root as LinkLabel;
            if (link != null) { link.LinkColor = Accent; link.ActiveLinkColor = Text; link.VisitedLinkColor = Muted; }
            var check = root as CheckBox;
            if (check != null)
            {
                check.UseVisualStyleBackColor = false;
                check.FlatStyle = FlatStyle.Flat;
                check.FlatAppearance.BorderColor = Border;
                check.FlatAppearance.CheckedBackColor = Selection;
                check.FlatAppearance.MouseOverBackColor = Raised;
                check.FlatAppearance.MouseDownBackColor = Selection;
                check.AutoSize = !(check.Parent is StudioActionRow3122);
            }
            var radio = root as RadioButton;
            if (radio != null)
            {
                radio.UseVisualStyleBackColor = false;
                radio.FlatStyle = FlatStyle.Flat;
                radio.FlatAppearance.BorderColor = Border;
                radio.FlatAppearance.CheckedBackColor = Selection;
                radio.FlatAppearance.MouseOverBackColor = Raised;
            }
            var group = root as GroupBox;
            var darkGroup = group as DarkUI.Controls.DarkGroupBox;
            if (darkGroup != null) darkGroup.BorderColor = Panel;
            if (group != null && !(group is DarkUI.Controls.DarkGroupBox))
            {
                group.FlatStyle = FlatStyle.Flat;
                group.Paint -= DrawGroup;
                group.Paint += DrawGroup;
            }
            var listView = root as ListView;
            if (listView != null) { listView.BorderStyle = BorderStyle.None; listView.BackColor = Panel; }
            var table = root as DataGridView;
            if (table != null)
            {
                table.BackgroundColor = Input; table.BorderStyle = BorderStyle.None;
                table.CellBorderStyle = DataGridViewCellBorderStyle.SingleHorizontal;
                table.GridColor = SubtleBorder; table.EnableHeadersVisualStyles = false;
                table.ColumnHeadersBorderStyle = DataGridViewHeaderBorderStyle.None;
                table.RowHeadersBorderStyle = DataGridViewHeaderBorderStyle.None;
                table.DefaultCellStyle.BackColor = Input; table.DefaultCellStyle.ForeColor = Text;
                table.DefaultCellStyle.SelectionBackColor = DarkUI.Config.Colors.BlueSelection;
                table.DefaultCellStyle.SelectionForeColor = Text;
                table.ColumnHeadersDefaultCellStyle.BackColor = Panel;
                table.ColumnHeadersDefaultCellStyle.ForeColor = Muted;
                table.ColumnHeadersDefaultCellStyle.Font = StrongFont;
            }
            if (root is Label) root.BackColor = Color.Transparent;
            foreach (Control child in root.Controls) Apply(child);
            var themedButton = button as StudioButton;
            if (themedButton != null && themedButton.Role == StudioButtonRole.Primary) Primary(themedButton);
            else if (themedButton != null && themedButton.Role == StudioButtonRole.Stop) Stop(themedButton);
        }

        public static void Primary(Button button)
        {
            var ready = button as StudioButton; if (ready != null) ready.Role = StudioButtonRole.Primary;
            button.BackColor = Accent;
            button.ForeColor = Background;
            if (!Equals(button.Font, ButtonFont)) button.Font = ButtonFont;
            button.FlatAppearance.BorderColor = Accent;
            button.FlatAppearance.MouseOverBackColor = Color.FromArgb(112, 248, 245);
            button.FlatAppearance.MouseDownBackColor = Color.FromArgb(70, 205, 218);
        }

        public static void Stop(Button button)
        {
            var ready = button as StudioButton; if (ready != null) ready.Role = StudioButtonRole.Stop;
            button.BackColor = Color.FromArgb(48, 24, 44);
            button.ForeColor = Error;
            button.FlatAppearance.BorderColor = Color.FromArgb(138, 57, 83);
        }

        private static void DrawDisabledButton(object sender, PaintEventArgs args)
        {
            var button = (Button)sender;
            if (button.Enabled) return;
            args.Graphics.Clear(Panel);
            using (var pen = new Pen(Border))
                args.Graphics.DrawRectangle(pen, 0, 0, Math.Max(0, button.Width - 1), Math.Max(0, button.Height - 1));
            TextRenderer.DrawText(args.Graphics, button.Text, button.Font, Rectangle.Inflate(button.ClientRectangle, -7, -3), Muted,
                TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.WordBreak | TextFormatFlags.EndEllipsis);
        }

        private static void DrawListItem(object sender, DrawItemEventArgs e)
        {
            var list = (ListBox)sender;
            if (e.Index < 0 || e.Index >= list.Items.Count) return;
            bool selected = (e.State & DrawItemState.Selected) != 0;
            using (var brush = new SolidBrush(Input)) e.Graphics.FillRectangle(brush, e.Bounds);
            if (selected)
            {
                Rectangle selection = Rectangle.Inflate(e.Bounds, -4, -2);
                StudioVisuals312.Surface(e.Graphics, selection, DarkUI.Config.Colors.BlueSelection, 6 * DpiScale(list));
                using (var pen = new Pen(Accent, 2)) e.Graphics.DrawLine(pen, selection.Left + 1, selection.Top + 6,
                    selection.Left + 1, Math.Max(selection.Top + 6, selection.Bottom - 6));
            }
            var bounds = Rectangle.Inflate(e.Bounds, -12, 0);
            TextRenderer.DrawText(e.Graphics, list.GetItemText(list.Items[e.Index]), BodyFont, bounds,
                Text, TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
            if ((e.State & DrawItemState.Focus) != 0) e.DrawFocusRectangle();
        }

        private static void DrawGroup(object sender, PaintEventArgs e)
        {
            var group = (GroupBox)sender;
            e.Graphics.Clear(group.BackColor);
            if (string.IsNullOrWhiteSpace(group.Text)) return;
            Size title = TextRenderer.MeasureText(group.Text, StrongFont);
            using (var fill = new SolidBrush(group.BackColor))
                e.Graphics.FillRectangle(fill, 9, 0, title.Width + 7, title.Height + 2);
            TextRenderer.DrawText(e.Graphics, group.Text, StrongFont, new Point(12, 0), Text, TextFormatFlags.NoPrefix);
        }
    }

    internal sealed class StudioTabHost : TabControl
    {
        public override Rectangle DisplayRectangle { get { return ClientRectangle; } }
        protected override void WndProc(ref Message message)
        {
            const int AdjustTabRectangle = 0x1328;
            if (message.Msg == AdjustTabRectangle && !DesignMode) { message.Result = IntPtr.Zero; return; }
            base.WndProc(ref message);
        }
    }

    internal sealed class StudioNavigationButton : Button
    {
        private bool hovered, selected, wrapCaption, notificationDot3170;
        private string secondaryText3180 = "", backgroundStatus3180 = "";
        private StudioNavigationActivity3180 activity3180;
        private double animationPhase3180;
        private int? backgroundProgress3180;
        public int Number { get; set; }
        public bool Selected
        {
            get { return selected; }
            set { if (selected == value) return; selected = value; Invalidate(); }
        }
        internal bool NotificationDot3170
        {
            get { return notificationDot3170; }
            set { if (notificationDot3170 == value) return; notificationDot3170 = value; Invalidate(); }
        }
        internal string SecondaryText3180
        {
            get { return secondaryText3180; }
            set { value = value ?? ""; if (secondaryText3180 == value) return; secondaryText3180 = value; Invalidate(); }
        }
        internal string BackgroundStatus3180
        {
            get { return backgroundStatus3180; }
            set { value = value ?? ""; if (backgroundStatus3180 == value) return; backgroundStatus3180 = value; Invalidate(); }
        }
        internal StudioNavigationActivity3180 Activity3180
        {
            get { return activity3180; }
            set { if (activity3180 == value) return; activity3180 = value; Invalidate(); }
        }
        internal int? BackgroundProgress3180
        {
            get { return backgroundProgress3180; }
            set
            {
                int? clamped = value.HasValue ? (int?)Math.Max(0, Math.Min(100, value.Value)) : null;
                if (backgroundProgress3180 == clamped) return;
                backgroundProgress3180 = clamped; Invalidate();
            }
        }
        internal double AnimationPhase3180
        {
            get { return animationPhase3180; }
            set
            {
                if (double.IsNaN(value) || double.IsInfinity(value)) value = 0;
                value -= Math.Floor(value);
                if (animationPhase3180 == value) return;
                animationPhase3180 = value;
                if (EffectiveActivity3180 == StudioNavigationActivity3180.Playing
                    || EffectiveActivity3180 == StudioNavigationActivity3180.Analyzing && !BackgroundProgress3180.HasValue)
                    Invalidate(ActivityBounds3180);
            }
        }
        internal Rectangle ActivityBounds3180
        {
            get
            {
                float scale = StudioTheme.DpiScale(this);
                int side = StudioVisuals312.Scale(34, scale);
                int left = IconOnly3180 ? Math.Max(0, (Width - side) / 2) : StudioVisuals312.Scale(6, scale);
                return new Rectangle(left, Math.Max(0, (Height - side) / 2), side, side);
            }
        }
        private StudioNavigationActivity3180 EffectiveActivity3180
        {
            get { return Activity3180 != StudioNavigationActivity3180.None ? Activity3180
                : BackgroundProgress3180.HasValue || !string.IsNullOrEmpty(BackgroundStatus3180)
                    ? StudioNavigationActivity3180.Analyzing : StudioNavigationActivity3180.None; }
        }
        private string SecondaryLine3180
        {
            get
            {
                if (EffectiveActivity3180 != StudioNavigationActivity3180.Analyzing || string.IsNullOrEmpty(BackgroundStatus3180))
                    return SecondaryText3180;
                return BackgroundStatus3180 + (BackgroundProgress3180.HasValue && BackgroundStatus3180.IndexOf('%') < 0
                    ? " · " + BackgroundProgress3180.Value + "%" : "");
            }
        }
        internal bool WrapCaption
        {
            get { return wrapCaption; }
            set { if (wrapCaption == value) return; wrapCaption = value; Invalidate(); Parent?.PerformLayout(this, nameof(WrapCaption)); }
        }
        // Selection and playback status never change the caption's font metrics.
        internal Font RenderFont3151 { get { return StudioTheme.StrongFont; } }
        private bool iconOnly3180;
        internal bool IconOnly3180
        {
            get { return iconOnly3180; }
            set { if (iconOnly3180 == value) return; iconOnly3180 = value; Invalidate(); }
        }
        public Image NavigationIcon { get; set; }
        internal StudioNavigationGlyph3140 NavigationGlyph { get; set; }
        internal StudioNavigationButton()
        {
            DoubleBuffered = true;
            SetStyle(ControlStyles.ResizeRedraw | ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint
                | ControlStyles.OptimizedDoubleBuffer, true);
            AccessibleRole = AccessibleRole.PushButton;
            Cursor = Cursors.Hand;
        }
        protected override void OnMouseEnter(EventArgs e) { hovered = true; base.OnMouseEnter(e); Invalidate(); }
        protected override void OnMouseLeave(EventArgs e) { hovered = false; base.OnMouseLeave(e); Invalidate(); }
        protected override void OnGotFocus(EventArgs e) { base.OnGotFocus(e); Invalidate(); }
        protected override void OnLostFocus(EventArgs e) { base.OnLostFocus(e); Invalidate(); }
        protected override void OnPaint(PaintEventArgs e)
        {
            var graphics = e.Graphics;
            graphics.Clear(StudioVisuals312.BackgroundFor(Parent));
            graphics.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.AntiAlias;
            float scale = StudioTheme.DpiScale(this);
            var surface = new RectangleF(scale, scale, Math.Max(0, Width - 2 * scale), Math.Max(0, Height - 2 * scale));
            if (Selected)
            {
                StudioNeonVisuals3180.Gradient(graphics, surface, Color.FromArgb(21, 48, 68), Color.FromArgb(30, 30, 62), 12 * scale, 0);
                StudioNeonVisuals3180.Outline(graphics, surface, 12 * scale, Color.FromArgb(110, StudioTheme.Accent),
                    Color.FromArgb(80, StudioTheme.AccentSecondary), false, scale);
                StudioVisuals312.Surface(graphics, new Rectangle(StudioVisuals312.Scale(1, scale), StudioVisuals312.Scale(15, scale),
                    Math.Max(2, StudioVisuals312.Scale(3, scale)), Math.Max(0, Height - StudioVisuals312.Scale(30, scale))),
                    StudioTheme.Accent, 2 * scale);
            }
            else if (hovered) StudioVisuals312.Surface(graphics, ClientRectangle, Color.FromArgb(18, 29, 48), 12 * scale);
            StudioButtonLayout3151 layout = GetContentLayout3151(graphics);
            var activity = EffectiveActivity3180;
            Color foreground = Enabled ? StudioTheme.Text : StudioTheme.Disabled;
            if (layout.HasIcon)
            {
                if (activity != StudioNavigationActivity3180.None)
                    StudioNeonVisuals3180.Activity(graphics, layout.IconBounds, activity, AnimationPhase3180, BackgroundProgress3180);
                else if (NavigationGlyph != StudioNavigationGlyph3140.None)
                    StudioNavigationIcons3140.Draw(graphics, layout.IconBounds, NavigationGlyph, Enabled && Selected ? StudioTheme.Accent : StudioTheme.Muted);
                else if (NavigationIcon != null) graphics.DrawImage(NavigationIcon, layout.IconBounds);
            }
            if (layout.TextBounds.Width > 0 && layout.TextBounds.Height > 0 && !string.IsNullOrEmpty(Text))
                TextRenderer.DrawText(graphics, Text, layout.TextFont, layout.TextBounds, foreground, layout.TextFlags);
            string secondary = SecondaryLine3180;
            if (!IconOnly3180 && !string.IsNullOrEmpty(secondary))
            {
                int top = layout.TextBounds.Bottom + StudioVisuals312.Scale(1, scale);
                var bounds = new Rectangle(layout.TextBounds.Left, top, layout.TextBounds.Width, Math.Max(0, layout.ContentBounds.Bottom - top));
                TextRenderer.DrawText(graphics, secondary, StudioTheme.CaptionFont, bounds,
                    !Enabled ? StudioTheme.Disabled : activity == StudioNavigationActivity3180.None ? StudioTheme.Muted : StudioNeonVisuals3180.ActivityColor(activity),
                    TextFormatFlags.Left | TextFormatFlags.SingleLine | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPrefix
                    | TextFormatFlags.EndEllipsis | TextFormatFlags.PreserveGraphicsClipping);
            }
            if (NotificationDot3170)
            {
                float side = Math.Max(5, 6 * scale);
                using (var brush = new SolidBrush(StudioTheme.Accent)) graphics.FillEllipse(brush,
                    Math.Max(0, Width - side - 6 * scale), 5 * scale, side, side);
            }
            if (Focused && ShowFocusCues)
                using (var path = StudioVisuals312.Rounded(new RectangleF(4 * scale, 4 * scale,
                    Math.Max(0, Width - 8 * scale), Math.Max(0, Height - 8 * scale)), 9 * scale))
                using (var pen = new Pen(StudioTheme.Focus, Math.Max(1, scale))) graphics.DrawPath(pen, path);
        }

        private bool WrapsCaption3151(string caption)
        { return WrapCaption || caption.IndexOf('\r') >= 0 || caption.IndexOf('\n') >= 0; }

        private int IconWidth3151(float scale)
        {
            return NavigationIcon == null && NavigationGlyph == StudioNavigationGlyph3140.None
                && EffectiveActivity3180 == StudioNavigationActivity3180.None ? 0 : StudioVisuals312.Scale(24, scale);
        }

        internal StudioButtonLayout3151 GetContentLayout3151(Graphics graphics)
        {
            if (graphics == null) throw new ArgumentNullException(nameof(graphics));
            string caption = Text ?? "";
            bool wrap = WrapsCaption3151(caption), twoLines = !string.IsNullOrEmpty(SecondaryLine3180);
            float scale = StudioTheme.DpiScale(this);
            int inset = Math.Max(10, StudioVisuals312.Scale(12, scale));
            int vertical = StudioVisuals312.Scale(6, scale);
            int icon = IconWidth3151(scale), gap = icon == 0 ? 0 : StudioVisuals312.Scale(10, scale);
            int left = Math.Min(ClientSize.Width, inset), top = Math.Min(ClientSize.Height, vertical);
            var content = new Rectangle(left, top, Math.Max(0, ClientSize.Width - left - inset / 2),
                Math.Max(0, ClientSize.Height - top - vertical));
            Rectangle iconBounds = Rectangle.Empty;
            if (icon > 0 && icon <= content.Width && icon <= content.Height)
                iconBounds = new Rectangle(content.Left, content.Top + (content.Height - icon) / 2, icon, icon);
            var text = new Rectangle(Math.Min(content.Right, content.Left + icon + gap), content.Top,
                Math.Max(0, content.Width - icon - gap), content.Height);
            Font font = RenderFont3151;
            TextFormatFlags measureFlags = StudioTextMeasurement3151.Flags(wrap);
            TextFormatFlags flags = measureFlags | TextFormatFlags.Left | TextFormatFlags.PreserveGraphicsClipping;
            if (AutoEllipsis) flags |= TextFormatFlags.EndEllipsis;
            if (IconOnly3180)
            {
                // The narrow rail centers the icon in the complete control,
                // not in the asymmetric caption gutter. Its content contract
                // must use that same symmetric area, including when a native
                // navigation scrollbar leaves fewer than the caption insets.
                int iconLeft = Math.Max(0, (ClientSize.Width - icon) / 2);
                content = new Rectangle(iconLeft, top, Math.Max(0, ClientSize.Width - iconLeft * 2), content.Height);
                iconBounds = icon > 0 && icon <= content.Width && icon <= content.Height
                    ? new Rectangle(iconLeft, content.Top + (content.Height - icon) / 2, icon, icon) : Rectangle.Empty;
                return new StudioButtonLayout3151(content, new Rectangle(content.Left, content.Top, 0, 0), iconBounds,
                    Size.Empty, Size.Empty, flags, measureFlags, true, false, font);
            }
            Size natural = StudioTextMeasurement3151.Measure(graphics, caption, font, int.MaxValue, wrap);
            Size measured = wrap ? StudioTextMeasurement3151.Measure(graphics, caption, font, text.Width, true) : natural;
            if (twoLines)
            {
                int captionHeight = Math.Min(text.Height, StudioTheme.CaptionFont.Height + StudioVisuals312.Scale(1, scale));
                text.Height = Math.Max(0, text.Height - captionHeight - StudioVisuals312.Scale(1, scale));
            }
            bool fits = caption.Length == 0 || (text.Width > 0 && text.Height > 0
                && measured.Width <= text.Width && measured.Height <= text.Height);
            if (wrap)
            {
                int height = Math.Min(text.Height, measured.Height);
                text = new Rectangle(text.Left, text.Top + (text.Height - height) / 2, text.Width, height);
            }
            else flags |= TextFormatFlags.VerticalCenter;
            return new StudioButtonLayout3151(content, text, iconBounds, natural, measured, flags, measureFlags,
                fits, AutoEllipsis && !fits, font);
        }

        public override Size GetPreferredSize(Size proposedSize)
        {
            using (Graphics graphics = StudioTextMeasurement3151.ExistingGraphics(this))
            {
                float scale = StudioTheme.DpiScale(this);
                int inset = Math.Max(10, StudioVisuals312.Scale(12, scale)), vertical = StudioVisuals312.Scale(6, scale);
                int icon = IconWidth3151(scale), gap = icon == 0 ? 0 : StudioVisuals312.Scale(10, scale);
                string clean = Text ?? "";
                if (clean.EndsWith(" •", StringComparison.Ordinal)) clean = clean.Substring(0, clean.Length - 2);
                string[] captions = WrapCaption ? new[] { clean, clean + " •" } : new[] { clean };
                int overhead = inset + inset / 2 + icon + gap, naturalWidth = overhead;
                foreach (string caption in captions)
                    naturalWidth = Math.Max(naturalWidth, overhead + StudioTextMeasurement3151.Measure(
                        graphics, caption, RenderFont3151, int.MaxValue, WrapsCaption3151(caption)).Width);
                int width = proposedSize.Width > 0 ? Math.Min(naturalWidth, proposedSize.Width) : naturalWidth;
                int textHeight = 0;
                foreach (string caption in captions)
                    textHeight = Math.Max(textHeight, StudioTextMeasurement3151.Measure(graphics, caption, RenderFont3151,
                        Math.Max(1, width - overhead), WrapsCaption3151(caption)).Height);
                bool twoLines = !string.IsNullOrEmpty(SecondaryLine3180);
                if (twoLines) textHeight += StudioTheme.CaptionFont.Height + StudioVisuals312.Scale(2, scale);
                return new Size(width, Math.Max(StudioVisuals312.Scale(twoLines ? 56 : 40, scale), Math.Max(icon, textHeight) + vertical * 2));
            }
        }
    }

}
