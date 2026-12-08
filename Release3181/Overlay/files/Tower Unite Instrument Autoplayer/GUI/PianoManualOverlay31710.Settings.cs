using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Linq;
using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    // Live production settings; persistence and visibility remain owned by the single overlay controller.
    internal sealed class PianoManualOverlaySettingsDialog31710 : Form
    {
        private readonly Button showButton;
        private readonly Label visibilityLabel;
        private readonly CheckBox automatic;
        private readonly ComboBox range;
        private readonly PianoManualOverlaySlider3180 sizeSlider, opacitySlider, secondsSlider;
        private bool overlayShown;
        private PianoManualOverlaySettings31710 placement;
        private readonly ToolTip details = new ToolTip();
        internal PianoManualOverlaySettings31710 SelectedSettings
        {
            get { var value = (placement ?? new PianoManualOverlaySettings31710()).ValidatedCopy();
                value.Enabled = AutoShowWhenManual; value.AllKeys = range.SelectedIndex == 1; value.Scale = SizePercent / 100.0;
                value.Opacity = PanelOpacity; value.LookAheadMs = LookAheadSeconds * 1000; return value.ValidatedCopy(); }
        }
        internal void SetSettings(PianoManualOverlaySettings31710 settings)
        {
            placement = (settings ?? new PianoManualOverlaySettings31710()).ValidatedCopy();
            SetAppearance((int)Math.Round(placement.Scale * 100), (float)placement.Opacity,
                (int)Math.Round(placement.LookAheadMs / 1000), placement.AllKeys ? "Все 61 нота" : "Диапазон композиции", placement.Enabled);
        }
        internal void SetTargetHint(string hint)
        {
            if (visibilityLabel.AccessibleDescription != hint)
            { details.SetToolTip(visibilityLabel, hint); visibilityLabel.AccessibleDescription = hint; }
        }
        protected override void Dispose(bool disposing)
        {
            var fonts = new System.Collections.Generic.List<Font>();
            if (disposing)
            {
                var pending = new System.Collections.Generic.Stack<Control>(); pending.Push(this);
                while (pending.Count > 0)
                {
                    Control control = pending.Pop(); Font font = control.Font;
                    if (font != null && font.Unit == GraphicsUnit.Pixel && !fonts.Any(item => ReferenceEquals(item, font))) fonts.Add(font);
                    foreach (Control child in control.Controls) pending.Push(child);
                }
                details.Dispose();
            }
            base.Dispose(disposing);
            foreach (var font in fonts) font.Dispose();
        }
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
                if (overlayShown == value && showButton.Text == (value ? "Скрыть оверлей" : "Показать оверлей")) return;
                overlayShown = value;
                showButton.Text = value ? "Скрыть оверлей" : "Показать оверлей";
                visibilityLabel.Text = value
                    ? "Оверлей открыт. Он останется видимым и после закрытия настроек."
                    : "Настройка временная. «Показать оверлей» закрепляет его отдельно.";
                visibilityLabel.ForeColor = value ? PianoManualOverlayStyle3180.Accent : PianoManualOverlayStyle3180.Muted;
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

        internal PianoManualOverlaySettingsDialog31710(PianoManualOverlaySettings31710 settings, string pauseKey, string stopKey)
        {
            Name = "ManualOverlaySettingsDialog31710";
            Text = "Оверлей нот";
            BackColor = PianoManualOverlayStyle3180.AccentSecondary;
            FormBorderStyle = FormBorderStyle.None;
            Padding = new Padding(1);
            ForeColor = PianoManualOverlayStyle3180.Text;
            Font = PianoManualOverlayStyle3180.Regular(15);
            AutoScaleMode = AutoScaleMode.Dpi;
            AutoScaleDimensions = new SizeF(96, 96);
            ClientSize = new Size(816, 650);
            MinimumSize = new Size(640, 480);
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
                BackColor = PianoManualOverlayStyle3180.Background
            };
            shell.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            shell.RowStyles.Add(new RowStyle(SizeType.Absolute, 64));
            shell.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            shell.RowStyles.Add(new RowStyle(SizeType.Absolute, 52));
            Controls.Add(shell);

            var heading = new Panel { Dock = DockStyle.Fill, Margin = Padding.Empty };
            var title = PianoManualOverlayStyle3180.Label("Оверлей нот", 27);
            if (title.Font.Unit == GraphicsUnit.Pixel) title.Font.Dispose();
            title.Font = PianoManualOverlayStyle3180.Display(23);
            title.AutoSize = false;
            title.Bounds = new Rectangle(0, 0, 680, 36);
            title.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
            var subtitle = PianoManualOverlayStyle3180.Label("Подсказки нот поверх игры", 14, true);
            subtitle.AutoSize = false;
            subtitle.Bounds = new Rectangle(0, 42, 680, 24);
            subtitle.Anchor = title.Anchor;
            heading.Controls.Add(title);
            heading.Controls.Add(subtitle);
            var close = PianoManualOverlayStyle3180.Button("×", 36);
            close.Name = "OverlaySettingsCloseButton";
            close.Height = 36;
            if (close.Font.Unit == GraphicsUnit.Pixel) close.Font.Dispose();
            close.Font = PianoManualOverlayStyle3180.Regular(23);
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

            var body = new PianoManualOverlaySurface3180 { Dock = DockStyle.Fill, AutoScroll = true, Margin = Padding.Empty, BackColor = PianoManualOverlayStyle3180.Panel };
            var content = new TableLayoutPanel
            {
                Dock = DockStyle.Top,
                AutoSize = true,
                AutoSizeMode = AutoSizeMode.GrowAndShrink,
                Padding = new Padding(20, 14, 20, 10),
                ColumnCount = 1,
                RowCount = 10,
                BackColor = PianoManualOverlayStyle3180.Panel
            };
            content.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            body.Controls.Add(content);
            shell.Controls.Add(body, 0, 1);

            var actions = new FlowLayoutPanel { Dock = DockStyle.Fill, AutoSize = true, WrapContents = true, Margin = Padding.Empty };
            showButton = PianoManualOverlayStyle3180.Button("Показать оверлей", 204, true);
            showButton.Name = "ShowOverlayButton";
            showButton.Height = 38;
            showButton.Margin = new Padding(0, 0, 10, 6);
            showButton.Click += delegate
            {
                if (overlayShown)
                {
                    if (HideOverlayRequested != null) HideOverlayRequested(this, EventArgs.Empty);
                }
                else
                {
                    if (ShowOverlayRequested != null) ShowOverlayRequested(this, EventArgs.Empty);
                }
            };
            var customize = PianoManualOverlayStyle3180.Button("Настроить на экране", 228);
            customize.Name = "CustomizeOverlayButton";
            customize.Height = 38;
            customize.Margin = new Padding(0, 0, 0, 6);
            customize.Click += delegate
            {
                if (CustomizeRequested != null) CustomizeRequested(this, EventArgs.Empty);
            };
            actions.Controls.Add(showButton);
            actions.Controls.Add(customize);
            content.Controls.Add(actions, 0, 0);
            content.RowStyles.Add(new RowStyle(SizeType.AutoSize));

            visibilityLabel = PianoManualOverlayStyle3180.Label("Можно открыть и настроить оверлей без запуска композиции.", 13, true);
            visibilityLabel.Name = "OverlayVisibilityDescription";
            visibilityLabel.AutoSize = false;
            visibilityLabel.Height = 28;
            visibilityLabel.Dock = DockStyle.Fill;
            visibilityLabel.Margin = new Padding(0, 0, 0, 2);
            content.Controls.Add(visibilityLabel, 0, 1);
            content.RowStyles.Add(new RowStyle(SizeType.Absolute, 30));

            automatic = new PianoManualOverlayCheck3180
            {
                Name = "AutoShowOverlayCheckBox",
                Text = "Показывать при ручной игре",
                Checked = true,
                AutoSize = true,
                ForeColor = PianoManualOverlayStyle3180.Text,
                Font = PianoManualOverlayStyle3180.Medium(14),
                Margin = new Padding(0, 0, 0, 8),
                UseVisualStyleBackColor = false
            };
            automatic.CheckedChanged += delegate { OnAppearanceChanged(); };
            content.Controls.Add(automatic, 0, 2);
            content.RowStyles.Add(new RowStyle(SizeType.AutoSize));

            var line = new Panel { Height = 1, Dock = DockStyle.Fill, BackColor = PianoManualOverlayStyle3180.Border, Margin = new Padding(0, 0, 0, 10) };
            content.Controls.Add(line, 0, 3);
            content.RowStyles.Add(new RowStyle(SizeType.Absolute, 11));

            sizeSlider = new PianoManualOverlaySlider3180(70, 140, 100) { Name = "OverlaySizeSlider" };
            opacitySlider = new PianoManualOverlaySlider3180(25, 95, 78) { Name = "OverlayOpacitySlider" };
            secondsSlider = new PianoManualOverlaySlider3180(2, 8, 4) { Name = "OverlayLookAheadSlider" };
            AddSliderRow(content, 4, "Размер", sizeSlider, delegate(int value) { return value + "%"; });
            AddSliderRow(content, 5, "Непрозрачность фона", opacitySlider, delegate(int value) { return value + "%"; });
            AddSliderRow(content, 6, "Ноты впереди", secondsSlider, delegate(int value) { return value + " с"; });

            var rangeRow = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 2, RowCount = 1, Margin = new Padding(0, 2, 0, 8) };
            rangeRow.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 42));
            rangeRow.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 58));
            var rangeLabel = PianoManualOverlayStyle3180.Label("Клавиатура", 14);
            rangeLabel.Dock = DockStyle.Fill;
            rangeLabel.TextAlign = ContentAlignment.MiddleLeft;
            range = new PianoManualOverlayCombo3180
            {
                Name = "OverlayRangeChoice",
                DropDownStyle = ComboBoxStyle.DropDownList,
                FlatStyle = FlatStyle.Flat,
                BackColor = PianoManualOverlayStyle3180.Elevated,
                ForeColor = PianoManualOverlayStyle3180.Text,
                Font = PianoManualOverlayStyle3180.Medium(14),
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
            var reset = PianoManualOverlayStyle3180.Button("Вернуть положение", 196);
            reset.Name = "ResetOverlayPositionButton";
            reset.Height = 34;
            reset.Margin = new Padding(0, 0, 0, 0);
            reset.Click += delegate { if (ResetRequested != null) ResetRequested(this, EventArgs.Empty); };
            resetRow.Controls.Add(reset);
            content.Controls.Add(resetRow, 0, 8);
            content.RowStyles.Add(new RowStyle(SizeType.AutoSize));

            var note = PianoManualOverlayStyle3180.Label("Во время игры оверлей пропускает клики.\nПеремещение включается только через «Настроить на экране».", 12, true);
            note.AutoSize = false;
            note.Dock = DockStyle.Fill;
            note.Margin = new Padding(0, 8, 0, 0);
            content.Controls.Add(note, 0, 9);
            content.RowStyles.Add(new RowStyle(SizeType.Absolute, 48));

            var footer = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 2, RowCount = 1, Padding = new Padding(0, 12, 0, 0), Margin = Padding.Empty };
            footer.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            footer.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 136));
            var footerText = PianoManualOverlayStyle3180.Label("Настройте вид и положение под свой экран.", 12, true);
            footerText.AutoSize = false;
            footerText.Dock = DockStyle.Fill;
            footerText.TextAlign = ContentAlignment.MiddleLeft;
            var done = PianoManualOverlayStyle3180.Button("Готово", 136, true);
            done.Name = "OverlaySettingsDoneButton";
            done.Dock = DockStyle.Fill;
            done.Margin = Padding.Empty;
            done.Click += delegate { Close(); };
            footer.Controls.Add(footerText, 0, 0);
            footer.Controls.Add(done, 1, 0);
            shell.Controls.Add(footer, 0, 2);
            AcceptButton = done;
            KeyDown += delegate(object sender, KeyEventArgs e) { if (e.KeyCode == Keys.Escape) { e.SuppressKeyPress = true; Close(); } };
            SetSettings(settings);
            Shown += delegate {
                var area = Screen.FromControl(this).WorkingArea;
                if (Height > area.Height - 20 || Width > area.Width - 20)
                { MinimumSize = new Size(Math.Min(MinimumSize.Width, area.Width - 20), Math.Min(MinimumSize.Height, area.Height - 20));
                  Size = new Size(Math.Min(Width, area.Width - 20), Math.Min(Height, area.Height - 20)); }
            };
        }

        private void AddSliderRow(TableLayoutPanel parent, int row, string text, PianoManualOverlaySlider3180 slider, Func<int, string> format)
        {
            var panel = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 3, RowCount = 1, Margin = new Padding(0, 0, 0, 4) };
            panel.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 42));
            panel.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 46));
            panel.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 12));
            var caption = PianoManualOverlayStyle3180.Label(text, 14);
            if (caption.Font.Unit == GraphicsUnit.Pixel) caption.Font.Dispose();
            caption.Font = PianoManualOverlayStyle3180.Medium(14);
            caption.AutoSize = false;
            caption.TextAlign = ContentAlignment.MiddleLeft;
            caption.Dock = DockStyle.Fill;
            slider.AccessibleName = text;
            slider.Dock = DockStyle.Fill;
            slider.Margin = new Padding(0, 0, 8, 0);
            var value = PianoManualOverlayStyle3180.Label(format(slider.Value), 14);
            if (value.Font.Unit == GraphicsUnit.Pixel) value.Font.Dispose();
            value.Font = PianoManualOverlayStyle3180.Bold(14);
            value.ForeColor = PianoManualOverlayStyle3180.Accent;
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

    internal sealed class PianoManualOverlayCombo3180 : ComboBox
    {
        public PianoManualOverlayCombo3180() { DrawMode = DrawMode.OwnerDrawFixed; ItemHeight = 24; }
        protected override void OnDrawItem(DrawItemEventArgs e)
        {
            Color fill = (e.State & DrawItemState.Selected) != 0 ? PianoManualOverlayStyle3180.Elevated : PianoManualOverlayStyle3180.Panel;
            using (var brush = new SolidBrush(fill)) e.Graphics.FillRectangle(brush, e.Bounds);
            string text = e.Index >= 0 && e.Index < Items.Count ? Convert.ToString(Items[e.Index]) : Text;
            TextRenderer.DrawText(e.Graphics, text, Font, new Rectangle(e.Bounds.X + 5, e.Bounds.Y, Math.Max(0, e.Bounds.Width - 10), e.Bounds.Height), PianoManualOverlayStyle3180.Text,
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
                using(var brush=new SolidBrush(PianoManualOverlayStyle3180.Elevated))graphics.FillRectangle(brush,button);
                float x=Width-13,y=Height/2f;
                using(var pen=new Pen(PianoManualOverlayStyle3180.Accent,1.8f)){graphics.DrawLine(pen,x-4,y-2,x,y+2);graphics.DrawLine(pen,x,y+2,x+4,y-2);}
                using(var pen=new Pen(Focused?PianoManualOverlayStyle3180.Accent:Color.FromArgb(86,108,151),1))graphics.DrawRectangle(pen,0,0,Math.Max(1,Width-1),Math.Max(1,Height-1));
            }
        }
    }

    internal sealed class PianoManualOverlayCheck3180 : CheckBox
    {
        public PianoManualOverlayCheck3180(){SetStyle(ControlStyles.UserPaint|ControlStyles.AllPaintingInWmPaint|ControlStyles.OptimizedDoubleBuffer,true);Cursor=Cursors.Hand;}
        public override Size GetPreferredSize(Size proposedSize){Size s=TextRenderer.MeasureText(Text,Font);return new Size(s.Width+34,Math.Max(28,s.Height+6));}
        protected override void OnPaint(PaintEventArgs e)
        {
            var g=e.Graphics;g.SmoothingMode=SmoothingMode.AntiAlias;g.Clear(Parent==null?PianoManualOverlayStyle3180.Panel:Parent.BackColor);
            RectangleF r=new RectangleF(3,(Height-19)/2f,19,19);
            PianoManualOverlayStyle3180.FillGradient(g,r,Checked?Color.FromArgb(31,83,98):PianoManualOverlayStyle3180.Elevated,PianoManualOverlayStyle3180.Background,5);
            PianoManualOverlayStyle3180.NeonOutline(g,r,5,Checked?PianoManualOverlayStyle3180.Accent:PianoManualOverlayStyle3180.Border,Checked?PianoManualOverlayStyle3180.AccentSecondary:PianoManualOverlayStyle3180.Border,Checked);
            if(Checked)using(var pen=new Pen(PianoManualOverlayStyle3180.Accent,2.2f){StartCap=LineCap.Round,EndCap=LineCap.Round}){g.DrawLine(pen,r.X+4,r.Y+10,r.X+8,r.Y+14);g.DrawLine(pen,r.X+8,r.Y+14,r.X+15,r.Y+5);}
            PianoManualOverlayStyle3180.TextAt(g,Text,Font,Enabled?PianoManualOverlayStyle3180.Text:PianoManualOverlayStyle3180.Muted,new Rectangle(32,0,Math.Max(1,Width-34),Height));
            if(Focused&&ShowFocusCues)ControlPaint.DrawFocusRectangle(g,new Rectangle(29,1,Math.Max(1,Width-31),Height-3),PianoManualOverlayStyle3180.Accent,BackColor);
        }
    }

    internal sealed class PianoManualOverlaySlider3180 : Control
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
        public PianoManualOverlaySlider3180(int min, int max, int value)
        {
            minimum = min;
            maximum = max;
            current = Math.Max(min, Math.Min(max, value));
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.UserPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw | ControlStyles.Selectable, true);
            TabStop = true;
            AccessibleRole = AccessibleRole.Slider;
            BackColor = PianoManualOverlayStyle3180.Panel;
            Height = 36;
        }
        protected override void OnPaint(PaintEventArgs e)
        {
            base.OnPaint(e);
            e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
            float left = 9, right = Math.Max(10, Width - 9), y = Height / 2f;
            float knob = left + (right - left) * (current - minimum) / Math.Max(1f, maximum - minimum);
            using (var track = new Pen(PianoManualOverlayStyle3180.Border, 4) { StartCap = LineCap.Round, EndCap = LineCap.Round }) e.Graphics.DrawLine(track, left, y, right, y);
            for(int w=10;w>=6;w-=2)using(var glow=new Pen(Color.FromArgb(12,PianoManualOverlayStyle3180.Accent),w){StartCap=LineCap.Round,EndCap=LineCap.Round})e.Graphics.DrawLine(glow,left,y,knob,y);
            using(var gradient=new LinearGradientBrush(new RectangleF(left,0,Math.Max(1,right-left),Height),PianoManualOverlayStyle3180.Accent,PianoManualOverlayStyle3180.AccentSecondary,0f))
            using (var active = new Pen(gradient, 4) { StartCap = LineCap.Round, EndCap = LineCap.Round }) e.Graphics.DrawLine(active, left, y, knob, y);
            using(var halo=new SolidBrush(Color.FromArgb(35,PianoManualOverlayStyle3180.Accent)))e.Graphics.FillEllipse(halo,knob-10,y-10,20,20);
            using (var fill = new SolidBrush(PianoManualOverlayStyle3180.Text)) e.Graphics.FillEllipse(fill, knob - 5, y - 5, 10, 10);
            using(var rim=new Pen(PianoManualOverlayStyle3180.Accent,1.5f))e.Graphics.DrawEllipse(rim,knob-6.5f,y-6.5f,13,13);
            if (Focused) ControlPaint.DrawFocusRectangle(e.Graphics, new Rectangle(1, 1, Width - 2, Height - 2), PianoManualOverlayStyle3180.Muted, BackColor);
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

    internal sealed class PianoManualOverlayPlacementPreview31710 : Control
    {
        internal PianoManualOverlaySettings31710 Settings = new PianoManualOverlaySettings31710();
        internal string PauseKey = "F3", StopKey = "F4";
        internal PianoManualOverlayPlacementPreview31710()
        { SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.UserPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw, true); }

        protected override void OnPaint(PaintEventArgs e)
        {
            if (ClientSize.Width < 20 || ClientSize.Height < 20) return;
            e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
            var view = new Rectangle(0, 0, ClientSize.Width - 1, ClientSize.Height - 1);
            using (var background = new LinearGradientBrush(view, Color.FromArgb(43, 61, 76), Color.FromArgb(19, 34, 41), LinearGradientMode.Vertical))
                e.Graphics.FillRectangle(background, view);
            float ratio = Math.Min(view.Width / 1920f, view.Height / 1080f);
            float originX = (view.Width - 1920 * ratio) / 2, originY = (view.Height - 1080 * ratio) / 2;
            var scene = new RectangleF(originX, originY, 1920 * ratio, 1080 * ratio);
            using (var ground = new SolidBrush(Color.FromArgb(32, 54, 51)))
                e.Graphics.FillRectangle(ground, scene.Left, scene.Top + scene.Height * .51f, scene.Width, scene.Height * .49f);
            using (var piano = new SolidBrush(Color.FromArgb(71, 65, 64)))
                e.Graphics.FillRectangle(piano, scene.Left + scene.Width * .22f, scene.Top + scene.Height * .61f,
                    scene.Width * .43f, scene.Height * .13f);
            using (var person = new SolidBrush(Color.FromArgb(20, 25, 30)))
            {
                e.Graphics.FillEllipse(person, scene.Left + scene.Width * .422f, scene.Top + scene.Height * .515f,
                    scene.Width * .045f, scene.Height * .08f);
                e.Graphics.FillRectangle(person, scene.Left + scene.Width * .403f, scene.Top + scene.Height * .59f,
                    scene.Width * .085f, scene.Height * .24f);
            }
            if (Settings.Enabled)
            {
                var placed = PianoManualOverlayLayout31710.Place(new Rectangle(0, 0, 1920, 1080), Settings);
                var frame = ExampleFrame(PauseKey, StopKey, Settings.LookAheadMs);
                using (var bitmap = PianoManualOverlayRenderer31710.CreateBitmap(placed.Size, frame))
                using (var attributes = new ImageAttributes())
                {
                    attributes.SetColorMatrix(new ColorMatrix { Matrix33 = (float)Settings.Opacity });
                    var destination = new Rectangle((int)(originX + placed.X * ratio), (int)(originY + placed.Y * ratio),
                        Math.Max(1, (int)(placed.Width * ratio)), Math.Max(1, (int)(placed.Height * ratio)));
                    e.Graphics.DrawImage(bitmap, destination, 0, 0, bitmap.Width, bitmap.Height, GraphicsUnit.Pixel, attributes);
                }
            }
            using (var font = new Font("Segoe UI", 10, FontStyle.Regular, GraphicsUnit.Pixel))
                PianoManualOverlayRenderer31710.DrawString(e.Graphics, "Схема размещения над персонажем", font,
                    Color.FromArgb(205, 220, 230), new RectangleF(8, view.Bottom - 21, view.Width - 16, 18), StringAlignment.Near);
        }

        internal static PianoManualOverlayFrame31710 ExampleFrame(string pauseKey, string stopKey, double ahead)
        {
            int[] pitches = { 48, 51, 55, 60, 64, 67, 72, 76, 79, 84, 89, 92, 96 };
            var notes = pitches.Select((pitch, index) => {
                int white = Enumerable.Range(0, Core.PianoKeyboardLayout.WhiteKeys.Length)
                    .First(item => Core.PianoKeyboardLayout.GetMidiNote(item, false) == pitch
                        || Core.PianoKeyboardLayout.HasBlackKeyAfter(item) && Core.PianoKeyboardLayout.GetMidiNote(item, false) + 1 == pitch);
                return new PianoManualOverlayNote31710(index + 1, pitch, 1200 + index * 205, 390,
                    Core.PianoKeyboardLayout.WhiteKeys[white], Core.PianoKeyboardLayout.GetMidiNote(white, false) != pitch);
            }).ToArray();
            var score = new PianoManualOverlayScore31710(notes);
            bool dense; var played = new bool[score.Count];
            score.MarkAccepted(60, 1815, played);
            return new PianoManualOverlayFrame31710 { SongName = "Ваша композиция", PositionMs = 1815, DurationMs = 152000,
                PauseKey = pauseKey, StopKey = stopKey, LookAheadMs = ahead,
                Notes = score.Visible(1815, ahead, 4096, out dense), Played = played,
                Held = new System.Collections.Generic.HashSet<int> { 60 } };
        }
    }
}
