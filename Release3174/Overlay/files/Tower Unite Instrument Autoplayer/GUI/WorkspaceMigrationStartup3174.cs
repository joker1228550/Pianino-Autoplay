using System;
using System.Drawing;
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
        private readonly Button cancel = new Button { Name = "MigrationCancel3174", Text = "Отменить запуск", AutoSize = true, MinimumSize = new Size(150, 36) };
        private bool closingReady;

        internal WorkspaceMigrationProgressForm3174(Task operation, CancellationTokenSource source, Func<int> progress)
        {
            worker = operation; cancellation = source; copiedFiles = progress;
            Name = "WorkspaceMigrationProgressForm3174"; Text = "Перенос данных в папку программы";
            Font = new Font("Segoe UI", 10); AutoScaleMode = AutoScaleMode.Dpi; AutoScaleDimensions = new SizeF(96, 96);
            StartPosition = FormStartPosition.CenterScreen; ClientSize = new Size(530, 220);
            MinimumSize = new Size(490, 250); MaximizeBox = false; MinimizeBox = false;
            var root = new TableLayoutPanel { Dock = DockStyle.Fill, Padding = new Padding(16), ColumnCount = 1, RowCount = 4 };
            root.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            root.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            root.RowStyles.Add(new RowStyle(SizeType.AutoSize)); root.RowStyles.Add(new RowStyle(SizeType.Absolute, 30)); root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            state.Margin = new Padding(0, 0, 0, 12); count.Margin = new Padding(0, 0, 0, 8);
            root.Controls.Add(state, 0, 0); root.Controls.Add(count, 0, 1);
            root.Controls.Add(new ProgressBar { Name = "MigrationProgress3174", Dock = DockStyle.Top,
                Style = ProgressBarStyle.Marquee, MarqueeAnimationSpeed = 35 }, 0, 2);
            cancel.Anchor = AnchorStyles.Right; cancel.Margin = Padding.Empty; root.Controls.Add(cancel, 0, 3); Controls.Add(root);
            root.SizeChanged += (s, e) => state.MaximumSize = count.MaximumSize = new Size(Math.Max(160, root.ClientSize.Width - root.Padding.Horizontal), 0);
            cancel.Click += (s, e) => RequestCancellation();
            Shown += (s, e) => { RefreshProgress(); timer.Start(); };
            timer.Tick += (s, e) => RefreshProgress();
            FormClosing += (s, e) => { if (!closingReady && !worker.IsCompleted) { e.Cancel = true; RequestCancellation(); } };
            Disposed += (s, e) => { timer.Stop(); timer.Dispose(); };
        }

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
}
