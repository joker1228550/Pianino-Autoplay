using System;
using System.Drawing;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private Panel studioGuideHost39, studioGuidePanel39;
        private Control studioGuideComposition39;
        private TableLayoutPanel studioGuideContent39, studioGuideHeader39, studioGuideSteps39, studioGuidePreviewRow39;
        private Label studioGuideIntro39, studioGuideWindowHint39, studioGuidePlayHint39, studioGuidePreviewHint39;
        private readonly Label[] studioGuideStepHints39 = new Label[3];
        private LinkLabel studioGuideToggle39, studioGuideMonitor39;
        private Button studioGuideHide39, studioGuideOpen39, studioGuideWindow39, studioGuidePlay39;
        private ToolStripMenuItem studioGuideCatalogMenu39, studioGuideManualMenu39;
        private bool studioGuideExpanded39, studioGuideExplicit39, studioGuideArranging39;
        private Panel studioGuidePresentationHost3130;
        private Label studioGuideSaveStatus3130;

        private Control CreateStudioTitleGuide39(Control title)
        {
            var host = Grid(1, 2);
            host.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); host.RowStyles.Add(new RowStyle(SizeType.Absolute, 24));
            AddFill(host, title, 0, 0);
            studioGuideToggle39 = new LinkLabel { Name = "StudioGuideToggle39", Text = "Как начать", TextAlign = ContentAlignment.MiddleLeft };
            studioGuideToggle39.LinkClicked += (s, e) => ShowStudioGuide39();
            var bottom = Grid(2, 1); bottom.Name = "StudioTitleStatus3130";
            bottom.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            bottom.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 100));
            var saved = CreateStudioSaveStatus3130();
            AddFill(bottom, saved, 0, 0); AddFill(bottom, studioGuideToggle39, 1, 0);
            saved.Margin = new Padding(11, 0, 3, 0);
            host.Controls.Add(bottom, 0, 1);
            studioGuideToggle39.Margin = new Padding(3, 0, 3, 0);
            DensityRow(host, 1, 22, 24);
            return host;
        }

        private Control CreateStudioGuideHost39(Control composition)
        {
            studioGuideComposition39 = composition;
            studioGuideHost39 = new Panel { Name = "StudioGuideHost39", Dock = DockStyle.Fill, Margin = Padding.Empty };
            studioGuidePanel39 = new Panel { Name = "StudioGuidePanel39", Dock = DockStyle.Fill, AutoScroll = true,
                Margin = Padding.Empty, Padding = new Padding(4), BorderStyle = BorderStyle.FixedSingle };
            studioGuideContent39 = new TableLayoutPanel { Dock = DockStyle.Top, AutoSize = true,
                AutoSizeMode = AutoSizeMode.GrowAndShrink, ColumnCount = 1, RowCount = 3, Margin = Padding.Empty };
            studioGuideContent39.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            for (int row = 0; row < 3; row++) studioGuideContent39.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            studioGuideHeader39 = GuideGrid39(2);
            studioGuideHeader39.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            studioGuideHeader39.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 88));
            studioGuideIntro39 = GuideLabel39("Откройте композицию и выберите режим. Pianino может играть автоматически или ждать ваши ноты.");
            studioGuideHide39 = new StudioButton { Name = "StudioGuideHide39", Text = "Скрыть", Dock = DockStyle.Fill, Margin = new Padding(4) };
            studioGuideHide39.Click += async (s, e) => await DismissStudioGuide39Async();
            studioGuideHeader39.Controls.Add(studioGuideIntro39, 0, 0); studioGuideHeader39.Controls.Add(studioGuideHide39, 1, 0);
            studioGuideContent39.Controls.Add(studioGuideHeader39, 0, 0);

            studioGuideSteps39 = GuideGrid39(3); studioGuideSteps39.RowCount = 2;
            studioGuideSteps39.RowStyles[0].SizeType = SizeType.Absolute;
            studioGuideSteps39.RowStyles[0].Height = 38;
            studioGuideSteps39.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            for (int column = 0; column < 3; column++) studioGuideSteps39.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100f / 3));
            studioGuideOpen39 = new StudioButton { Name = "StudioGuideOpen39", Text = "1  Открыть композицию ▾" };
            studioGuideWindow39 = new StudioButton { Name = "StudioGuideWindow39", Text = "2  Выбрать окно игры" };
            studioGuidePlay39 = new StudioButton { Name = "StudioGuidePlay39", Text = "3  К кнопке «Играть» ↓" };
            Button[] steps = { studioGuideOpen39, studioGuideWindow39, studioGuidePlay39 };
            for (int column = 0; column < steps.Length; column++) AddFill(studioGuideSteps39, steps[column], column, 0);
            studioGuideStepHints39[0] = GuideLabel39("MIDI, каталог или текстовые ноты.");
            studioGuideWindowHint39 = studioGuideStepHints39[1] = GuideLabel39("Выберите игру из списка окон.");
            studioGuidePlayHint39 = studioGuideStepHints39[2] = GuideLabel39("Запуск и остановка — кнопками внизу Студии.");
            StudioTheme.Secondary(studioGuidePlayHint39, true);
            studioGuidePlayHint39.TextAlign = ContentAlignment.TopLeft;
            for (int column = 0; column < 3; column++) studioGuideSteps39.Controls.Add(studioGuideStepHints39[column], column, 1);
            studioGuideContent39.Controls.Add(studioGuideSteps39, 0, 1);
            DensityRow(studioGuideSteps39, 0, 34, 38);

            var choices = new StudioContextMenu3150();
            choices.Items.Add("Открыть файл…", null, async (s, e) => await ChooseCompositionFile3180Async());
            studioGuideCatalogMenu39 = new ToolStripMenuItem("Найти в каталоге MIDI");
            studioGuideCatalogMenu39.Click += (s, e) => { if (!IsDocumentBusy()) tabControl1.SelectedTab = MidiFilesTabPage; };
            studioGuideManualMenu39 = new ToolStripMenuItem("Ввести ноты вручную");
            studioGuideManualMenu39.Click += (s, e) => BeginStudioManualEntry39();
            choices.Items.Add(studioGuideCatalogMenu39); choices.Items.Add(studioGuideManualMenu39);
            studioGuideOpen39.Click += (s, e) => { RefreshStudioGuide39(); choices.Show(studioGuideOpen39, new Point(0, studioGuideOpen39.Height)); };
            studioGuideWindow39.Click += async (s, e) => await ChooseKeyboardTargetAsync();
            studioGuidePlay39.Click += (s, e) =>
            {
                if (IsDocumentBusy() || !Autoplayer.HasPlayableSong) return;
                CollapseStudioGuide39();
                // Guidance focuses the one existing transport; it never starts playback.
                Button play = NeonShellReady3180 ? neonStart3180 : PlayButton;
                play.Select(); play.Focus();
            };
            toolTip1.SetToolTip(studioGuidePlay39, "Показать основную кнопку «Играть». Музыка начнётся только после её нажатия.");
            toolTip1.SetToolTip(studioGuideHide39, "Скрыть подсказку и запомнить выбор. Открыть снова: «Как начать» или «Инструменты» → «Как начать».");

            studioGuidePreviewRow39 = GuideGrid39(2);
            studioGuidePreviewRow39.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            studioGuidePreviewRow39.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 176));
            studioGuidePreviewHint39 = GuideLabel39("Чтобы послушать композицию, выберите «На компьютере» и «Автоматически», затем нажмите «Играть».");
            studioGuideMonitor39 = new LinkLabel { Name = "StudioGuideMonitor39", Text = "Предосмотр →", Dock = DockStyle.Fill,
                AutoSize = true, TextAlign = ContentAlignment.MiddleLeft, Margin = new Padding(4, 1, 4, 1) };
            studioGuideMonitor39.LinkClicked += (s, e) =>
            {
                if (!IsDocumentBusy() && Autoplayer.HasPlayableSong) tabControl1.SelectedTab = PianoOnlineTabPage;
            };
            toolTip1.SetToolTip(studioGuideMonitor39, "Открыть предосмотр без запуска. Выберите «На компьютере» и нажмите «Играть», чтобы услышать композицию.");
            studioGuidePreviewRow39.Controls.Add(studioGuidePreviewHint39, 0, 0); studioGuidePreviewRow39.Controls.Add(studioGuideMonitor39, 1, 0);
            studioGuideContent39.Controls.Add(studioGuidePreviewRow39, 0, 2);
            studioGuidePanel39.Controls.Add(studioGuideContent39);
            // The onboarding overlay must not hide the persistent save state.
            // This fixed footer mirrors the same state without reparenting it or
            // allowing changing status text to measure the guide on every tick.
            studioGuideSaveStatus3130 = new Label { Name = "StudioGuideSaveStatus3130", Dock = DockStyle.Bottom,
                Height = 24, AutoSize = false, AutoEllipsis = true, TextAlign = ContentAlignment.MiddleLeft,
                Padding = new Padding(8, 0, 8, 0), Text = studioSaveStatus3130.Text };
            StudioTheme.Secondary(studioGuideSaveStatus3130, true);
            studioSaveStatus3130.TextChanged += (s, e) => studioGuideSaveStatus3130.Text = studioSaveStatus3130.Text;
            studioSaveStatus3130.ForeColorChanged += (s, e) => studioGuideSaveStatus3130.ForeColor = studioSaveStatus3130.ForeColor;
            studioGuideSaveStatus3130.MouseEnter += (s, e) => toolTip1.SetToolTip(studioGuideSaveStatus3130, toolTip1.GetToolTip(studioSaveStatus3130));
            studioGuideSaveStatus3130.FontChanged += (s, e) => ApplyStudioGuideLayout39();
            studioGuidePresentationHost3130 = new Panel { Name = "StudioGuidePresentation3130", Dock = DockStyle.Fill,
                Margin = Padding.Empty, Padding = Padding.Empty };
            studioGuidePresentationHost3130.Controls.Add(studioGuidePanel39);
            studioGuidePresentationHost3130.Controls.Add(studioGuideSaveStatus3130);
            studioGuideHost39.Controls.Add(composition); studioGuideHost39.Controls.Add(studioGuidePresentationHost3130);
            studioGuideHost39.SizeChanged += (s, e) => UpdateStudioGuideWrap39();
            Disposed += (s, e) => choices.Dispose();
            studioGuideExpanded39 = !studioLayoutPreference.GuideDismissed && !studioLayoutPreference.FirstPlaybackCompleted
                && !Autoplayer.HasPlayableSong;
            RefreshStudioGuide39(); ApplyStudioGuideLayout39();
            return studioGuideHost39;
        }

        private static TableLayoutPanel GuideGrid39(int columns)
        {
            var result = new TableLayoutPanel { Dock = DockStyle.Fill, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink,
                ColumnCount = columns, RowCount = 1, Margin = Padding.Empty };
            result.RowStyles.Add(new RowStyle(SizeType.AutoSize)); return result;
        }

        private static Label GuideLabel39(string text)
        { return new Label { Text = text, AutoSize = true, Dock = DockStyle.Fill, Margin = new Padding(4, 1, 4, 1), TextAlign = ContentAlignment.MiddleLeft }; }

        private int StudioGuideRowHeight39 { get { return studioGuideExpanded39 ? (StudioTheme.Compact ? 128 : 136)
            + (int)Math.Ceiling((studioGuideSaveStatus3130?.Font.Height ?? 16) / Math.Max(.5f, StudioDpiScale39)) + 8
            : (StudioTheme.Compact ? 64 : 72); } }

        private void ShowStudioGuide39()
        {
            if (isClosing || IsDisposed || studioGuideHost39 == null) return;
            tabControl1.SelectedTab = MainTabPage;
            studioGuideExplicit39 = true; studioGuideExpanded39 = true;
            RefreshStudioGuide39(); ApplyStudioGuideLayout39();
        }

        private void CollapseStudioGuide39()
        {
            studioGuideExpanded39 = studioGuideExplicit39 = false;
            ApplyStudioGuideLayout39();
        }

        private async Task DismissStudioGuide39Async()
        {
            CollapseStudioGuide39(); studioLayoutPreference.GuideDismissed = true;
            await SaveStudioLayoutPreferenceAsync();
        }

        private void BeginStudioManualEntry39()
        {
            if (IsDocumentBusy() || Autoplayer.IsTimedSong) return;
            CollapseStudioGuide39();
            SetStudioSurfaceVisible3163(studioEmptyScore, false, ref studioEmptyVisible3163);
            SetStudioSurfaceVisible3163(studioMusicRoll, false, ref studioMusicVisible3163);
            SetStudioSurfaceVisible3163(NoteTextBox, true, ref studioTextVisible3163);
            NoteTextBox.BringToFront(); NoteTextBox.Focus();
        }

        private void RefreshStudioGuide39()
        {
            if (studioGuideHost39 == null || IsDisposed || isClosing) return;
            bool hasMusic = Autoplayer.HasPlayableSong, idle = !IsDocumentBusy();
            if (!studioGuideExpanded39) return;
            bool windowReady = IsSelectedKeyboardTargetValid();
            studioGuideOpen39.Text = hasMusic ? "1  Композиция открыта ✓" : "1  Открыть композицию ▾";
            studioGuideWindow39.Text = windowReady ? "2  Окно выбрано ✓" : "2  Выбрать окно игры";
            studioGuideOpen39.Enabled = studioGuideWindow39.Enabled = idle;
            studioGuideCatalogMenu39.Enabled = idle; studioGuideManualMenu39.Enabled = idle && !Autoplayer.IsTimedSong;
            studioGuidePlay39.Enabled = studioGuideMonitor39.Enabled = idle && hasMusic;
            string playHint = "Старт " + startKey + " · Пауза " + pauseKey + " · Стоп " + stopKey;
            if (studioGuidePlayHint39.Text != playHint)
            {
                studioGuidePlayHint39.Text = playHint;
                toolTip1.SetToolTip(studioGuidePlayHint39, startKey + " — играть; " + pauseKey
                    + " — пауза / продолжение; " + stopKey + " — стоп.");
            }
            string windowHint = windowReady ? "Окно выбрано; можно изменить." : "Выберите игру из списка окон.";
            if (studioGuideWindowHint39.Text != windowHint) studioGuideWindowHint39.Text = windowHint;
        }

        private async Task CompleteStudioGuideAsync()
        {
            if (studioLayoutPreference.FirstPlaybackCompleted) return;
            studioLayoutPreference.FirstPlaybackCompleted = true;
            if (!studioGuideExplicit39) CollapseStudioGuide39();
            await SaveStudioLayoutPreferenceAsync();
        }

        private void ApplyStudioGuideLayout39()
        {
            if (studioGuideHost39 == null || studioHomeGrid == null || studioGuideArranging39 || IsDisposed) return;
            if (NeonShellReady3180) { ArrangeNeonStudio3180(); return; }
            studioGuideArranging39 = true;
            try
            {
                float scale = StudioDpiScale39;
                studioGuidePresentationHost3130.Visible = studioGuideExpanded39; studioGuideComposition39.Visible = !studioGuideExpanded39;
                if (studioGuideExpanded39) studioGuidePresentationHost3130.BringToFront(); else studioGuideComposition39.BringToFront();
                studioGuideSaveStatus3130.Height = studioGuideSaveStatus3130.Font.Height + StudioVisuals312.Scale(8, scale);
                studioHomeGrid.RowStyles[0].Height = StudioGuideRowHeight39 * scale;
                UpdateStudioGuideWrap39();
            }
            finally { studioGuideArranging39 = false; }
        }

        private void UpdateStudioGuideWrap39()
        {
            if (studioGuideHost39 == null || studioGuideHeader39 == null || IsDisposed) return;
            float scale = StudioDpiScale39;
            int width = Math.Max(120, (NeonShellReady3180 ? studioGuidePresentationHost3130.ClientSize.Width
                : studioGuideHost39.ClientSize.Width) - (int)(20 * scale));
            studioGuideHeader39.ColumnStyles[1].Width = 88 * scale;
            studioGuidePreviewRow39.ColumnStyles[1].Width = 176 * scale;
            studioGuideIntro39.MaximumSize = new Size(Math.Max(40, width - (int)(100 * scale)), 0);
            foreach (Label hint in studioGuideStepHints39) hint.MaximumSize = new Size(Math.Max(40, width / 3 - (int)(10 * scale)), 0);
            studioGuidePreviewHint39.MaximumSize = new Size(Math.Max(40, width - (int)(188 * scale)), 0);
        }
    }
}
