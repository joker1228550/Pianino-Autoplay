using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Runtime.InteropServices;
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
            StudioScrollChrome3181.Attach(root);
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
            StudioFocus3181.DrawItem(e);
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

    // A solid, rounded keyboard-focus cue replaces the stock XOR dotted box.
    // Focus, tab order, selection, and accessibility events stay native.
    internal static class StudioFocus3181
    {
        internal static void Draw(Graphics graphics, RectangleF bounds, float radius, float scale, Color color)
        {
            if (bounds.Width < 3 || bounds.Height < 3) return;
            if (SystemInformation.HighContrast)
            {
                ControlPaint.DrawFocusRectangle(graphics, Rectangle.Round(bounds));
                return;
            }
            var state = graphics.Save();
            try
            {
                graphics.SmoothingMode = SmoothingMode.AntiAlias;
                using (var shape = StudioVisuals312.Rounded(bounds, Math.Min(radius, Math.Min(bounds.Width, bounds.Height) / 2)))
                using (var pen = new Pen(color, Math.Max(1f, 1.15f * scale)))
                    graphics.DrawPath(pen, shape);
            }
            finally { graphics.Restore(state); }
        }
        internal static void DrawItem(DrawItemEventArgs e)
        {
            if ((e.State & DrawItemState.Focus) == 0 || (e.State & DrawItemState.NoFocusRect) != 0) return;
            var bounds = Rectangle.Inflate(e.Bounds, -3, -2);
            Draw(e.Graphics, bounds, 5, Math.Max(1f, e.Graphics.DpiX / 96f), StudioTheme.Focus);
        }
    }

    // Only the existing HWND scrollbar is painted; Windows/WinForms retains
    // all range calculations, arrows, thumb capture, wheel, keyboard and UIA.
    // No synthetic scroll positions, overlay windows, timers or extra controls.
    internal sealed class StudioListScrollHost3182 : Panel
    {
        private readonly ListBox list;
        private readonly Panel viewport;
        private readonly NeonRail rail;
        private readonly ListObserver observer;
        private bool synchronizing, queued, closed;
        internal Control Rail3182 { get { return rail; } }
        internal Control Viewport3182 { get { return viewport; } }
        internal Rectangle Thumb3182 { get { return rail.Thumb; } }

        internal static StudioListScrollHost3182 Wrap(ListBox list, bool shown)
        {
            if (list == null || list.Parent == null) throw new ArgumentException("List must have an owned parent.", nameof(list));
            var existing = list.Parent.Parent as StudioListScrollHost3182;
            if (existing != null) return existing;
            var parent = list.Parent;
            int index = parent.Controls.GetChildIndex(list);
            var bounds = list.Bounds;
            var dock = list.Dock;
            var anchor = list.Anchor;
            var margin = list.Margin;
            var host = new StudioListScrollHost3182(list);
            parent.SuspendLayout();
            try
            {
                parent.Controls.Add(host);
                parent.Controls.SetChildIndex(host, Math.Min(index, parent.Controls.Count - 1));
                host.Name = list.Name + "ScrollHost3182";
                host.Bounds = bounds; host.Anchor = anchor; host.Dock = dock; host.Margin = margin;
                list.Dock = DockStyle.None; list.Anchor = AnchorStyles.Top | AnchorStyles.Left;
                host.viewport.Controls.Add(list);
                host.Visible = shown; list.Visible = true;
            }
            finally { parent.ResumeLayout(true); }
            host.Synchronize();
            return host;
        }

        private StudioListScrollHost3182(ListBox target)
        {
            list = target;
            BackColor = StudioTheme.Panel; Margin = Padding.Empty; Padding = Padding.Empty;
            TabStop = false;
            SetStyle(ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw, true);
            viewport = new Panel { Name = "OwnedListViewport3182", Margin = Padding.Empty, Padding = Padding.Empty,
                BackColor = StudioTheme.Panel, AutoScroll = false, TabStop = false };
            rail = new NeonRail(this) { Name = "OwnedNeonRail3182" };
            Controls.Add(viewport); Controls.Add(rail);
            StudioScrollChrome3181.Detach(target);
            observer = new ListObserver(this, target);
            target.FontChanged += ListChanged;
            target.SelectedIndexChanged += ListChanged;
            target.SizeChanged += ListChanged;
            target.HandleCreated += ListChanged;
            target.VisibleChanged += ListChanged;
        }
        private void ListChanged(object sender, EventArgs e) { ScheduleSync(); }
        private void ScheduleSync()
        {
            if (closed || synchronizing || queued || !IsHandleCreated || IsDisposed) return;
            queued = true;
            try { BeginInvoke((MethodInvoker)(() => { queued = false; if (!closed) Synchronize(); })); }
            catch (InvalidOperationException) { queued = false; }
        }
        protected override void OnLayout(LayoutEventArgs e)
        {
            base.OnLayout(e);
            if (viewport != null && rail != null) Synchronize();
        }
        protected override void OnVisibleChanged(EventArgs e)
        { base.OnVisibleChanged(e); ScheduleSync(); }
        protected override void OnSystemColorsChanged(EventArgs e)
        { base.OnSystemColorsChanged(e); ScheduleSync(); }

        private int PageRows { get { return Math.Max(1, viewport.ClientSize.Height / Math.Max(1, list.ItemHeight)); } }
        private int MaximumTop { get { return Math.Max(0, list.Items.Count - PageRows); } }
        private int CurrentTop { get { return list.Items.Count == 0 || !list.IsHandleCreated ? 0 : Math.Max(0, list.TopIndex); } }
        private void Synchronize()
        {
            if (closed || synchronizing || IsDisposed || list.IsDisposed || viewport == null || rail == null) return;
            synchronizing = true;
            try
            {
                int width = Math.Max(1, ClientSize.Width), height = Math.Max(1, ClientSize.Height);
                bool overflow = (long)list.Items.Count * Math.Max(1, list.ItemHeight) > height;
                bool custom = overflow && !SystemInformation.HighContrast;
                int railWidth = custom ? Math.Min(Math.Max(1, width - 1), Math.Max(13, (int)Math.Round(16 * StudioTheme.DpiScale(this)))) : 0;
                var area = new Rectangle(0, 0, Math.Max(1, width - railWidth), height);
                if (viewport.Bounds != area) viewport.Bounds = area;
                // The native child window extends into a clipped strip outside
                // the viewport. No system scrollbar pixels can become visible,
                // even during the Win32 non-client modal drag/repaint loop.
                int gutter = custom ? Math.Max(SystemInformation.VerticalScrollBarWidth, (int)Math.Ceiling(24 * Math.Max(1, DeviceDpi / 96f))) : 0;
                // Match the native width if the bar already exists, so the real
                // list row has exactly the visible viewport width.
                if (custom && list.IsHandleCreated && list.Width > list.ClientSize.Width)
                    gutter = Math.Max(1, list.Width - list.ClientSize.Width);
                var listBounds = new Rectangle(0, 0, area.Width + gutter, area.Height);
                if (list.Bounds != listBounds) list.Bounds = listBounds;
                if (custom && list.IsHandleCreated)
                {
                    int measured = list.Width - list.ClientSize.Width;
                    if (measured > 0 && measured != gutter)
                        list.SetBounds(0, 0, area.Width + measured, area.Height);
                }
                var railBounds = new Rectangle(area.Right, 0, railWidth, height);
                if (rail.Bounds != railBounds) rail.Bounds = railBounds;
                if (rail.Visible != custom && Visible) rail.Visible = custom;
                rail.SetRange(CurrentTop, MaximumTop, PageRows, list.Items.Count);
            }
            finally { synchronizing = false; }
        }
        private void ScrollTo(int top)
        {
            if (closed || list.IsDisposed || !list.IsHandleCreated || list.Items.Count == 0) return;
            int next = Math.Max(0, Math.Min(MaximumTop, top));
            if (list.TopIndex != next) list.TopIndex = next;
            Synchronize();
        }
        protected override void Dispose(bool disposing)
        {
            if (disposing && !closed)
            {
                closed = true;
                list.FontChanged -= ListChanged; list.SelectedIndexChanged -= ListChanged;
                list.SizeChanged -= ListChanged; list.HandleCreated -= ListChanged; list.VisibleChanged -= ListChanged;
                observer?.Dispose();
            }
            base.Dispose(disposing);
        }

        private sealed class ListObserver : NativeWindow, IDisposable
        {
            private readonly StudioListScrollHost3182 host;
            private readonly ListBox list;
            internal ListObserver(StudioListScrollHost3182 host, ListBox list)
            {
                this.host = host; this.list = list;
                list.HandleCreated += Created; list.HandleDestroyed += Destroyed;
                if (list.IsHandleCreated) Created(list, EventArgs.Empty);
            }
            private void Created(object sender, EventArgs e)
            {
                if (Handle != IntPtr.Zero) ReleaseHandle();
                if (list.IsHandleCreated) AssignHandle(list.Handle);
                host.ScheduleSync();
            }
            private void Destroyed(object sender, EventArgs e)
            { if (Handle != IntPtr.Zero) ReleaseHandle(); }
            protected override void WndProc(ref Message message)
            {
                int msg = message.Msg;
                base.WndProc(ref message);
                switch (msg)
                {
                    case 0x0005: case 0x000b: case 0x000f: case 0x0018:
                    case 0x0100: case 0x0101: case 0x0115: case 0x020a:
                    case 0x0180: case 0x0181: case 0x0182: case 0x0184:
                    case 0x0185: case 0x0186: case 0x0197: case 0x01a0:
                    case 0x01a1: case 0x01a7:
                        host.ScheduleSync(); break;
                }
            }
            public void Dispose()
            {
                list.HandleCreated -= Created; list.HandleDestroyed -= Destroyed;
                if (Handle != IntPtr.Zero) ReleaseHandle();
            }
        }

        private sealed class NeonRail : Control
        {
            private readonly StudioListScrollHost3182 owner;
            private int top, max, page, count, dragOffset;
            private bool dragging, hot;
            internal NeonRail(StudioListScrollHost3182 owner)
            {
                this.owner = owner; TabStop = false; AccessibleRole = AccessibleRole.ScrollBar;
                AccessibleName = "Прокрутка списка композиций";
                SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint |
                    ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw, true);
                BackColor = StudioTheme.Input; Cursor = Cursors.Hand;
            }
            private Rectangle Track { get { return new Rectangle(3, 3, Math.Max(1, Width - 6), Math.Max(1, Height - 6)); } }
            internal Rectangle Thumb
            {
                get
                {
                    Rectangle track = Track;
                    int length = max <= 0 ? track.Height : Math.Min(track.Height, Math.Max(22, (int)Math.Round(track.Height * page / (double)Math.Max(1, count))));
                    int travel = Math.Max(0, track.Height - length);
                    return new Rectangle(track.Left, track.Top + (max <= 0 ? 0 : (int)Math.Round(travel * Math.Min(top, max) / (double)max)), track.Width, length);
                }
            }
            internal void SetRange(int position, int maximum, int visible, int total)
            {
                if (top == position && max == maximum && page == visible && count == total) return;
                top = position; max = maximum; page = visible; count = total;
                AccessibleDescription = "Позиция " + (top + 1) + " из " + Math.Max(1, count);
                Invalidate();
            }
            protected override void OnPaint(PaintEventArgs e)
            {
                e.Graphics.Clear(StudioTheme.Input);
                var t = Track; var thumb = Thumb;
                e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
                using (var track = new Pen(StudioTheme.Border, Math.Max(1, Math.Min(3, t.Width / 3))))
                    e.Graphics.DrawLine(track, Width / 2f, t.Top, Width / 2f, t.Bottom - 1);
                Color first = max <= 0 ? StudioTheme.Border : StudioNeonVisuals3180.Mix(StudioTheme.Border, StudioTheme.Accent, dragging || hot ? .90f : .65f);
                Color second = max <= 0 ? StudioTheme.Border : StudioNeonVisuals3180.Mix(StudioTheme.Border, StudioTheme.AccentSecondary, dragging || hot ? .90f : .65f);
                StudioNeonVisuals3180.Gradient(e.Graphics, thumb, first, second, Math.Max(1, thumb.Width / 2f - .5f), 90);
            }
            protected override void OnMouseDown(MouseEventArgs e)
            {
                base.OnMouseDown(e);
                if (e.Button != MouseButtons.Left || max <= 0) return;
                Rectangle thumb = Thumb;
                if (thumb.Contains(e.Location)) { dragging = true; dragOffset = e.Y - thumb.Top; Capture = true; Invalidate(); }
                else owner.ScrollTo(top + (e.Y < thumb.Top ? -page : page));
            }
            protected override void OnMouseMove(MouseEventArgs e)
            {
                base.OnMouseMove(e);
                bool nextHot = Thumb.Contains(e.Location);
                if (hot != nextHot) { hot = nextHot; Invalidate(); }
                if (!dragging || !Capture) return;
                Rectangle track = Track;
                int travel = Math.Max(1, track.Height - Thumb.Height);
                double fraction = (e.Y - dragOffset - track.Top) / (double)travel;
                owner.ScrollTo((int)Math.Round(Math.Max(0, Math.Min(1, fraction)) * max));
            }
            protected override void OnMouseUp(MouseEventArgs e)
            { base.OnMouseUp(e); if (e.Button == MouseButtons.Left && dragging) { dragging = false; Capture = false; Invalidate(); } }
            protected override void OnMouseCaptureChanged(EventArgs e)
            { base.OnMouseCaptureChanged(e); if (!Capture && dragging) { dragging = false; Invalidate(); } }
            protected override void OnMouseLeave(EventArgs e)
            { base.OnMouseLeave(e); hot = false; Invalidate(); }
            protected override void OnMouseWheel(MouseEventArgs e)
            {
                base.OnMouseWheel(e);
                int lines = SystemInformation.MouseWheelScrollLines;
                if (lines == 0) return;
                owner.ScrollTo(top - e.Delta / Math.Max(1, SystemInformation.MouseWheelScrollDelta) * (lines < 0 ? page : lines));
            }
        }
    }

    internal sealed class StudioScrollChrome3181 : NativeWindow
    {
        private const int VerticalStyle = 0x00200000, HorizontalStyle = 0x00100000;
        private const int ObjClient = -4, ObjVertical = -5, ObjHorizontal = -6;
        private const uint Invisible = 0x8000, Offscreen = 0x10000, Unavailable = 1, Pressed = 8, HotTracked = 0x80;
        private static readonly ConditionalWeakTable<Control, StudioScrollChrome3181> Attached =
            new ConditionalWeakTable<Control, StudioScrollChrome3181>();
        private readonly Control owner;
        private bool painting, disposed;
        private bool ownedPanels3182, queued3182, synchronizing3182, clipped3182;
        private Rectangle clip3182;
        private OwnedPanelRail3182 vertical3182, horizontal3182;
        private Control railAnchor3182;

        // Outer page/navigation scrollbars have the same native repaint problem
        // as a ListBox. Retain the actual ScrollableControl's layout and range,
        // but physically exclude the non-client scrollbar pixels and put a
        // separately owned, double-buffered rail into the containing window.
        internal static void OwnPanel3182(ScrollableControl control)
        {
            if (control == null || control.IsDisposed || Environment.OSVersion.Platform != PlatformID.Win32NT) return;
            Attach(control, true);
            StudioScrollChrome3181 item;
            if (Attached.TryGetValue(control, out item)) item.EnableOwnedPanels3182();
        }
        internal static void RefreshPanel3182(ScrollableControl control)
        {
            StudioScrollChrome3181 item;
            if (control != null && Attached.TryGetValue(control, out item)) item.ScheduleOwnedPanels3182();
        }
        internal static Control FindOwnedPanelRail3182(ScrollableControl control, bool vertical)
        {
            StudioScrollChrome3181 item;
            if (control == null || !Attached.TryGetValue(control, out item)) return null;
            return vertical ? item.vertical3182 : item.horizontal3182;
        }
        internal static bool IsNativePanelBarClipped3182(ScrollableControl control, bool vertical)
        {
            StudioScrollChrome3181 item;
            if (control == null || !Attached.TryGetValue(control, out item) || !item.clipped3182 || !control.IsHandleCreated) return false;
            var rail = vertical ? item.vertical3182 : item.horizontal3182;
            if (rail == null || !rail.Visible) return false;
            NativeRect native;
            if (!GetWindowRect(control.Handle, out native)) return false;
            Rectangle screen = rail.RectangleToScreen(rail.ClientRectangle);
            IntPtr region = CreateRectRgn(0, 0, 0, 0);
            if (region == IntPtr.Zero) return false;
            try
            {
                return GetWindowRgn(control.Handle, region) != 0
                    && !PtInRegion(region, screen.Left + screen.Width / 2 - native.Left, screen.Top + screen.Height / 2 - native.Top);
            }
            finally { DeleteRegion3182(region); }
        }

        internal static void Attach(Control control, bool dynamicScroll = false)
        {
            if (control == null || control.IsDisposed || Environment.OSVersion.Platform != PlatformID.Win32NT) return;
            if (control is ListBox && control.Parent?.Parent is StudioListScrollHost3182) return;
            var scrolling = control as ScrollableControl;
            var text = control as TextBoxBase;
            if (!dynamicScroll && !(control is ListBox) && !(control is ListView) && !(control is TreeView)
                && !(control is ScrollBar) && (text == null || !text.Multiline)
                && (scrolling == null || !scrolling.AutoScroll)) return;
            StudioScrollChrome3181 existing;
            if (Attached.TryGetValue(control, out existing)) return;
            Attached.Add(control, new StudioScrollChrome3181(control));
        }
        internal static void Detach(Control control)
        {
            StudioScrollChrome3181 previous;
            if (control != null && Attached.TryGetValue(control, out previous))
                previous.Disposed(control, EventArgs.Empty);
        }
        internal static void AttachTree(Control control)
        {
            if (control == null || control.IsDisposed) return;
            Attach(control);
            foreach (Control child in control.Controls) AttachTree(child);
        }
        private StudioScrollChrome3181(Control control)
        {
            owner = control;
            owner.HandleCreated += Created;
            owner.HandleDestroyed += Destroyed;
            owner.Disposed += Disposed;
            if (owner.IsHandleCreated) Created(owner, EventArgs.Empty);
        }
        private void EnableOwnedPanels3182()
        {
            if (ownedPanels3182 || !(owner is ScrollableControl)) return;
            ownedPanels3182 = true;
            owner.VisibleChanged += OwnedPanelChanged3182;
            owner.LocationChanged += OwnedPanelChanged3182;
            owner.SizeChanged += OwnedPanelChanged3182;
            owner.ParentChanged += OwnedPanelChanged3182;
            ((ScrollableControl)owner).Scroll += OwnedPanelScrolled3182;
            ScheduleOwnedPanels3182();
        }
        private void OwnedPanelChanged3182(object sender, EventArgs args) { ScheduleOwnedPanels3182(); }
        private void OwnedPanelScrolled3182(object sender, ScrollEventArgs args) { ScheduleOwnedPanels3182(); }
        private void ScheduleOwnedPanels3182()
        {
            if (!ownedPanels3182 || disposed || synchronizing3182 || queued3182 || owner.IsDisposed || !owner.IsHandleCreated) return;
            queued3182 = true;
            try { owner.BeginInvoke((MethodInvoker)(() => { queued3182 = false; SyncOwnedPanels3182(); })); }
            catch (InvalidOperationException) { queued3182 = false; }
        }
        private void Created(object sender, EventArgs args)
        {
            if (disposed || !owner.IsHandleCreated) return;
            if (Handle != IntPtr.Zero) ReleaseHandle();
            AssignHandle(owner.Handle);
            ScheduleOwnedPanels3182();
        }
        private void Destroyed(object sender, EventArgs args)
        {
            clipped3182 = false; clip3182 = Rectangle.Empty;
            if (vertical3182 != null) vertical3182.Visible = false;
            if (horizontal3182 != null) horizontal3182.Visible = false;
            if (Handle != IntPtr.Zero) ReleaseHandle();
        }
        private void Disposed(object sender, EventArgs args)
        {
            if (disposed) return;
            disposed = true;
            owner.HandleCreated -= Created;
            owner.HandleDestroyed -= Destroyed;
            owner.Disposed -= Disposed;
            if (ownedPanels3182)
            {
                owner.VisibleChanged -= OwnedPanelChanged3182; owner.LocationChanged -= OwnedPanelChanged3182;
                owner.SizeChanged -= OwnedPanelChanged3182; owner.ParentChanged -= OwnedPanelChanged3182;
                ((ScrollableControl)owner).Scroll -= OwnedPanelScrolled3182;
                if (railAnchor3182 != null && railAnchor3182 != owner)
                { railAnchor3182.LocationChanged -= OwnedPanelChanged3182; railAnchor3182.SizeChanged -= OwnedPanelChanged3182; railAnchor3182.VisibleChanged -= OwnedPanelChanged3182; }
                ResetRegion3182();
                vertical3182?.Dispose(); horizontal3182?.Dispose();
            }
            if (Handle != IntPtr.Zero) ReleaseHandle();
            Attached.Remove(owner);
        }
        protected override void WndProc(ref Message message)
        {
            int msg = message.Msg;
            base.WndProc(ref message);
            // Paint after native processing. In particular do not replace
            // WM_NCHITTEST, the native drag loop, or WM_(H/V)SCROLL dispatch.
            switch (msg)
            {
                case 0x0005: // size
                case 0x0007: case 0x0008: // focus
                case 0x000f: // paint
                case 0x0018: // show
                case 0x0047: // window position changed
                case 0x007d: // style changed
                case 0x0085: case 0x0086: // non-client paint/activation
                case 0x00a0: case 0x00a1: case 0x00a2: case 0x02a2: // native mouse
                case 0x0114: case 0x0115: // scroll
                case 0x020a: case 0x020e: case 0x0215: // wheel/capture
                case 0x0197: // LB_SETTOPINDEX
                    PaintBars();
                    break;
                case 0x0200: case 0x0201: case 0x0202:
                    if (owner is ScrollBar) PaintBars();
                    break;
            }
        }
        [StructLayout(LayoutKind.Sequential)]
        private struct NativeRect
        {
            internal int Left, Top, Right, Bottom;
            internal Rectangle Rectangle { get { return System.Drawing.Rectangle.FromLTRB(Left, Top, Right, Bottom); } }
        }
        [StructLayout(LayoutKind.Sequential)]
        private struct BarInfo
        {
            internal uint Size;
            internal NativeRect Bounds;
            internal int Arrow, ThumbStart, ThumbEnd, Reserved;
            internal uint State, First, TrackBefore, Thumb, TrackAfter, Last;
        }
        [DllImport("user32.dll", EntryPoint = "GetWindowLongW")] private static extern int GetWindowLong(IntPtr hwnd, int index);
        [DllImport("user32.dll")] [return: MarshalAs(UnmanagedType.Bool)] private static extern bool GetWindowRect(IntPtr hwnd, out NativeRect rect);
        [DllImport("user32.dll")] [return: MarshalAs(UnmanagedType.Bool)] private static extern bool GetScrollBarInfo(IntPtr hwnd, int objectId, ref BarInfo info);
        [DllImport("user32.dll")] private static extern IntPtr GetWindowDC(IntPtr hwnd);
        [DllImport("user32.dll")] private static extern int ReleaseDC(IntPtr hwnd, IntPtr dc);
        private static bool TryBar(Control control, bool vertical, out BarInfo info)
        {
            info = new BarInfo { Size = (uint)Marshal.SizeOf(typeof(BarInfo)) };
            if (control == null || !control.IsHandleCreated || control.IsDisposed) return false;
            IntPtr hwnd = control.Handle;
            bool separate = control is ScrollBar;
            if (separate && vertical != (control is VScrollBar)) return false;
            if (!separate && (GetWindowLong(hwnd, -16) & (vertical ? VerticalStyle : HorizontalStyle)) == 0) return false;
            return GetScrollBarInfo(hwnd, separate ? ObjClient : vertical ? ObjVertical : ObjHorizontal, ref info)
                && (info.State & (Invisible | Offscreen)) == 0
                && info.Bounds.Right > info.Bounds.Left && info.Bounds.Bottom > info.Bounds.Top;
        }
        // Native screen bounds are also the independent test/capture contract.
        internal static bool TryGetScreenBounds(Control control, bool vertical, out Rectangle bounds)
        {
            BarInfo info;
            bool ok = TryBar(control, vertical, out info);
            bounds = ok ? info.Bounds.Rectangle : Rectangle.Empty;
            return ok;
        }
        private void PaintBars()
        {
            if (ownedPanels3182)
            {
                ScheduleOwnedPanels3182();
                return;
            }
            if (painting || disposed || Handle == IntPtr.Zero || owner.IsDisposed || !owner.Visible || SystemInformation.HighContrast) return;
            BarInfo vertical, horizontal;
            bool v = TryBar(owner, true, out vertical), h = TryBar(owner, false, out horizontal);
            if (!v && !h) return;
            NativeRect window;
            IntPtr hwnd = Handle;
            if (!GetWindowRect(hwnd, out window)) return;
            IntPtr dc = GetWindowDC(hwnd);
            if (dc == IntPtr.Zero) return;
            painting = true;
            try
            {
                using (var graphics = Graphics.FromHdc(dc))
                {
                    if (v) DrawBar(graphics, vertical, window, true);
                    if (h) DrawBar(graphics, horizontal, window, false);
                    if (v && h)
                    {
                        var vr = vertical.Bounds.Rectangle; var hr = horizontal.Bounds.Rectangle;
                        var corner = Rectangle.Intersect(new Rectangle(vr.Left, hr.Top, vr.Width, hr.Height), window.Rectangle);
                        corner.Offset(-window.Left, -window.Top);
                        using (var brush = new SolidBrush(StudioTheme.Input)) graphics.FillRectangle(brush, corner);
                    }
                }
            }
            catch (ExternalException) { /* Native scrollbar remains usable if the DC is retiring. */ }
            catch (ArgumentException) { /* Native geometry may disappear during handle recreation. */ }
            finally { painting = false; ReleaseDC(hwnd, dc); }
        }

        [DllImport("gdi32.dll")] private static extern IntPtr CreateRectRgn(int left, int top, int right, int bottom);
        [DllImport("gdi32.dll", EntryPoint = "DeleteObject")] [return: MarshalAs(UnmanagedType.Bool)] private static extern bool DeleteRegion3182(IntPtr region);
        [DllImport("gdi32.dll")] [return: MarshalAs(UnmanagedType.Bool)] private static extern bool PtInRegion(IntPtr region, int x, int y);
        [DllImport("user32.dll")] private static extern int SetWindowRgn(IntPtr hwnd, IntPtr region, bool redraw);
        [DllImport("user32.dll")] private static extern int GetWindowRgn(IntPtr hwnd, IntPtr region);

        private void ResetRegion3182()
        {
            if (clipped3182 && Handle != IntPtr.Zero && owner.IsHandleCreated && !owner.IsDisposed)
                SetWindowRgn(Handle, IntPtr.Zero, true);
            clipped3182 = false; clip3182 = Rectangle.Empty;
        }
        private bool ClipNative3182(Rectangle windowRelative)
        {
            if (clipped3182 && clip3182 == windowRelative) return true;
            IntPtr region = CreateRectRgn(windowRelative.Left, windowRelative.Top, windowRelative.Right, windowRelative.Bottom);
            if (region == IntPtr.Zero) return false;
            // Windows takes ownership of a successful window region.
            if (SetWindowRgn(Handle, region, true) == 0) { DeleteRegion3182(region); return false; }
            clipped3182 = true; clip3182 = windowRelative; return true;
        }

        private void SyncOwnedPanels3182()
        {
            if (disposed || synchronizing3182 || owner.IsDisposed || Handle == IntPtr.Zero) return;
            synchronizing3182 = true;
            try
            {
                var scroll = (ScrollableControl)owner;
                Control anchor = owner is TabPage ? owner.Parent : owner;
                Control host = anchor?.Parent;
                if (anchor != railAnchor3182)
                {
                    if (railAnchor3182 != null && railAnchor3182 != owner)
                    { railAnchor3182.LocationChanged -= OwnedPanelChanged3182; railAnchor3182.SizeChanged -= OwnedPanelChanged3182; railAnchor3182.VisibleChanged -= OwnedPanelChanged3182; }
                    railAnchor3182 = anchor;
                    if (anchor != null && anchor != owner)
                    { anchor.LocationChanged += OwnedPanelChanged3182; anchor.SizeChanged += OwnedPanelChanged3182; anchor.VisibleChanged += OwnedPanelChanged3182; }
                }
                if (!owner.Visible || host == null || host.IsDisposed || !host.Visible || SystemInformation.HighContrast || owner.Region != null)
                {
                    if (vertical3182 != null) vertical3182.Visible = false;
                    if (horizontal3182 != null) horizontal3182.Visible = false;
                    ResetRegion3182(); return;
                }
                NativeRect window;
                if (!GetWindowRect(Handle, out window)) return;
                Rectangle wr = window.Rectangle, cr = owner.RectangleToScreen(owner.ClientRectangle);
                if (wr.Width < 2 || wr.Height < 2) return;
                // Do not depend on STATE_SYSTEM_OFFSCREEN after clipping the
                // native bar; its style and the native client inset are stable.
                int style = GetWindowLong(Handle, -16);
                bool hasV = (style & VerticalStyle) != 0 && scroll.VerticalScroll.Visible && wr.Right > cr.Right + 3;
                bool hasH = (style & HorizontalStyle) != 0 && scroll.HorizontalScroll.Visible && wr.Bottom > cr.Bottom + 3;
                if (!hasV && !hasH)
                {
                    if (vertical3182 != null) vertical3182.Visible = false;
                    if (horizontal3182 != null) horizontal3182.Visible = false;
                    ResetRegion3182(); return;
                }
                int cutX = hasV ? Math.Max(1, Math.Min(wr.Width, cr.Right - wr.Left)) : wr.Width;
                int cutY = hasH ? Math.Max(1, Math.Min(wr.Height, cr.Bottom - wr.Top)) : wr.Height;
                if (!ClipNative3182(new Rectangle(0, 0, cutX, cutY))) return;
                // Use the entire removed gutter, including its non-client border,
                // to avoid a residual bright line. The intersection belongs to
                // the horizontal rail when both are present.
                Rectangle vr = hasV ? Rectangle.FromLTRB(cr.Right, wr.Top, wr.Right, hasH ? cr.Bottom : wr.Bottom) : Rectangle.Empty;
                Rectangle hr = hasH ? Rectangle.FromLTRB(wr.Left, cr.Bottom, wr.Right, wr.Bottom) : Rectangle.Empty;
                SetPanelRail3182(ref vertical3182, host, anchor, scroll, true, vr);
                SetPanelRail3182(ref horizontal3182, host, anchor, scroll, false, hr);
            }
            finally { synchronizing3182 = false; }
        }
        private static void SetPanelRail3182(ref OwnedPanelRail3182 rail, Control host, Control anchor,
            ScrollableControl owner, bool vertical, Rectangle screen)
        {
            if (screen.Width <= 0 || screen.Height <= 0)
            { if (rail != null) rail.Visible = false; return; }
            if (rail == null || rail.IsDisposed)
                rail = new OwnedPanelRail3182(owner, vertical);
            if (rail.Parent != host) host.Controls.Add(rail);
            Rectangle bounds = new Rectangle(host.PointToClient(screen.Location), screen.Size);
            if (rail.Bounds != bounds) rail.Bounds = bounds;
            rail.UpdateRange();
            int anchorIndex = host.Controls.GetChildIndex(anchor), currentIndex = host.Controls.GetChildIndex(rail);
            if (currentIndex > anchorIndex) host.Controls.SetChildIndex(rail, anchorIndex);
            if (!rail.Visible) rail.Visible = true;
        }

        private sealed class OwnedPanelRail3182 : Control
        {
            private readonly ScrollableControl owner;
            private readonly bool vertical;
            private int minimum, maximum, page, position, dragOffset;
            private bool dragging, hot;
            internal OwnedPanelRail3182(ScrollableControl owner, bool vertical)
            {
                this.owner = owner; this.vertical = vertical;
                Name = owner.Name + (vertical ? "OwnedVertical3182" : "OwnedHorizontal3182");
                TabStop = false; AccessibleRole = AccessibleRole.ScrollBar;
                AccessibleName = vertical ? "Вертикальная прокрутка" : "Горизонтальная прокрутка";
                Visible = false; BackColor = StudioTheme.Input; Cursor = Cursors.Hand;
                SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint |
                    ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw, true);
            }
            internal void UpdateRange()
            {
                ScrollProperties props = vertical ? (ScrollProperties)owner.VerticalScroll : owner.HorizontalScroll;
                int p = Math.Max(1, props.LargeChange), min = props.Minimum;
                int max = Math.Max(min, props.Maximum - p + 1);
                Point origin = owner.AutoScrollPosition;
                int pos = Math.Max(min, Math.Min(max, vertical ? -origin.Y : -origin.X));
                if (minimum == min && maximum == max && page == p && position == pos) return;
                minimum = min; maximum = max; page = p; position = pos; Invalidate();
            }
            private int AxisLength { get { return vertical ? Height : Width; } }
            private int CrossLength { get { return vertical ? Width : Height; } }
            private int Arrow { get { return Math.Min(Math.Max(0, CrossLength), Math.Max(0, AxisLength / 5)); } }
            private Rectangle Slice(int start, int length, int inset, int cross)
            { return vertical ? new Rectangle(inset, start, cross, length) : new Rectangle(start, inset, length, cross); }
            internal Rectangle Thumb
            {
                get
                {
                    int travelLength = Math.Max(1, AxisLength - Arrow * 2);
                    int range = Math.Max(0, maximum - minimum);
                    int size = range == 0 ? travelLength : Math.Min(travelLength, Math.Max(20, (int)Math.Round(travelLength * (double)page / (range + (double)page))));
                    int start = Arrow + (range == 0 ? 0 : (int)Math.Round((travelLength - size) * (position - minimum) / (double)range));
                    int cross = Math.Max(2, CrossLength - Math.Max(4, CrossLength / 3));
                    return Slice(start, size, Math.Max(0, (CrossLength - cross) / 2), cross);
                }
            }
            protected override void OnPaint(PaintEventArgs e)
            {
                e.Graphics.Clear(StudioTheme.Input);
                if (Width < 2 || Height < 2) return;
                e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
                int trackWidth = Math.Max(1, Math.Min(3, CrossLength / 4));
                using (var fill = new SolidBrush(StudioTheme.Border))
                    e.Graphics.FillRectangle(fill, Slice(Arrow, Math.Max(1, AxisLength - Arrow * 2), (CrossLength - trackWidth) / 2, trackWidth));
                var thumb = Thumb;
                Color c1 = StudioNeonVisuals3180.Mix(StudioTheme.Border, StudioTheme.Accent, hot || dragging ? .90f : .65f);
                Color c2 = StudioNeonVisuals3180.Mix(StudioTheme.Border, StudioTheme.AccentSecondary, hot || dragging ? .90f : .65f);
                StudioNeonVisuals3180.Gradient(e.Graphics, thumb, c1, c2, Math.Max(1, Math.Min(thumb.Width, thumb.Height) / 2f - .5f), vertical ? 90 : 0);
                if (Arrow > 0)
                {
                    DrawArrow(e.Graphics, Slice(0, Arrow, 0, CrossLength), vertical, false, position <= minimum ? Unavailable : 0);
                    DrawArrow(e.Graphics, Slice(AxisLength - Arrow, Arrow, 0, CrossLength), vertical, true, position >= maximum ? Unavailable : 0);
                }
            }
            private void ScrollTo(int target)
            {
                if (owner.IsDisposed || !owner.IsHandleCreated) return;
                int next = Math.Max(minimum, Math.Min(maximum, target));
                Point current = owner.AutoScrollPosition;
                ScrollProperties props = vertical ? (ScrollProperties)owner.VerticalScroll : owner.HorizontalScroll;
                // ScrollProperties.Value also synchronizes the real WinForms
                // display rectangle, including a panel in a TabPage.
                if (props.Value != next) props.Value = next;
                owner.AutoScrollPosition = vertical ? new Point(-current.X, next) : new Point(next, -current.Y);
                UpdateRange();
                owner.Invalidate();
                StudioScrollChrome3181.RefreshPanel3182(owner);
            }
            private int Axis(Point point) { return vertical ? point.Y : point.X; }
            private int ThumbStart { get { return vertical ? Thumb.Top : Thumb.Left; } }
            private int ThumbLength { get { return vertical ? Thumb.Height : Thumb.Width; } }
            protected override void OnMouseDown(MouseEventArgs e)
            {
                base.OnMouseDown(e);
                if (e.Button != MouseButtons.Left || maximum <= minimum) return;
                int at = Axis(e.Location);
                int small = Math.Max(1, vertical ? owner.VerticalScroll.SmallChange : owner.HorizontalScroll.SmallChange);
                if (Thumb.Contains(e.Location)) { dragging = true; dragOffset = at - ThumbStart; Capture = true; Invalidate(); }
                else if (at < Arrow) ScrollTo(position - small);
                else if (at >= AxisLength - Arrow) ScrollTo(position + small);
                else ScrollTo(position + (at < ThumbStart ? -page : page));
            }
            protected override void OnMouseMove(MouseEventArgs e)
            {
                base.OnMouseMove(e);
                bool next = Thumb.Contains(e.Location);
                if (next != hot) { hot = next; Invalidate(); }
                if (!dragging || !Capture) return;
                int travel = Math.Max(1, AxisLength - Arrow * 2 - ThumbLength);
                double fraction = (Axis(e.Location) - dragOffset - Arrow) / (double)travel;
                ScrollTo(minimum + (int)Math.Round(Math.Max(0, Math.Min(1, fraction)) * (maximum - (double)minimum)));
            }
            protected override void OnMouseUp(MouseEventArgs e)
            { base.OnMouseUp(e); if (e.Button == MouseButtons.Left && dragging) { dragging = false; Capture = false; Invalidate(); } }
            protected override void OnMouseCaptureChanged(EventArgs e)
            { base.OnMouseCaptureChanged(e); if (!Capture && dragging) { dragging = false; Invalidate(); } }
            protected override void OnMouseLeave(EventArgs e)
            { base.OnMouseLeave(e); hot = false; Invalidate(); }
            protected override void OnMouseWheel(MouseEventArgs e)
            {
                base.OnMouseWheel(e);
                int lines = SystemInformation.MouseWheelScrollLines;
                if (lines == 0) return;
                int step = Math.Max(1, vertical ? owner.VerticalScroll.SmallChange : owner.HorizontalScroll.SmallChange);
                ScrollTo(position - e.Delta / Math.Max(1, SystemInformation.MouseWheelScrollDelta) * (lines < 0 ? page : step * lines));
            }
        }

        private static void DrawBar(Graphics graphics, BarInfo info, NativeRect window, bool vertical)
        {
            var bounds = info.Bounds.Rectangle;
            bounds.Offset(-window.Left, -window.Top);
            int length = vertical ? bounds.Height : bounds.Width;
            int width = vertical ? bounds.Width : bounds.Height;
            if (length <= 0 || width <= 0) return;
            int arrow = Math.Max(0, Math.Min(info.Arrow, length / 2));
            int first = Math.Max(arrow, Math.Min(length - arrow, info.ThumbStart));
            int last = Math.Max(first, Math.Min(length - arrow, info.ThumbEnd));
            bool enabled = (info.State & Unavailable) == 0;
            using (var fill = new SolidBrush(StudioTheme.Input)) graphics.FillRectangle(fill, bounds);
            if (length > arrow * 2)
            {
                int railWidth = Math.Max(1, Math.Min(4, width / 4));
                Rectangle rail = Slice(bounds, vertical, arrow, length - 2 * arrow, (width - railWidth) / 2, railWidth);
                using (var brush = new SolidBrush(StudioTheme.Border)) graphics.FillRectangle(brush, rail);
                int thumbWidth = Math.Max(2, width - Math.Max(4, width / 3));
                if (last > first)
                {
                    Rectangle thumb = Slice(bounds, vertical, first, last - first, (width - thumbWidth) / 2, thumbWidth);
                    bool hot = (info.Thumb & (HotTracked | Pressed)) != 0;
                    Color c1 = !enabled ? StudioTheme.Border : StudioNeonVisuals3180.Mix(StudioTheme.Border, StudioTheme.Accent, hot ? .90f : .52f);
                    Color c2 = !enabled ? StudioTheme.Border : StudioNeonVisuals3180.Mix(StudioTheme.Border, StudioTheme.AccentSecondary, hot ? .82f : .52f);
                    var saved = graphics.Save();
                    try
                    {
                        graphics.SmoothingMode = SmoothingMode.AntiAlias;
                        StudioNeonVisuals3180.Gradient(graphics, thumb, c1, c2,
                            Math.Max(1, Math.Min(thumb.Width, thumb.Height) / 2f - .5f), vertical ? 90 : 0);
                    }
                    finally { graphics.Restore(saved); }
                }
            }
            if (arrow > 0)
            {
                DrawArrow(graphics, Slice(bounds, vertical, 0, arrow, 0, width), vertical, false, info.First);
                DrawArrow(graphics, Slice(bounds, vertical, length - arrow, arrow, 0, width), vertical, true, info.Last);
            }
        }
        private static Rectangle Slice(Rectangle bounds, bool vertical, int start, int length, int inset, int width)
        {
            return vertical ? new Rectangle(bounds.X + inset, bounds.Y + start, width, length)
                : new Rectangle(bounds.X + start, bounds.Y + inset, length, width);
        }
        private static void DrawArrow(Graphics graphics, Rectangle bounds, bool vertical, bool forward, uint state)
        {
            float cx = bounds.Left + bounds.Width / 2f, cy = bounds.Top + bounds.Height / 2f;
            float radius = Math.Min(4f, Math.Min(bounds.Width, bounds.Height) / 3.5f);
            if (radius < 1f) return;
            float direction = forward ? 1f : -1f;
            Color color = (state & Unavailable) != 0 ? StudioTheme.Disabled :
                (state & (HotTracked | Pressed)) != 0 ? StudioTheme.Accent : StudioTheme.Muted;
            var saved = graphics.Save();
            try
            {
                graphics.SmoothingMode = SmoothingMode.AntiAlias;
                using (var pen = new Pen(color, 1.2f) { StartCap = LineCap.Round, EndCap = LineCap.Round, LineJoin = LineJoin.Round })
                {
                    var points = vertical
                        ? new[] { new PointF(cx - radius, cy - direction * radius / 2), new PointF(cx, cy + direction * radius / 2), new PointF(cx + radius, cy - direction * radius / 2) }
                        : new[] { new PointF(cx - direction * radius / 2, cy - radius), new PointF(cx + direction * radius / 2, cy), new PointF(cx - direction * radius / 2, cy + radius) };
                    graphics.DrawLines(pen, points);
                }
            }
            finally { graphics.Restore(saved); }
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
