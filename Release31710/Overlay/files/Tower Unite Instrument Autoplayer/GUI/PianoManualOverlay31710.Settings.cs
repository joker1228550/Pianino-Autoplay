using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Linq;
using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    internal sealed class PianoManualOverlaySettingsDialog31710 : DarkUI.Forms.DarkForm
    {
        private readonly CheckBox enabled;
        private readonly NumericUpDown center, top, width, height, scale, opacity, ahead;
        private readonly PianoManualOverlayPlacementPreview31710 preview;
        private bool updating;
        internal PianoManualOverlaySettings31710 SelectedSettings { get; private set; }

        internal PianoManualOverlaySettingsDialog31710(PianoManualOverlaySettings31710 settings, string pauseKey, string stopKey)
        {
            Text = "HUD ручного режима"; Name = "ManualOverlaySettingsDialog31710";
            ShowInTaskbar = false; StartPosition = FormStartPosition.CenterParent;
            FormBorderStyle = FormBorderStyle.Sizable; MinimizeBox = false; MaximizeBox = false;
            AutoScaleMode = AutoScaleMode.Font; Font = StudioTheme.BodyFont;
            ClientSize = new Size(800, 700); MinimumSize = new Size(640, 560);
            var root = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 1, RowCount = 3, Padding = new Padding(18) };
            root.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            root.RowStyles.Add(new RowStyle(SizeType.Absolute, 72));
            root.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            root.RowStyles.Add(new RowStyle(SizeType.Absolute, 48));
            var description = new Label { Dock = DockStyle.Fill, AutoSize = false, UseMnemonic = false,
                Text = "Подсказки появляются над выбранной игрой в ручном режиме. Работает в оконном и безрамочном режиме. "
                    + "Положение сохраняется относительно игрового окна; его можно подстроить под персонажа." };
            root.Controls.Add(description, 0, 0);
            var scroll = new Panel { Dock = DockStyle.Fill, AutoScroll = true };
            var content = new TableLayoutPanel { Dock = DockStyle.Top, AutoSize = true, ColumnCount = 2, RowCount = 10,
                Padding = new Padding(0, 0, 12, 12) };
            content.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 68));
            content.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 32));
            enabled = new CheckBox { Name = "OverlayEnabled31710", Text = "Показывать HUD при ручной игре", AutoSize = true,
                Dock = DockStyle.Fill, Margin = new Padding(0, 4, 0, 12) };
            content.Controls.Add(enabled, 0, 0); content.SetColumnSpan(enabled, 2);
            preview = new PianoManualOverlayPlacementPreview31710 { Dock = DockStyle.Fill, Height = 212,
                MinimumSize = new Size(500, 200), Margin = new Padding(0, 0, 0, 12), PauseKey = pauseKey, StopKey = stopKey };
            content.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            content.RowStyles.Add(new RowStyle(SizeType.Absolute, 224));
            content.Controls.Add(preview, 0, 1); content.SetColumnSpan(preview, 2);
            center = AddNumber(content, 2, "Центр по горизонтали, %", "OverlayCenter31710", 5, 95, 1);
            top = AddNumber(content, 3, "Отступ сверху, %", "OverlayTop31710", 0, 80, 1);
            width = AddNumber(content, 4, "Ширина HUD, %", "OverlayWidth31710", 30, 90, 0);
            height = AddNumber(content, 5, "Высота HUD, %", "OverlayHeight31710", 20, 65, 0);
            scale = AddNumber(content, 6, "Общий масштаб, %", "OverlayScale31710", 75, 160, 0);
            opacity = AddNumber(content, 7, "Непрозрачность, %", "OverlayOpacity31710", 35, 100, 0);
            ahead = AddNumber(content, 8, "Ноты впереди, секунд", "OverlayAhead31710", 1.5m, 8, 1);
            var hint = new Label { AutoSize = true, Dock = DockStyle.Fill, UseMnemonic = false,
                Text = "Все 61 клавиша остаются видимыми. ↑ означает Shift + указанную клавишу. "
                    + "Красный цвет показывает ваше нажатие. HUD пропускает мышь к игре.", Margin = new Padding(0, 12, 0, 0) };
            content.Controls.Add(hint, 0, 9); content.SetColumnSpan(hint, 2);
            content.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            scroll.Controls.Add(content); root.Controls.Add(scroll, 0, 1);

            var footer = new FlowLayoutPanel { Dock = DockStyle.Fill, FlowDirection = FlowDirection.RightToLeft, WrapContents = false };
            var save = new StudioButton { Text = "Сохранить", Name = "OverlaySave31710", AutoSize = true, Height = 36, MinimumSize = new Size(120, 36) };
            var cancel = new StudioButton { Text = "Отмена", Name = "OverlayCancel31710", AutoSize = true, Height = 36,
                MinimumSize = new Size(104, 36), DialogResult = DialogResult.Cancel };
            var reset = new StudioButton { Text = "По умолчанию", Name = "OverlayReset31710", AutoSize = true, Height = 36, MinimumSize = new Size(142, 36) };
            footer.Controls.AddRange(new Control[] { save, cancel, reset }); root.Controls.Add(footer, 0, 2);
            Controls.Add(root); AcceptButton = save; CancelButton = cancel;
            save.Click += (sender, args) => { SelectedSettings = ReadSettings(); DialogResult = DialogResult.OK; Close(); };
            reset.Click += (sender, args) => Fill(new PianoManualOverlaySettings31710());
            enabled.CheckedChanged += Changed;
            foreach (var number in new[] { center, top, width, height, scale, opacity, ahead }) number.ValueChanged += Changed;
            StudioTheme.Apply(this); StudioTheme.Primary(save);
            Fill(settings ?? new PianoManualOverlaySettings31710());
        }

        private static NumericUpDown AddNumber(TableLayoutPanel content, int row, string caption, string name,
            decimal minimum, decimal maximum, int decimals)
        {
            var label = new Label { Text = caption, AutoSize = true, Dock = DockStyle.Fill, TextAlign = ContentAlignment.MiddleLeft,
                Margin = new Padding(0, 6, 8, 5), UseMnemonic = false };
            var input = new NumericUpDown { Name = name, Minimum = minimum, Maximum = maximum, DecimalPlaces = decimals,
                Increment = decimals > 0 ? .5m : 1, Dock = DockStyle.Fill, Margin = new Padding(0, 4, 0, 4),
                AccessibleName = caption, ThousandsSeparator = false };
            content.Controls.Add(label, 0, row); content.Controls.Add(input, 1, row);
            content.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            return input;
        }

        private void Fill(PianoManualOverlaySettings31710 input)
        {
            var settings = input.ValidatedCopy(); updating = true;
            try
            {
                enabled.Checked = settings.Enabled; center.Value = (decimal)(settings.CenterX * 100);
                top.Value = (decimal)(settings.Top * 100); width.Value = (decimal)(settings.Width * 100);
                height.Value = (decimal)(settings.Height * 100); scale.Value = (decimal)(settings.Scale * 100);
                opacity.Value = (decimal)(settings.Opacity * 100); ahead.Value = (decimal)(settings.LookAheadMs / 1000);
            }
            finally { updating = false; }
            Changed(this, EventArgs.Empty);
        }

        private PianoManualOverlaySettings31710 ReadSettings()
        {
            return new PianoManualOverlaySettings31710 { Enabled = enabled.Checked,
                CenterX = (double)center.Value / 100, Top = (double)top.Value / 100,
                Width = (double)width.Value / 100, Height = (double)height.Value / 100,
                Scale = (double)scale.Value / 100, Opacity = (double)opacity.Value / 100,
                LookAheadMs = (double)ahead.Value * 1000 }.ValidatedCopy();
        }

        private void Changed(object sender, EventArgs args)
        { if (!updating) { preview.Settings = ReadSettings(); preview.Invalidate(); } }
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
