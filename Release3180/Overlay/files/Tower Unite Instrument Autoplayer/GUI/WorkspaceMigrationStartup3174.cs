using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    // This runs before Settings.Default is read. Do not apply StudioTheme here:
    // theme initialization can otherwise cache an empty, not-yet-migrated profile.
    internal static class WorkspaceMigrationStartup3174
    {
        internal static bool Initialize(string applicationDirectory)
        {
            return Initialize((token, progress) => WorkspaceStorage.Initialize(applicationDirectory, token, progress));
        }

        internal static bool Initialize(Action<CancellationToken, Action<int>> initialize)
        {
            using (var cancellation = new CancellationTokenSource())
            {
                int copiedFiles = 0;
                Task worker = Task.Run(() => initialize(cancellation.Token, count => Interlocked.Exchange(ref copiedFiles, count)));
                // Normal launches with a completed migration journal finish here,
                // without creating a native window or flashing a progress dialog.
                Task.WhenAny(worker, Task.Delay(250)).GetAwaiter().GetResult();
                if (!worker.IsCompleted)
                {
                    using (var window = new WorkspaceMigrationProgressForm3174(worker, cancellation,
                        () => Volatile.Read(ref copiedFiles))) window.ShowDialog();
                }
                try { worker.GetAwaiter().GetResult(); return !cancellation.IsCancellationRequested; }
                catch (OperationCanceledException) { if (cancellation.IsCancellationRequested) return false; throw; }
            }
        }
    }

    internal sealed class WorkspaceMigrationProgressForm3174 : Form
    {
        private readonly Task worker;
        private readonly CancellationTokenSource cancellation;
        private readonly Func<int> copiedFiles;
        private readonly System.Windows.Forms.Timer timer = new System.Windows.Forms.Timer { Interval = 100 };
        private readonly Label count = new Label { Name = "MigrationCount3174", AutoSize = true, Dock = DockStyle.Top };
        private readonly Label state = new Label { Name = "MigrationState3174", AutoSize = true, Dock = DockStyle.Top,
            Text = "Переносим прежние данные. Исходные файлы сохраняются; прерванный перенос продолжится при следующем запуске." };
        private readonly Button cancel = new WorkspaceMigrationButton3180 { Name = "MigrationCancel3174", Text = "Отменить запуск", AutoSize = true,
            Padding = new Padding(14, 7, 14, 7), MinimumSize = new Size(170, 42) };
        private readonly Font bodyFont3180 = NativeFont3180(StudioFonts3180.Regular(15));
        private readonly Font buttonFont3180 = NativeFont3180(StudioFonts3180.Medium(14));
        private bool closingReady;

        internal WorkspaceMigrationProgressForm3174(Task operation, CancellationTokenSource source, Func<int> progress)
        {
            worker = operation; cancellation = source; copiedFiles = progress;
            Name = "WorkspaceMigrationProgressForm3174"; Text = "Перенос данных в папку программы";
            // Embedded fonts and literal palette values are independent of
            // Settings.Default: migration must finish before profile-aware UI.
            Font = bodyFont3180; cancel.Font = buttonFont3180;
            BackColor = Color.FromArgb(8, 13, 25); ForeColor = Color.FromArgb(244, 247, 255);
            AutoScaleMode = AutoScaleMode.Dpi; AutoScaleDimensions = new SizeF(96, 96);
            StartPosition = FormStartPosition.CenterScreen; ClientSize = new Size(560, 250);
            MinimumSize = new Size(490, 280); MaximizeBox = false; MinimizeBox = false;
            var root = new TableLayoutPanel { Dock = DockStyle.Fill, Padding = new Padding(16), ColumnCount = 1, RowCount = 4 };
            root.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            root.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            root.RowStyles.Add(new RowStyle(SizeType.AutoSize)); root.RowStyles.Add(new RowStyle(SizeType.Absolute, 30)); root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            state.Margin = new Padding(0, 0, 0, 12); count.Margin = new Padding(0, 0, 0, 8);
            state.ForeColor = Color.FromArgb(244, 247, 255); count.ForeColor = Color.FromArgb(161, 178, 205);
            root.Controls.Add(state, 0, 0); root.Controls.Add(count, 0, 1);
            root.Controls.Add(new ProgressBar { Name = "MigrationProgress3174", Dock = DockStyle.Top,
                Style = ProgressBarStyle.Marquee, MarqueeAnimationSpeed = 35 }, 0, 2);
            cancel.Anchor = AnchorStyles.Right; cancel.Margin = Padding.Empty; root.Controls.Add(cancel, 0, 3); Controls.Add(root);
            root.SizeChanged += (s, e) => state.MaximumSize = count.MaximumSize = new Size(Math.Max(160, root.ClientSize.Width - root.Padding.Horizontal), 0);
            cancel.Click += (s, e) => RequestCancellation();
            Shown += (s, e) => { RefreshProgress(); timer.Start(); };
            timer.Tick += (s, e) => RefreshProgress();
            FormClosing += (s, e) => { if (!closingReady && !worker.IsCompleted) { e.Cancel = true; RequestCancellation(); } };
            Disposed += (s, e) => { timer.Stop(); timer.Dispose(); bodyFont3180.Dispose(); buttonFont3180.Dispose(); };
            StudioWindowChrome3180.Attach(this);
        }

        private static Font NativeFont3180(Font pixels)
        { using (pixels) return new Font(pixels.FontFamily, pixels.Size * 72f / 96f, pixels.Style, GraphicsUnit.Point); }

        private void RefreshProgress()
        {
            count.Text = "Проверено файлов: " + Math.Max(0, copiedFiles()).ToString("N0");
            if (worker.IsCompleted) { closingReady = true; Close(); }
        }

        private void RequestCancellation()
        {
            if (cancellation.IsCancellationRequested) return;
            cancel.Enabled = false;
            state.Text = "Останавливаем перенос и сохраняем прогресс. Дождитесь завершения — готовые файлы останутся на месте.";
            cancellation.Cancel();
        }
    }

    // Startup-safe skin: no StudioTheme.Apply, Settings or Autoplayer access.
    internal sealed class WorkspaceMigrationButton3180 : Button
    {
        private bool hovered, pressed;
        internal WorkspaceMigrationButton3180()
        {
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint
                | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw, true);
            FlatStyle = FlatStyle.Flat; FlatAppearance.BorderSize = 0; Cursor = Cursors.Hand;
        }
        protected override void OnMouseEnter(EventArgs e) { hovered = true; base.OnMouseEnter(e); Invalidate(); }
        protected override void OnMouseLeave(EventArgs e) { hovered = false; base.OnMouseLeave(e); Invalidate(); }
        protected override void OnMouseDown(MouseEventArgs e) { if (e.Button == MouseButtons.Left) pressed = true; base.OnMouseDown(e); Invalidate(); }
        protected override void OnMouseUp(MouseEventArgs e) { pressed = false; base.OnMouseUp(e); Invalidate(); }
        protected override void OnMouseCaptureChanged(EventArgs e) { if (!Capture) pressed = false; base.OnMouseCaptureChanged(e); Invalidate(); }
        protected override void OnKeyDown(KeyEventArgs e) { if (e.KeyCode == Keys.Space) pressed = true; base.OnKeyDown(e); Invalidate(); }
        protected override void OnKeyUp(KeyEventArgs e) { pressed = false; base.OnKeyUp(e); Invalidate(); }
        protected override void OnGotFocus(EventArgs e) { base.OnGotFocus(e); Invalidate(); }
        protected override void OnLostFocus(EventArgs e) { pressed = false; base.OnLostFocus(e); Invalidate(); }
        protected override void OnPaint(PaintEventArgs e)
        {
            e.Graphics.Clear(Parent == null ? Color.FromArgb(8, 13, 25) : Parent.BackColor);
            e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
            float scale = Math.Max(1, DeviceDpi / 96f);
            var bounds = new RectangleF(3 * scale, 3 * scale, Math.Max(0, Width - 6 * scale), Math.Max(0, Height - 6 * scale));
            Color first = Enabled ? Color.FromArgb(29, 43, 68) : Color.FromArgb(22, 31, 49);
            Color second = Enabled ? Color.FromArgb(18, 28, 48) : Color.FromArgb(16, 24, 39);
            if (Enabled && pressed) { first = Color.FromArgb(24, 36, 57); second = Color.FromArgb(16, 24, 42); }
            else if (Enabled && hovered) { first = Color.FromArgb(49, 62, 84); second = Color.FromArgb(33, 39, 69); }
            StudioNeonVisuals3180.Gradient(e.Graphics, bounds, first, second, 10 * scale);
            bool active = Enabled && (hovered || Focused);
            StudioNeonVisuals3180.Outline(e.Graphics, bounds, 10 * scale,
                active ? Color.FromArgb(88, 245, 245) : Color.FromArgb(74, 108, 143),
                active ? Color.FromArgb(169, 139, 255) : Color.FromArgb(57, 73, 104), active, scale);
            TextRenderer.DrawText(e.Graphics, Text, Font, Rectangle.Inflate(ClientRectangle, -(int)(10 * scale), -(int)(5 * scale)),
                Enabled ? Color.FromArgb(244, 247, 255) : Color.FromArgb(101, 118, 144),
                TextFormatFlags.SingleLine | TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPrefix);
            if (Focused && ShowFocusCues) ControlPaint.DrawFocusRectangle(e.Graphics,
                Rectangle.Inflate(ClientRectangle, -(int)(7 * scale), -(int)(7 * scale)), Color.FromArgb(169, 139, 255), BackColor);
        }
    }
}
