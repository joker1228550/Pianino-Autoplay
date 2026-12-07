using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;

namespace Pianino.DesignReview
{
    // Review-only native form. It does not read or write the user's profile.
    public class OverlaySettingsForm : Form
    {
        private readonly Button showButton;
        private readonly Label visibilityLabel;
        private readonly CheckBox automatic;
        private readonly ComboBox range;
        private readonly ReviewSlider sizeSlider, opacitySlider, secondsSlider;
        private bool overlayShown;
        private bool updatingAppearance;

        public event EventHandler ShowOverlayRequested;
        public event EventHandler HideOverlayRequested;
        public event EventHandler CustomizeRequested;
        public event EventHandler ResetRequested;
        public event EventHandler AppearanceChanged;

        public bool IsOverlayShown
        {
            get { return overlayShown; }
            set
            {
                overlayShown = value;
                showButton.Text = value ? "Скрыть оверлей" : "Показать оверлей";
                visibilityLabel.Text = value
                    ? "Оверлей открыт. Он останется видимым и после закрытия настроек."
                    : "Можно открыть и настроить оверлей без запуска композиции.";
                visibilityLabel.ForeColor = value ? DesignTheme.Accent : DesignTheme.Muted;
            }
        }

        public string SelectedRange { get { return Convert.ToString(range.SelectedItem); } }
        public float PanelOpacity { get { return opacitySlider.Value / 100f; } }
        public int SizePercent { get { return sizeSlider.Value; } }
        public int LookAheadSeconds { get { return secondsSlider.Value; } }
        public bool AutoShowWhenManual { get { return automatic.Checked; } }

        public void SetAppearance(int sizePercent, float opacity, int seconds, string selectedRange, bool autoShow)
        {
            updatingAppearance = true;
            try
            {
                sizeSlider.Value = sizePercent;
                opacitySlider.Value = (int)Math.Round(opacity * 100);
                secondsSlider.Value = seconds;
                range.SelectedIndex = string.Equals(selectedRange, "Все 61 нота", StringComparison.Ordinal) ? 1 : 0;
                automatic.Checked = autoShow;
            }
            finally { updatingAppearance = false; }
            OnAppearanceChanged();
        }

        public OverlaySettingsForm()
        {
            Name = "OverlaySettingsForm";
            Text = "Оверлей нот";
            BackColor = DesignTheme.AccentSecondary;
            FormBorderStyle = FormBorderStyle.None;
            Padding = new Padding(1);
            ForeColor = DesignTheme.Text;
            Font = DesignTheme.Regular(15);
            AutoScaleMode = AutoScaleMode.Dpi;
            AutoScaleDimensions = new SizeF(96, 96);
            ClientSize = new Size(816, 650);
            MinimumSize = new Size(720, 650);
            StartPosition = FormStartPosition.CenterParent;
            MaximizeBox = false;
            MinimizeBox = false;
            ShowInTaskbar = false;
            KeyPreview = true;

            var shell = new TableLayoutPanel
            {
                Dock = DockStyle.Fill,
                Padding = new Padding(28, 22, 28, 20),
                ColumnCount = 1,
                RowCount = 3,
                BackColor = DesignTheme.Background
            };
            shell.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            shell.RowStyles.Add(new RowStyle(SizeType.Absolute, 64));
            shell.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            shell.RowStyles.Add(new RowStyle(SizeType.Absolute, 52));
            Controls.Add(shell);

            var heading = new Panel { Dock = DockStyle.Fill, Margin = Padding.Empty };
            var title = DesignTheme.Label("Оверлей нот", 27);
            title.Font = DesignTheme.Display(23);
            title.AutoSize = false;
            title.Bounds = new Rectangle(0, 0, 680, 36);
            title.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
            var subtitle = DesignTheme.Label("Подсказки нот поверх игры", 14, true);
            subtitle.AutoSize = false;
            subtitle.Bounds = new Rectangle(0, 42, 680, 24);
            subtitle.Anchor = title.Anchor;
            heading.Controls.Add(title);
            heading.Controls.Add(subtitle);
            var close = DesignTheme.Button("×", 36);
            close.Name = "OverlaySettingsCloseButton";
            close.Height = 36;
            close.Font = DesignTheme.Regular(23);
            close.AccessibleName = "Закрыть настройки оверлея";
            close.Anchor = AnchorStyles.Top | AnchorStyles.Right;
            close.Click += delegate { Close(); };
            heading.Controls.Add(close);
            heading.SizeChanged += delegate
            {
                close.Location = new Point(Math.Max(0, heading.ClientSize.Width - close.Width), 0);
                title.Width = Math.Max(1, heading.ClientSize.Width - 48);
                subtitle.Width = title.Width;
                close.BringToFront();
            };
            AttachHeaderDrag(heading);
            AttachHeaderDrag(title);
            AttachHeaderDrag(subtitle);
            shell.Controls.Add(heading, 0, 0);

            var body = new SurfacePanel { Dock = DockStyle.Fill, AutoScroll = true, Margin = Padding.Empty, BackColor = DesignTheme.Panel };
            var content = new TableLayoutPanel
            {
                Dock = DockStyle.Top,
                AutoSize = true,
                AutoSizeMode = AutoSizeMode.GrowAndShrink,
                Padding = new Padding(20, 14, 20, 10),
                ColumnCount = 1,
                RowCount = 10,
                BackColor = DesignTheme.Panel
            };
            content.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            body.Controls.Add(content);
            shell.Controls.Add(body, 0, 1);

            var actions = new FlowLayoutPanel { Dock = DockStyle.Fill, AutoSize = true, WrapContents = true, Margin = Padding.Empty };
            showButton = DesignTheme.Button("Показать оверлей", 204, true);
            showButton.Name = "ShowOverlayButton";
            showButton.Height = 38;
            showButton.Margin = new Padding(0, 0, 10, 6);
            showButton.Click += delegate
            {
                if (overlayShown)
                {
                    IsOverlayShown = false;
                    if (HideOverlayRequested != null) HideOverlayRequested(this, EventArgs.Empty);
                }
                else
                {
                    IsOverlayShown = true;
                    if (ShowOverlayRequested != null) ShowOverlayRequested(this, EventArgs.Empty);
                }
            };
            var customize = DesignTheme.Button("Настроить на экране", 228);
            customize.Name = "CustomizeOverlayButton";
            customize.Height = 38;
            customize.Margin = new Padding(0, 0, 0, 6);
            customize.Click += delegate
            {
                IsOverlayShown = true;
                if (CustomizeRequested != null) CustomizeRequested(this, EventArgs.Empty);
            };
            actions.Controls.Add(showButton);
            actions.Controls.Add(customize);
            content.Controls.Add(actions, 0, 0);
            content.RowStyles.Add(new RowStyle(SizeType.AutoSize));

            visibilityLabel = DesignTheme.Label("Можно открыть и настроить оверлей без запуска композиции.", 13, true);
            visibilityLabel.Name = "OverlayVisibilityDescription";
            visibilityLabel.AutoSize = false;
            visibilityLabel.Height = 28;
            visibilityLabel.Dock = DockStyle.Fill;
            visibilityLabel.Margin = new Padding(0, 0, 0, 2);
            content.Controls.Add(visibilityLabel, 0, 1);
            content.RowStyles.Add(new RowStyle(SizeType.Absolute, 30));

            automatic = new ReviewCheckBox
            {
                Name = "AutoShowOverlayCheckBox",
                Text = "Показывать при ручной игре",
                Checked = true,
                AutoSize = true,
                ForeColor = DesignTheme.Text,
                Font = DesignTheme.Medium(14),
                Margin = new Padding(0, 0, 0, 8),
                UseVisualStyleBackColor = false
            };
            automatic.CheckedChanged += delegate { OnAppearanceChanged(); };
            content.Controls.Add(automatic, 0, 2);
            content.RowStyles.Add(new RowStyle(SizeType.AutoSize));

            var line = new Panel { Height = 1, Dock = DockStyle.Fill, BackColor = DesignTheme.Border, Margin = new Padding(0, 0, 0, 10) };
            content.Controls.Add(line, 0, 3);
            content.RowStyles.Add(new RowStyle(SizeType.Absolute, 11));

            sizeSlider = new ReviewSlider(70, 140, 100) { Name = "OverlaySizeSlider" };
            opacitySlider = new ReviewSlider(25, 95, 78) { Name = "OverlayOpacitySlider" };
            secondsSlider = new ReviewSlider(2, 8, 4) { Name = "OverlayLookAheadSlider" };
            AddSliderRow(content, 4, "Размер", sizeSlider, delegate(int value) { return value + "%"; });
            AddSliderRow(content, 5, "Непрозрачность фона", opacitySlider, delegate(int value) { return value + "%"; });
            AddSliderRow(content, 6, "Ноты впереди", secondsSlider, delegate(int value) { return value + " с"; });

            var rangeRow = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 2, RowCount = 1, Margin = new Padding(0, 2, 0, 8) };
            rangeRow.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 42));
            rangeRow.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 58));
            var rangeLabel = DesignTheme.Label("Клавиатура", 14);
            rangeLabel.Dock = DockStyle.Fill;
            rangeLabel.TextAlign = ContentAlignment.MiddleLeft;
            range = new ReviewComboBox
            {
                Name = "OverlayRangeChoice",
                DropDownStyle = ComboBoxStyle.DropDownList,
                FlatStyle = FlatStyle.Flat,
                BackColor = DesignTheme.Elevated,
                ForeColor = DesignTheme.Text,
                Font = DesignTheme.Medium(14),
                Dock = DockStyle.Fill,
                Margin = new Padding(0, 3, 0, 0)
            };
            range.Items.AddRange(new object[] { "Диапазон композиции", "Все 61 нота" });
            range.SelectedIndex = 0;
            range.SelectedIndexChanged += delegate { OnAppearanceChanged(); };
            rangeRow.Controls.Add(rangeLabel, 0, 0);
            rangeRow.Controls.Add(range, 1, 0);
            content.Controls.Add(rangeRow, 0, 7);
            content.RowStyles.Add(new RowStyle(SizeType.Absolute, 42));

            var resetRow = new FlowLayoutPanel { Dock = DockStyle.Fill, AutoSize = true, Margin = Padding.Empty, WrapContents = false };
            var reset = DesignTheme.Button("Вернуть положение", 196);
            reset.Name = "ResetOverlayPositionButton";
            reset.Height = 34;
            reset.Margin = new Padding(0, 0, 0, 0);
            reset.Click += delegate { if (ResetRequested != null) ResetRequested(this, EventArgs.Empty); };
            resetRow.Controls.Add(reset);
            content.Controls.Add(resetRow, 0, 8);
            content.RowStyles.Add(new RowStyle(SizeType.AutoSize));

            var note = DesignTheme.Label("Во время игры оверлей пропускает клики.\nПеремещение включается только через «Настроить на экране».", 12, true);
            note.AutoSize = false;
            note.Dock = DockStyle.Fill;
            note.Margin = new Padding(0, 8, 0, 0);
            content.Controls.Add(note, 0, 9);
            content.RowStyles.Add(new RowStyle(SizeType.Absolute, 48));

            var footer = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 2, RowCount = 1, Padding = new Padding(0, 12, 0, 0), Margin = Padding.Empty };
            footer.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            footer.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 136));
            var footerText = DesignTheme.Label("Настройте вид и положение под свой экран.", 12, true);
            footerText.AutoSize = false;
            footerText.Dock = DockStyle.Fill;
            footerText.TextAlign = ContentAlignment.MiddleLeft;
            var done = DesignTheme.Button("Готово", 136, true);
            done.Name = "OverlaySettingsDoneButton";
            done.Dock = DockStyle.Fill;
            done.Margin = Padding.Empty;
            done.Click += delegate { Close(); };
            footer.Controls.Add(footerText, 0, 0);
            footer.Controls.Add(done, 1, 0);
            shell.Controls.Add(footer, 0, 2);
            AcceptButton = done;
            KeyDown += delegate(object sender, KeyEventArgs e) { if (e.KeyCode == Keys.Escape) { e.SuppressKeyPress = true; Close(); } };
        }

        private void AddSliderRow(TableLayoutPanel parent, int row, string text, ReviewSlider slider, Func<int, string> format)
        {
            var panel = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 3, RowCount = 1, Margin = new Padding(0, 0, 0, 4) };
            panel.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 42));
            panel.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 46));
            panel.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 12));
            var caption = DesignTheme.Label(text, 14);
            caption.Font = DesignTheme.Medium(14);
            caption.AutoSize = false;
            caption.TextAlign = ContentAlignment.MiddleLeft;
            caption.Dock = DockStyle.Fill;
            slider.Dock = DockStyle.Fill;
            slider.Margin = new Padding(0, 0, 8, 0);
            var value = DesignTheme.Label(format(slider.Value), 14);
            value.Font = DesignTheme.Bold(14);
            value.ForeColor = DesignTheme.Accent;
            value.AutoSize = false;
            value.Dock = DockStyle.Fill;
            value.TextAlign = ContentAlignment.MiddleRight;
            slider.ValueChanged += delegate { value.Text = format(slider.Value); OnAppearanceChanged(); };
            panel.Controls.Add(caption, 0, 0);
            panel.Controls.Add(slider, 1, 0);
            panel.Controls.Add(value, 2, 0);
            parent.Controls.Add(panel, 0, row);
            parent.RowStyles.Add(new RowStyle(SizeType.Absolute, 42));
        }

        private void OnAppearanceChanged()
        {
            if (!updatingAppearance && AppearanceChanged != null) AppearanceChanged(this, EventArgs.Empty);
        }

        private void AttachHeaderDrag(Control region)
        {
            bool moving = false;
            Point pointerOrigin = Point.Empty, windowOrigin = Point.Empty;
            region.MouseDown += delegate(object sender, MouseEventArgs e)
            {
                if (e.Button != MouseButtons.Left) return;
                moving = true;
                pointerOrigin = Cursor.Position;
                windowOrigin = Location;
                region.Capture = true;
            };
            region.MouseMove += delegate
            {
                if (!moving) return;
                Point point = Cursor.Position;
                Location = new Point(windowOrigin.X + point.X - pointerOrigin.X, windowOrigin.Y + point.Y - pointerOrigin.Y);
            };
            region.MouseUp += delegate(object sender, MouseEventArgs e)
            {
                if (e.Button != MouseButtons.Left) return;
                moving = false;
                region.Capture = false;
            };
            region.MouseCaptureChanged += delegate { if (!region.Capture) moving = false; };
        }
    }

    internal sealed class ReviewComboBox : ComboBox
    {
        public ReviewComboBox() { DrawMode = DrawMode.OwnerDrawFixed; ItemHeight = 24; }
        protected override void OnDrawItem(DrawItemEventArgs e)
        {
            Color fill = (e.State & DrawItemState.Selected) != 0 ? DesignTheme.Elevated : DesignTheme.Panel;
            using (var brush = new SolidBrush(fill)) e.Graphics.FillRectangle(brush, e.Bounds);
            string text = e.Index >= 0 && e.Index < Items.Count ? Convert.ToString(Items[e.Index]) : Text;
            TextRenderer.DrawText(e.Graphics, text, Font, new Rectangle(e.Bounds.X + 5, e.Bounds.Y, Math.Max(0, e.Bounds.Width - 10), e.Bounds.Height), DesignTheme.Text,
                TextFormatFlags.Left | TextFormatFlags.VerticalCenter | TextFormatFlags.SingleLine | TextFormatFlags.EndEllipsis);
        }
        protected override void WndProc(ref Message m)
        {
            base.WndProc(ref m);
            if (m.Msg != 0x000F || !IsHandleCreated || IsDisposed) return;
            using (var graphics = Graphics.FromHwnd(Handle))
            {
                graphics.SmoothingMode=SmoothingMode.AntiAlias;
                var button=new Rectangle(Width-25,1,24,Math.Max(1,Height-2));
                using(var brush=new SolidBrush(DesignTheme.Elevated))graphics.FillRectangle(brush,button);
                float x=Width-13,y=Height/2f;
                using(var pen=new Pen(DesignTheme.Accent,1.8f)){graphics.DrawLine(pen,x-4,y-2,x,y+2);graphics.DrawLine(pen,x,y+2,x+4,y-2);}
                using(var pen=new Pen(Focused?DesignTheme.Accent:Color.FromArgb(86,108,151),1))graphics.DrawRectangle(pen,0,0,Math.Max(1,Width-1),Math.Max(1,Height-1));
            }
        }
    }

    internal sealed class ReviewCheckBox : CheckBox
    {
        public ReviewCheckBox(){SetStyle(ControlStyles.UserPaint|ControlStyles.AllPaintingInWmPaint|ControlStyles.OptimizedDoubleBuffer,true);Cursor=Cursors.Hand;}
        public override Size GetPreferredSize(Size proposedSize){Size s=TextRenderer.MeasureText(Text,Font);return new Size(s.Width+34,Math.Max(28,s.Height+6));}
        protected override void OnPaint(PaintEventArgs e)
        {
            var g=e.Graphics;g.SmoothingMode=SmoothingMode.AntiAlias;g.Clear(Parent==null?DesignTheme.Panel:Parent.BackColor);
            RectangleF r=new RectangleF(3,(Height-19)/2f,19,19);
            DesignTheme.FillGradient(g,r,Checked?Color.FromArgb(31,83,98):DesignTheme.Elevated,DesignTheme.Background,5);
            DesignTheme.NeonOutline(g,r,5,Checked?DesignTheme.Accent:DesignTheme.Border,Checked?DesignTheme.AccentSecondary:DesignTheme.Border,Checked);
            if(Checked)using(var pen=new Pen(DesignTheme.Accent,2.2f){StartCap=LineCap.Round,EndCap=LineCap.Round}){g.DrawLine(pen,r.X+4,r.Y+10,r.X+8,r.Y+14);g.DrawLine(pen,r.X+8,r.Y+14,r.X+15,r.Y+5);}
            DesignTheme.TextAt(g,Text,Font,Enabled?DesignTheme.Text:DesignTheme.Muted,new Rectangle(32,0,Math.Max(1,Width-34),Height));
            if(Focused&&ShowFocusCues)ControlPaint.DrawFocusRectangle(g,new Rectangle(29,1,Math.Max(1,Width-31),Height-3),DesignTheme.Accent,BackColor);
        }
    }

    internal sealed class ReviewSlider : Control
    {
        private int current;
        private readonly int minimum, maximum;
        public event EventHandler ValueChanged;
        public int Value
        {
            get { return current; }
            set
            {
                int next = Math.Max(minimum, Math.Min(maximum, value));
                if (next == current) return;
                current = next;
                Invalidate();
                if (ValueChanged != null) ValueChanged(this, EventArgs.Empty);
            }
        }
        public ReviewSlider(int min, int max, int value)
        {
            minimum = min;
            maximum = max;
            current = Math.Max(min, Math.Min(max, value));
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.UserPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw | ControlStyles.Selectable, true);
            TabStop = true;
            AccessibleRole = AccessibleRole.Slider;
            BackColor = DesignTheme.Panel;
            Height = 36;
        }
        protected override void OnPaint(PaintEventArgs e)
        {
            base.OnPaint(e);
            e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
            float left = 9, right = Math.Max(10, Width - 9), y = Height / 2f;
            float knob = left + (right - left) * (current - minimum) / Math.Max(1f, maximum - minimum);
            using (var track = new Pen(DesignTheme.Border, 4) { StartCap = LineCap.Round, EndCap = LineCap.Round }) e.Graphics.DrawLine(track, left, y, right, y);
            for(int w=10;w>=6;w-=2)using(var glow=new Pen(Color.FromArgb(12,DesignTheme.Accent),w){StartCap=LineCap.Round,EndCap=LineCap.Round})e.Graphics.DrawLine(glow,left,y,knob,y);
            using(var gradient=new LinearGradientBrush(new RectangleF(left,0,Math.Max(1,right-left),Height),DesignTheme.Accent,DesignTheme.AccentSecondary,0f))
            using (var active = new Pen(gradient, 4) { StartCap = LineCap.Round, EndCap = LineCap.Round }) e.Graphics.DrawLine(active, left, y, knob, y);
            using(var halo=new SolidBrush(Color.FromArgb(35,DesignTheme.Accent)))e.Graphics.FillEllipse(halo,knob-10,y-10,20,20);
            using (var fill = new SolidBrush(DesignTheme.Text)) e.Graphics.FillEllipse(fill, knob - 5, y - 5, 10, 10);
            using(var rim=new Pen(DesignTheme.Accent,1.5f))e.Graphics.DrawEllipse(rim,knob-6.5f,y-6.5f,13,13);
            if (Focused) ControlPaint.DrawFocusRectangle(e.Graphics, new Rectangle(1, 1, Width - 2, Height - 2), DesignTheme.Muted, BackColor);
        }
        protected override void OnMouseDown(MouseEventArgs e)
        {
            base.OnMouseDown(e);
            if (e.Button != MouseButtons.Left) return;
            Focus();
            Capture = true;
            SetFromPosition(e.X);
        }
        protected override void OnMouseMove(MouseEventArgs e) { base.OnMouseMove(e); if (Capture && (e.Button & MouseButtons.Left) != 0) SetFromPosition(e.X); }
        protected override void OnMouseUp(MouseEventArgs e) { base.OnMouseUp(e); if (e.Button == MouseButtons.Left) Capture = false; }
        protected override bool IsInputKey(Keys keyData) { Keys k = keyData & Keys.KeyCode; return k == Keys.Left || k == Keys.Right || k == Keys.Home || k == Keys.End || base.IsInputKey(keyData); }
        protected override void OnKeyDown(KeyEventArgs e)
        {
            base.OnKeyDown(e);
            if (e.KeyCode == Keys.Left) Value--;
            else if (e.KeyCode == Keys.Right) Value++;
            else if (e.KeyCode == Keys.Home) Value = minimum;
            else if (e.KeyCode == Keys.End) Value = maximum;
            else return;
            e.Handled = true;
            e.SuppressKeyPress = true;
        }
        protected override void OnGotFocus(EventArgs e) { base.OnGotFocus(e); Invalidate(); }
        protected override void OnLostFocus(EventArgs e) { base.OnLostFocus(e); Invalidate(); }
        private void SetFromPosition(int x) { Value = minimum + (int)Math.Round((maximum - minimum) * Math.Max(0, Math.Min(1, (x - 9) / (double)Math.Max(1, Width - 18)))); }
    }
}
