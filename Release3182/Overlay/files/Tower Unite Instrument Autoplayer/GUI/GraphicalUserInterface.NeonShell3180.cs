using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    internal sealed class NeonUiPreference3180
    {
        public bool ReducedMotion { get; set; }
        public int Destination { get; set; }
        public int Method { get; set; }
    }

    public partial class GraphicalUserInterface
    {
        private Panel neonShell3180, neonHeader3180, neonNavigation3180, neonHome3180, neonHero3180, neonLegacy3180;
        private StudioNeonSurface3180 neonScore3180, neonLibrary3180, neonTransport3180;
        private Control neonScoreHost3180, neonListHost3180;
        private StudioActionRow3122 neonPreviewOptions3180;
        private Action arrangeStudioPreview3180;
        private StudioSegment3180 neonDestination3180, neonMode3180, neonLibraryTabs3180, neonScoreView3180;
        private StudioButton neonStart3180, neonPause3180, neonStop3180, neonPrevious3180, neonNext3180;
        private StudioButton neonOverlay3180, neonPartActions3180, neonAdd3180, neonCollection3180, neonLibraryToggle3180, neonRestoreRemoval3181;
        private StudioNeonNowPlaying3180 neonNowPlaying3180;
        private StudioSeekBar315 neonSeek3180, neonVolume3180;
        private Label neonEyebrow3180, neonTitle3180, neonMetadata3180, neonTargetCaption3180, neonGame3180,
            neonLibraryTitle3180, neonCount3180, neonScoreCaption3180, neonWhere3180, neonHow3180,
            neonInstruction3180, neonTime3180, neonVolumeLabel3180, neonFooter3180, neonBrand3180, neonBrandSub3180;
        private Label neonMusicGroup3180, neonToolsGroup3180, neonNavigationFooter3180;
        private bool neonArranging3180, neonStartPending3180, neonUpdatingSelection3180, neonManualVisible3180, neonLibraryOpen3180, neonShortLayout3180, neonLowHeight3180;
        private NeonUiPreference3180 neonPreference3180 = new NeonUiPreference3180();
        private readonly List<Font> neonOwnedFonts3180 = new List<Font>();
        private readonly Dictionary<Control, Font> neonOwnedFontTargets3180 = new Dictionary<Control, Font>();
        private float neonFontScale3180 = -1;
        private string NeonPreferencePath3180 { get { return Path.Combine(WorkbenchFolder, "neon-ui3180.json"); } }
        internal bool NeonShellReady3180 { get { return neonShell3180 != null; } }
        internal bool NeonReducedMotion3180
        {
            get { return neonPreference3180.ReducedMotion; }
            set { if (neonPreference3180.ReducedMotion == value) return; neonPreference3180.ReducedMotion = value; SaveNeonPreference3180(); RefreshNeonPlayback3180(); }
        }

        private Label NeonLabel3180(string name, string text, bool muted = false)
        {
            var label = new Label { Name = name, Text = text, AutoSize = false, AutoEllipsis = true, BackColor = Color.Transparent,
                ForeColor = muted ? StudioTheme.Muted : StudioTheme.Text, TextAlign = ContentAlignment.MiddleLeft, Margin = Padding.Empty };
            // Retain semantic foreground roles when Settings reapplies the theme.
            // The exact R2 sizes are assigned by the owned font bindings below.
            if (muted) StudioTheme.Secondary(label);
            return label;
        }
        private StudioButton NeonButton3180(string name, string text, StudioIcon3150 glyph = StudioIcon3150.None)
        { return new StudioButton { Name = name, Text = text, Glyph3150 = glyph, AccessibleName = text,
            AutoSize = false, Margin = Padding.Empty, Padding = new Padding(string.IsNullOrEmpty(text) ? 4 : 8, 0,
                string.IsNullOrEmpty(text) ? 4 : 8, 0), Font = StudioTheme.ButtonFont }; }
        private static void NeonAdopt3180(Control parent, Control child)
        { child.Dock = DockStyle.None; child.Anchor = AnchorStyles.Top | AnchorStyles.Left; child.Margin = Padding.Empty; parent.Controls.Add(child); }

        private void InitializeNeonStudio3180()
        {
            if (neonShell3180 != null) return;
            try
            {
                if (File.Exists(NeonPreferencePath3180) && new FileInfo(NeonPreferencePath3180).Length < 8192)
                    neonPreference3180 = new JavaScriptSerializer().Deserialize<NeonUiPreference3180>(File.ReadAllText(NeonPreferencePath3180)) ?? new NeonUiPreference3180();
            }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException || error is ArgumentException || error is InvalidOperationException)
            { neonPreference3180 = new NeonUiPreference3180(); }
            SuspendLayout();
            try
            {
                neonLegacy3180 = new Panel { Name = "NeonLegacyControllers3180", Visible = false, Size = new Size(1, 1) };
                Controls.Add(neonLegacy3180); NeonAdopt3180(neonLegacy3180, studioFrame); studioFrame.Visible = false;
                neonShell3180 = new StudioBufferedPanel3163 { Name = "NeonStudioShell3180", Dock = DockStyle.Fill, BackColor = StudioTheme.Background };
                neonHeader3180 = new Panel { Name = "NeonHeader3180", BackColor = StudioTheme.Background };
                neonNavigation3180 = new StudioBufferedPanel3163 { Name = "NeonNavigation3180", BackColor = StudioTheme.Background, AutoScroll = true };
                neonHome3180 = new StudioBufferedPanel3163 { Name = "NeonHome3180", Dock = DockStyle.Fill, BackColor = StudioTheme.Background };
                neonHero3180 = new StudioBufferedPanel3163 { Name = "NeonCompositionHeader3180", BackColor = StudioTheme.Background };
                neonScore3180 = new StudioNeonSurface3180 { Name = "NeonScore3180" };
                neonLibrary3180 = new StudioNeonSurface3180 { Name = "NeonLibrary3180" };
                neonTransport3180 = new StudioNeonSurface3180 { Name = "NeonGlobalTransport3180" };
                Controls.Add(neonShell3180); neonShell3180.BringToFront();
                NeonAdopt3180(neonShell3180, tabControl1);
                neonShell3180.Controls.AddRange(new Control[] { neonNavigation3180, neonHeader3180, neonHero3180, neonTransport3180, neonLibrary3180 });
                neonShell3180.Paint += (sender, args) =>
                {
                    float scale = StudioDpiScale39;
                    using (var pen = new Pen(StudioTheme.Border))
                        args.Graphics.DrawLine(pen, neonNavigation3180.Right, 20 * scale, neonNavigation3180.Right, neonShell3180.Height - 20 * scale);
                };
                neonHeader3180.Paint += (sender, args) =>
                {
                    float scale = StudioDpiScale39;
                    using (var pen = new Pen(StudioTheme.Border)) args.Graphics.DrawLine(pen, 24 * scale, neonHeader3180.Height - 1, neonHeader3180.Width - 24 * scale, neonHeader3180.Height - 1);
                    using (var pen = new Pen(Color.FromArgb(80, StudioTheme.Accent))) args.Graphics.DrawLine(pen, 25 * scale, neonHeader3180.Height - 1, 150 * scale, neonHeader3180.Height - 1);
                };
                foreach (Control old in MainTabPage.Controls.Cast<Control>().ToArray()) NeonAdopt3180(neonLegacy3180, old);
                MainTabPage.Padding = Padding.Empty; MainTabPage.AutoScroll = false; MainTabPage.Controls.Add(neonHome3180);
                neonHome3180.Controls.Add(neonScore3180);
                neonScoreHost3180 = FindNeonControl3180(studioHomeGrid, "StudioScoreHost");
                if (neonScoreHost3180 == null) throw new InvalidOperationException("Не найдено действующее представление партитуры.");
                NeonAdopt3180(neonScore3180, neonScoreHost3180);
                NeonAdopt3180(neonScore3180, studioGuidePresentationHost3130);
                // The new empty-score welcome is the first-run entry point.
                // The complete existing guide remains available explicitly from
                // Tools and is shown inside the score without hiding transport.
                if (!studioGuideExplicit39) studioGuideExpanded39 = false;
                studioGuidePresentationHost3130.Visible = studioGuideExpanded39;
                studioGuidePresentationHost3130.SizeChanged += (sender, args) => UpdateStudioGuideWrap39();
                NeonAdopt3180(neonScore3180, manualStudioPanel31710); manualStudioPanel31710.Visible = false;
                manualStudioPanel31710.MeasuredHeightChanged += (sender, args) => ArrangeNeonStudio3180();
                neonListHost3180 = PlaylistSongsListBox.Parent;
                NeonAdopt3180(neonLibrary3180, neonListHost3180);
                StudioListScrollHost3182.Wrap(PlaylistSongsListBox, true);

                neonBrand3180 = NeonLabel3180("NeonBrand3180", "PIANINO");
                neonBrandSub3180 = NeonLabel3180("NeonBrandSubtitle3180", "S T U D I O"); neonBrandSub3180.ForeColor = StudioTheme.AccentSecondary;
                neonMusicGroup3180 = NeonLabel3180("NeonMusicGroup3180", "МУЗЫКА", true);
                neonToolsGroup3180 = NeonLabel3180("NeonToolsGroup3180", "ИНСТРУМЕНТЫ", true);
                neonNavigationFooter3180 = NeonLabel3180("NeonNavigationFooter3180", "PIANINO  /  STUDIO", true);
                neonNavigation3180.Controls.AddRange(new Control[] { neonBrand3180, neonBrandSub3180, neonMusicGroup3180, neonToolsGroup3180, neonNavigationFooter3180 });
                neonNavigation3180.Paint += (sender, args) =>
                {
                    float scale = StudioDpiScale39; int offset = neonNavigation3180.AutoScrollPosition.Y;
                    var bounds = new RectangleF(23 * scale, offset + 30 * scale, 34 * scale, 36 * scale);
                    args.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
                    StudioNeonVisuals3180.Gradient(args.Graphics, bounds, Color.FromArgb(18, 40, 56), Color.FromArgb(18, 40, 56), 9 * scale);
                    StudioNeonVisuals3180.Outline(args.Graphics, bounds, 9 * scale, StudioTheme.Accent, StudioTheme.AccentSecondary, false, scale);
                    StudioIcons3150.Draw(args.Graphics, new Rectangle((int)(29 * scale), offset + (int)(37 * scale), (int)(22 * scale), (int)(22 * scale)), StudioIcon3150.Piano, StudioTheme.Accent);
                };
                foreach (int i in new[] { 0, 6, 4, 3, 8, 7, 1, 5 }) NeonAdopt3180(neonNavigation3180, studioNavigation[i]);
                studioNavigation[5].Text = "Помощь"; studioNavigation[7].Text = "Предосмотр";
                NeonAdopt3180(neonHeader3180, studioSectionLabel); NeonAdopt3180(neonHeader3180, studioStateLabel);
                NeonAdopt3180(neonHeader3180, workbenchMenuButton);
                NeonAdopt3180(neonHeader3180, studioOperationCancelButton);
                studioOperationCancelButton.VisibleChanged += (sender, args) => ArrangeNeonStudio3180();
                if (automaticUpdateNotice3122 != null) NeonAdopt3180(neonShell3180, automaticUpdateNotice3122);
                neonLibraryToggle3180 = NeonButton3180("NeonLibraryToggle3180", "Моя музыка", StudioIcon3150.Catalog);
                neonLibraryToggle3180.Click += (sender, args) =>
                {
                    neonLibraryOpen3180 = !neonLibraryOpen3180; ArrangeNeonStudio3180();
                    if (neonLibraryOpen3180 && neonLibrary3180.AutoScroll)
                        neonLibrary3180.ScrollControlIntoView(neonLibraryTabs3180.SelectedIndex == 2 ? (Control)neonQueueScroll3182 : neonListHost3180);
                };
                neonHeader3180.Controls.Add(neonLibraryToggle3180);
                neonEyebrow3180 = NeonLabel3180("NeonEyebrow3180", "ВАШЕ МУЗЫКАЛЬНОЕ ПРОСТРАНСТВО", true); neonHeader3180.Controls.Add(neonEyebrow3180);
                neonTitle3180 = NeonLabel3180("NeonSongTitle3180", MainSongMetaLabel.Text);
                neonTitle3180.ContextMenuStrip = studioMetadataMenu;
                neonMetadata3180 = NeonLabel3180("NeonSongMetadata3180", "Добавьте первую композицию", true);
                neonTargetCaption3180 = NeonLabel3180("NeonTargetCaption3180", "ОКНО ИГРЫ", true);
                neonGame3180 = NeonLabel3180("NeonGameTarget3180", "Выберите окно игры");
                neonOverlay3180 = NeonButton3180("NeonOverlay3180", "Оверлей нот", StudioIcon3150.Window);
                neonOverlay3180.Click += (s, e) => ShowManualOverlaySettings31710();
                toolTip1.SetToolTip(neonOverlay3180, "Показать оверлей без композиции и настроить положение, размер и прозрачность.");
                neonHero3180.Controls.AddRange(new Control[] { neonTitle3180, neonMetadata3180, neonTargetCaption3180, neonGame3180, neonOverlay3180 });
                NeonAdopt3180(neonHero3180, MainSongCoverPictureBox); MainSongCoverPictureBox.SizeMode = PictureBoxSizeMode.Zoom;
                MainSongCoverPictureBox.Paint += (sender, args) =>
                {
                    if (MainSongCoverPictureBox.Image != null && tabControl1.SelectedTab != MidiFilesTabPage || MainSongCoverPictureBox.Width < 30) return;
                    var g = args.Graphics; float scale = MainSongCoverPictureBox.Width / 68f; g.Clear(StudioTheme.Background); g.SmoothingMode = SmoothingMode.AntiAlias;
                    var bounds = new RectangleF(1, 1, MainSongCoverPictureBox.Width - 2, MainSongCoverPictureBox.Height - 2);
                    StudioNeonVisuals3180.Gradient(g, bounds, Color.FromArgb(25, 62, 78), Color.FromArgb(47, 28, 83), 16 * scale, 45);
                    StudioNeonVisuals3180.Outline(g, bounds, 16 * scale, Color.FromArgb(120, StudioTheme.AccentSecondary), Color.FromArgb(120, StudioTheme.AccentSecondary), false, scale);
                    using (var pen = new Pen(Color.FromArgb(60, StudioTheme.Accent), 5 * scale)) g.DrawEllipse(pen, 14 * scale, 14 * scale, MainSongCoverPictureBox.Width - 28 * scale, MainSongCoverPictureBox.Height - 28 * scale);
                    using (var pen = new Pen(StudioTheme.Accent, 1.4f * scale)) g.DrawEllipse(pen, 15 * scale, 15 * scale, MainSongCoverPictureBox.Width - 30 * scale, MainSongCoverPictureBox.Height - 30 * scale);
                    StudioNeonVisuals3180.Activity(g, new RectangleF(23 * scale, 21 * scale, 25 * scale, 25 * scale), StudioNavigationActivity3180.Playing, .15);
                };
                NeonAdopt3180(neonHero3180, selectGameWindowButton); selectGameWindowButton.Text = "Выбрать окно";
                NeonAdopt3180(neonHero3180, compositionSettingsButton311); compositionSettingsButton311.Text = "Параметры"; compositionSettingsButton311.Visible = true;
                NeonAdopt3180(neonHero3180, studioPrepareGameButton3175);
                studioPrepareGameButton3175.AutoSize = false; studioPrepareGameButton3175.MinimumSize = Size.Empty;
                studioPrepareGameButton3175.Visible = true;
                neonScoreCaption3180 = NeonLabel3180("NeonScoreCaption3180", "Партитура");
                neonScoreView3180 = new StudioSegment3180("Ноты", "Клавиши") { Name = "NeonScoreView3180", AccessibleName = "Вид партитуры" };
                neonScoreView3180.SelectItem(studioLayoutPreference.MusicalOverview ? 0 : 1, false);
                neonScoreView3180.SelectionChanged += async (s, e) =>
                { await SelectStudioNotationViewAsync(neonScoreView3180.SelectedIndex == 0); RefreshNeonDocument3180(); };
                neonPartActions3180 = NeonButton3180("NeonPartActions3180", "", StudioIcon3150.More); neonPartActions3180.AccessibleName = "Действия с партией";
                neonScore3180.Controls.AddRange(new Control[] { neonScoreCaption3180, neonScoreView3180, neonPartActions3180 });
                NeonAdopt3180(neonScore3180, musicWorkspaceButton); musicWorkspaceButton.Text = "Дорожки"; musicWorkspaceButton.Visible = true;

                neonLibraryTitle3180 = NeonLabel3180("NeonLibraryTitle3180", "Моя музыка");
                neonCount3180 = NeonLabel3180("NeonLibraryCount3180", "0"); neonCount3180.ForeColor = StudioTheme.Accent;
                neonAdd3180 = NeonButton3180("NeonAddMusic3180", "Добавить музыку", StudioIcon3150.Open);
                neonAdd3180.Click += (s, e) => playlistAddMenu.Show(neonAdd3180, new Point(0, neonAdd3180.Height));
                neonCollection3180 = NeonButton3180("NeonCollection3180", "", StudioIcon3150.More); neonCollection3180.AccessibleName = "Коллекция";
                neonCollection3180.Click += (s, e) => playlistCollectionsMenu.Show(neonCollection3180, new Point(0, neonCollection3180.Height));
                neonLibraryTabs3180 = new StudioSegment3180("Все", "Избранное", "Очередь") { Name = "NeonLibraryTabs3180", AccessibleName = "Раздел моей музыки" };
                neonLibraryTabs3180.SelectionChanged += async (s, e) => await SelectNeonLibraryTab3180Async();
                neonLibrary3180.Controls.AddRange(new Control[] { neonLibraryTitle3180, neonCount3180, neonAdd3180, neonCollection3180, neonLibraryTabs3180 });
                NeonAdopt3180(neonLibrary3180, playlistSearchHost3140); playlistSearchHost3140.BackColor = StudioTheme.Background;
                playlistSearch.AccessibleName = "Поиск в моей музыке";
                InitializeNeonQueue3180(); InitializeNeonMenus3180();
                InitializeNeonTransport3180();
                InitializeNeonPreviewPresentation3180();
                neonFooter3180 = NeonLabel3180("NeonFooter3180", "", true); neonShell3180.Controls.Add(neonFooter3180);
                neonRestoreRemoval3181 = NeonButton3180("NeonRestoreRemoval3181", "Восстановить");
                neonRestoreRemoval3181.MinimumSize = Size.Empty;
                neonRestoreRemoval3181.Visible = false;
                neonRestoreRemoval3181.Click += async (s, e) => await UndoCapturedPlaylistRemoval3130Async(playlistUndoReceipt3130);
                neonShell3180.Controls.Add(neonRestoreRemoval3181);
                toolTip1.SetToolTip(neonRestoreRemoval3181, "Вернуть именно последнюю показанную группу удалённых композиций.");
                NeonAdopt3180(neonShell3180, studioSaveStatus3130);
                studioSaveStatus3130.TextAlign = ContentAlignment.MiddleRight;
                MainSongMetaLabel.TextChanged += (s, e) => RefreshNeonDocument3180();
                OutputStatusLabel.TextChanged += (s, e) => { RefreshNeonDocument3180(); RefreshNeonPlayback3180(); };
                keyboardTargetLabel.TextChanged += (s, e) => RefreshNeonDocument3180();
                PlaylistStatusLabel.TextChanged += (s, e) => RefreshNeonFooter3180();
                ErrorLabel.TextChanged += (s, e) => RefreshNeonFooter3180();
                ErrorLabel.VisibleChanged += (s, e) => RefreshNeonFooter3180();
                PlaylistSongsListBox.FontChanged += (s, e) => UpdateNeonPlaylistMetrics3180();
                studioStateTimer.Tick += (s, e) => { if (!isClosing && Visible && WindowState != FormWindowState.Minimized) { RefreshNeonDocument3180(); RefreshNeonPlayback3180(); RefreshNeonQueue3180(); } };
                tabControl1.SelectedIndexChanged += (s, e) =>
                { ArrangeNeonStudio3180(); RefreshNeonDocument3180(); MainSongCoverPictureBox.Invalidate(); RefreshNeonPlayback3180(); };
                neonShell3180.SizeChanged += (s, e) => ArrangeNeonStudio3180();
                Shown += (s, e) => { ArrangeNeonStudio3180(); RefreshNeonDocument3180(); RefreshNeonPlayback3180(); };
                FontChanged += (s, e) => { neonFontScale3180 = -1; ArrangeNeonStudio3180(); };
                Disposed += (s, e) => { foreach (var font in neonOwnedFonts3180) font.Dispose(); neonOwnedFonts3180.Clear(); neonOwnedFontTargets3180.Clear(); };
                UpdateNeonPlaylistMetrics3180(); RefreshNeonDocument3180(); RefreshNeonPlayback3180(); ArrangeNeonStudio3180();
                StudioScrollChrome3181.AttachTree(neonShell3180);
                StudioScrollChrome3181.OwnPanel3182(neonNavigation3180);
                StudioScrollChrome3181.OwnPanel3182(neonScore3180);
                StudioScrollChrome3181.OwnPanel3182(neonLibrary3180);
                foreach (TabPage page in tabControl1.TabPages) StudioScrollChrome3181.OwnPanel3182(page);
            }
            finally { ResumeLayout(true); }
        }

        private static Control FindNeonControl3180(Control parent, string name)
        {
            if (parent == null) return null;
            if (parent.Name == name) return parent;
            foreach (Control child in parent.Controls) { var result = FindNeonControl3180(child, name); if (result != null) return result; }
            return null;
        }

        private void InitializeNeonPreviewPresentation3180()
        {
            var layout = FindNeonControl3180(PianoOnlineTabPage, "StudioPreviewLayout312") as TableLayoutPanel;
            var legacyPlayer = FindNeonControl3180(PianoOnlineTabPage, "LocalPreviewPlayerBar") as PreviewPlayerBar315;
            if (layout == null || legacyPlayer == null) throw new InvalidOperationException("Не найден действующий проигрыватель предпросмотра.");
            layout.SuspendLayout();
            try
            {
                // One global player owns play/pause/stop, position and volume.
                // Keep the original controller controls alive while preserving
                // the two preview-specific actions as the same visible objects.
                legacyPlayer.Visible = false; NeonAdopt3180(neonLegacy3180, legacyPlayer);
                var caption = new Label { Name = "NeonPreviewSoundCaption3180", Text = "Звучание", AutoSize = true,
                    TextAlign = ContentAlignment.MiddleLeft };
                StudioTheme.Secondary(caption, true);
                neonPreviewOptions3180 = Row(caption, previewSourceMode, previewWorkspaceButton);
                neonPreviewOptions3180.Name = "NeonPreviewOptions3180";
                neonPreviewOptions3180.Margin = Padding.Empty;
                previewSourceMode.TabIndex = 0; previewWorkspaceButton.TabIndex = 1;
                layout.Controls.Add(neonPreviewOptions3180, 0, 4);
                neonPreviewOptions3180.SizeChanged += (sender, args) => arrangeStudioPreview3180?.Invoke();
            }
            finally { layout.ResumeLayout(true); }
            arrangeStudioPreview3180?.Invoke();
        }

        private void ApplyNeonFonts3180(float scale)
        {
            // Generic theme application intentionally uses Panel for plain panels;
            // the shell's background surfaces and accent labels have explicit R2 roles.
            foreach (var panel in new[] { neonShell3180, neonHeader3180, neonNavigation3180, neonHome3180, neonHero3180, playlistSearchHost3140 })
                if (panel != null && panel.BackColor != StudioTheme.Background) panel.BackColor = StudioTheme.Background;
            if (neonBrandSub3180.ForeColor != StudioTheme.AccentSecondary) neonBrandSub3180.ForeColor = StudioTheme.AccentSecondary;
            if (neonCount3180.ForeColor != StudioTheme.Accent) neonCount3180.ForeColor = StudioTheme.Accent;
            float factor = scale; // DpiScale already includes the user text scale.
            if (Math.Abs(neonFontScale3180 - factor) < .001)
            {
                // Theme.Apply can replace a label's font without changing the
                // form's font or scale. Restore the existing owned instance; idle
                // layout must neither allocate fonts nor raise FontChanged.
                foreach (var binding in neonOwnedFontTargets3180)
                    if (!binding.Key.IsDisposed && !Equals(binding.Key.Font, binding.Value)) binding.Key.Font = binding.Value;
                return;
            }
            neonFontScale3180 = factor;
            var old = neonOwnedFonts3180.ToArray(); neonOwnedFonts3180.Clear(); neonOwnedFontTargets3180.Clear();
            Action<Control, float, bool> font = (control, size, display) =>
            { var value = display ? StudioFonts3180.Display(size * factor) : StudioFonts3180.Regular(size * factor);
                neonOwnedFonts3180.Add(value); neonOwnedFontTargets3180.Add(control, value); control.Font = value; };
            font(neonTitle3180, 28, true); font(studioSectionLabel, 23, true); font(neonBrand3180, 19, true);
            foreach (var label in new[] { neonBrandSub3180, neonEyebrow3180, neonTargetCaption3180, neonMusicGroup3180, neonToolsGroup3180, neonWhere3180, neonHow3180, neonNavigationFooter3180 }) font(label, 10, false);
            foreach (var label in new[] { neonMetadata3180, neonGame3180 }) font(label, 14, false);
            foreach (var label in new[] { neonInstruction3180, neonFooter3180, neonVolumeLabel3180, neonTime3180, neonCount3180, studioSaveStatus3130 }) font(label, 12, false);
            font(neonScoreCaption3180, 16, false); font(neonLibraryTitle3180, 17, false);
            if (studioContinueHeading3180 != null) font(studioContinueHeading3180, 23, true);
            if (studioContinueHint3130 != null) font(studioContinueHint3130, 14, false);
            foreach (var segment in new[] { neonDestination3180, neonMode3180, neonLibraryTabs3180, neonScoreView3180 }) font(segment, 13, false);
            foreach (var value in old) value.Dispose();
        }

        private void ArrangeNeonStudio3180()
        {
            if (neonShell3180 == null || neonTransport3180 == null || neonWhere3180 == null || neonArranging3180 || IsDisposed) return;
            neonArranging3180 = true;
            try
            {
                float scale = StudioDpiScale39; Func<int, int> px = n => Math.Max(0, (int)Math.Round(n * scale));
                ApplyNeonFonts3180(scale);
                bool compact = neonShell3180.Width < px(1500), musicPage = tabControl1.SelectedTab == MainTabPage || tabControl1.SelectedTab == MidiFilesTabPage;
                bool reducedColumns = neonShell3180.Width < px(1320), iconNavigation = neonShell3180.Width < px(900);
                neonShortLayout3180 = neonShell3180.Height < px(700);
                neonLowHeight3180 = neonShell3180.Height < px(600);
                int nav = px(iconNavigation ? 72 : compact ? 216 : 240);
                int pad = px(reducedColumns ? 16 : compact ? 20 : 28), gap = px(reducedColumns ? 16 : 20);
                int header = px(neonLowHeight3180 ? 48 : neonShortLayout3180 ? 64 : 84), footer = px(neonShortLayout3180 ? 28 : 34);
                int width = Math.Max(1, neonShell3180.Width - nav - pad * 2), height = Math.Max(1, neonShell3180.Height);
                // This is the original live update notice and action. Its measured
                // height belongs to the new shell; the retained legacy table must
                // never hide it or consume the space needed by the player.
                if (automaticUpdateNotice3122 != null && automaticUpdateNotice3122.NoticeVisible)
                {
                    automaticUpdateNotice3122.Width = width;
                    automaticUpdateNotice3122.PerformLayout();
                    int noticeHeight = automaticUpdateNotice3122.ContentHeight;
                    automaticUpdateNotice3122.Bounds = new Rectangle(nav + pad, height - noticeHeight, width, noticeHeight);
                    height = Math.Max(1, height - noticeHeight);
                    automaticUpdateNotice3122.BringToFront();
                }
                int listWidth = px(reducedColumns ? 260 : compact ? 304 : 360), center = width - listWidth - gap;
                bool libraryDrawer = center < px(530);
                if (libraryDrawer) center = width;
                int transportWidth = musicPage ? center : width;
                int transportHeight = NeonTransportHeight3180(transportWidth, scale, neonShortLayout3180);
                bool compactHero3181 = neonLowHeight3180 || width < px(940);
                int hero = musicPage ? px(neonLowHeight3180 ? 64 : neonShortLayout3180 ? 84 : 142) : 0;
                int contentTop = header + hero, playerTop = Math.Max(header, height - footer - transportHeight);
                int scoreHeight = Math.Max(px(40), playerTop - px(neonLowHeight3180 ? 12 : 16) - contentTop);
                neonNavigation3180.Bounds = new Rectangle(0, 0, nav, neonShell3180.Height);
                neonHeader3180.Bounds = new Rectangle(nav, 0, Math.Max(1, neonShell3180.Width - nav), header);
                neonEyebrow3180.Visible = !neonShortLayout3180;
                neonEyebrow3180.Bounds = new Rectangle(pad, px(13), Math.Max(px(100), width - px(300)), px(16));
                studioSectionLabel.Margin = Padding.Empty;
                workbenchMenuButton.Bounds = new Rectangle(neonHeader3180.Width - pad - px(154), px(neonLowHeight3180 ? 5 : neonShortLayout3180 ? 12 : 25), px(154), px(neonLowHeight3180 ? 34 : 38));
                int headerRight = workbenchMenuButton.Left - px(12);
                studioOperationCancelButton.Bounds = new Rectangle(headerRight - px(92), workbenchMenuButton.Top, px(92), workbenchMenuButton.Height);
                // Reserve this slot in idle as well: loading/playback captions
                // must not shift the page title, status or library action.
                headerRight = studioOperationCancelButton.Left - px(12);
                neonLibraryToggle3180.Visible = musicPage && libraryDrawer;
                neonLibraryToggle3180.Bounds = new Rectangle(headerRight - px(134), workbenchMenuButton.Top, px(134), workbenchMenuButton.Height);
                neonLibraryToggle3180.Text = neonLibraryOpen3180 ? "Закрыть список" : "Моя музыка";
                if (neonLibraryToggle3180.Visible) headerRight = neonLibraryToggle3180.Left - px(12);
                studioStateLabel.Visible = !neonLibraryToggle3180.Visible && headerRight - pad >= px(420);
                studioStateLabel.Bounds = new Rectangle(headerRight - px(126), workbenchMenuButton.Top + px(2), px(126), px(34));
                if (studioStateLabel.Visible) headerRight = studioStateLabel.Left - px(12);
                studioSectionLabel.Bounds = new Rectangle(pad, px(neonLowHeight3180 ? 3 : neonShortLayout3180 ? 13 : 34), Math.Max(px(80), headerRight - pad), px(37));
                neonBrand3180.Visible = neonBrandSub3180.Visible = neonMusicGroup3180.Visible = neonToolsGroup3180.Visible = !iconNavigation;
                neonNavigationFooter3180.Visible = !iconNavigation && height >= px(738);
                int navigationHeight = px(iconNavigation ? 574 : neonShortLayout3180 ? 580 : 700);
                neonNavigation3180.AutoScroll = height < navigationHeight;
                neonNavigation3180.AutoScrollMinSize = neonNavigation3180.AutoScroll ? new Size(0, navigationHeight) : Size.Empty;
                int navigationWidth = neonNavigation3180.ClientSize.Width, navigationOffset = neonNavigation3180.AutoScrollPosition.Y;
                neonBrand3180.Bounds = new Rectangle(px(66), navigationOffset + px(24), Math.Max(1, navigationWidth - px(78)), px(31));
                neonBrandSub3180.Bounds = new Rectangle(px(67), navigationOffset + px(55), Math.Max(1, navigationWidth - px(79)), px(20));
                neonMusicGroup3180.Bounds = new Rectangle(px(26), navigationOffset + px(neonShortLayout3180 ? 80 : 108), Math.Max(1, navigationWidth - px(40)), px(20));
                neonToolsGroup3180.Bounds = new Rectangle(px(26), navigationOffset + px(neonShortLayout3180 ? 270 : 336), Math.Max(1, navigationWidth - px(40)), px(20));
                int[] indexes = { 0, 6, 4, 3, 8, 7, 1, 5 }, tops = neonShortLayout3180
                    ? new[] { 102, 156, 210, 298, 352, 406, 466, 520 } : new[] { 136, 198, 260, 364, 426, 488, 565, 627 };
                for (int i = 0; i < indexes.Length; i++)
                {
                    studioNavigation[indexes[i]].IconOnly3180 = iconNavigation;
                    studioNavigation[indexes[i]].Bounds = new Rectangle(px(iconNavigation ? 8 : 12), navigationOffset + px(iconNavigation ? 98 + 58 * i : tops[i]), navigationWidth - px(iconNavigation ? 16 : 24), px(neonShortLayout3180 ? 52 : 56));
                }
                neonNavigationFooter3180.Bounds = new Rectangle(px(26), navigationOffset + Math.Max(px(706), height - px(30)), Math.Max(1, navigationWidth - px(42)), px(18));
                tabControl1.Bounds = new Rectangle(nav + pad, contentTop, musicPage ? center : width, scoreHeight);
                MainTabPage.Padding = Padding.Empty;
                neonHero3180.Visible = musicPage;
                neonHero3180.Bounds = new Rectangle(nav + pad, header, width, hero);
                int titleX = px(neonLowHeight3180 ? 54 : neonShortLayout3180 ? 72 : 84);
                MainSongCoverPictureBox.Bounds = new Rectangle(0, px(neonShortLayout3180 ? 4 : 21), px(neonShortLayout3180 ? 58 : 68), px(neonShortLayout3180 ? 58 : 68));
                if (neonLowHeight3180) MainSongCoverPictureBox.Size = new Size(px(44), px(44));
                int titleRight;
                if (compactHero3181)
                {
                    // Preserve the approved score viewport height. Two action rows
                    // fit inside the original hero even at 125% text on a short screen.
                    int gap3181 = px(8), columnWidth = Math.Min(px(320), Math.Max(px(282), width - px(200)));
                    int actionsLeft = width - columnWidth;
                    int firstWidth = px(178), secondWidth = columnWidth - firstWidth - gap3181;
                    int rowHeight = px(neonLowHeight3180 ? 28 : 34), top = px(neonLowHeight3180 ? 1 : neonShortLayout3180 ? 4 : 20);
                    int bottom = top + rowHeight + px(neonLowHeight3180 ? 4 : 6);
                    studioPrepareGameButton3175.Bounds = new Rectangle(actionsLeft, top, firstWidth, rowHeight);
                    compositionSettingsButton311.Bounds = new Rectangle(actionsLeft + firstWidth + gap3181, top, secondWidth, rowHeight);
                    neonOverlay3180.Bounds = new Rectangle(actionsLeft, bottom, firstWidth, rowHeight);
                    selectGameWindowButton.Bounds = new Rectangle(actionsLeft + firstWidth + gap3181, bottom, secondWidth, rowHeight);
                    titleRight = actionsLeft - gap3181;
                }
                else
                {
                    neonOverlay3180.Bounds = new Rectangle(width - px(170), px(neonShortLayout3180 ? 4 : 29), px(170), px(42));
                    compositionSettingsButton311.Bounds = new Rectangle(neonOverlay3180.Left - px(144), neonOverlay3180.Top, px(132), px(42));
                    studioPrepareGameButton3175.Bounds = new Rectangle(compositionSettingsButton311.Left - px(206), neonOverlay3180.Top, px(194), px(42));
                    titleRight = studioPrepareGameButton3175.Left - px(12);
                    selectGameWindowButton.Bounds = new Rectangle(Math.Min(center - px(140), px(392)), px(neonShortLayout3180 ? 56 : 93), px(140), px(neonShortLayout3180 ? 28 : 32));
                }
                compositionSettingsButton311.Visible = studioPrepareGameButton3175.Visible = true;
                neonTitle3180.Bounds = new Rectangle(titleX, px(neonShortLayout3180 ? 0 : 18), Math.Max(1, titleRight - titleX), px(neonShortLayout3180 ? 36 : 43));
                neonMetadata3180.Bounds = new Rectangle(titleX + px(1), px(neonShortLayout3180 ? 37 : 62), Math.Max(1, titleRight - titleX - px(1)), px(24));
                neonTargetCaption3180.Bounds = new Rectangle(titleX, px(neonShortLayout3180 ? 61 : 99), px(91), px(24));
                int gameLeft = titleX + px(95);
                neonGame3180.Bounds = new Rectangle(gameLeft, px(neonShortLayout3180 ? 58 : 95),
                    Math.Max(1, Math.Min(px(205), (compactHero3181 ? titleRight : Math.Min(center, px(392))) - gameLeft - px(4))), px(30));
                neonScore3180.Bounds = new Rectangle(0, 0, Math.Max(1, neonHome3180.ClientSize.Width), Math.Max(1, neonHome3180.ClientSize.Height));
                neonLibrary3180.Visible = musicPage && (!libraryDrawer || neonLibraryOpen3180);
                int shownListWidth = libraryDrawer ? Math.Min(px(330), width) : listWidth;
                neonLibrary3180.Bounds = new Rectangle(nav + pad + width - shownListWidth, contentTop, shownListWidth,
                    libraryDrawer ? scoreHeight : Math.Max(1, height - footer - contentTop));
                neonTransport3180.Bounds = new Rectangle(nav + pad, playerTop, transportWidth, transportHeight);
                neonTransport3180.BringToFront();
                if (neonLibrary3180.Visible) neonLibrary3180.BringToFront();
                neonHeader3180.BringToFront();
                int saveWidth = Math.Min(px(196), width / 3), footerY = height - px(neonShortLayout3180 ? 25 : 27);
                int restoreWidth = CanUndoReceipt3130(playlistUndoReceipt3130) ? px(140) : 0;
                neonRestoreRemoval3181.Bounds = new Rectangle(nav + pad + width - saveWidth - px(8) - restoreWidth, height - footer, restoreWidth, footer);
                neonFooter3180.Bounds = new Rectangle(nav + pad, footerY, Math.Max(1, width - saveWidth - px(16) - restoreWidth), px(22));
                studioSaveStatus3130.Bounds = new Rectangle(nav + pad + width - saveWidth, footerY, saveWidth, px(22));
                ArrangeNeonScore3180(scale);
                ArrangeNeonLibrary3180(scale, shownListWidth, neonShortLayout3180 || libraryDrawer);
                ArrangeNeonTransport3180(scale);
                StudioScrollChrome3181.RefreshPanel3182(neonNavigation3180);
                StudioScrollChrome3181.RefreshPanel3182(neonScore3180);
                StudioScrollChrome3181.RefreshPanel3182(neonLibrary3180);
                foreach (TabPage page in tabControl1.TabPages) StudioScrollChrome3181.RefreshPanel3182(page);
            }
            finally { neonArranging3180 = false; }
        }

        private void ArrangeNeonScore3180(float scale)
        {
            Func<int, int> px = n => Math.Max(0, (int)Math.Round(n * scale));
            int center = neonScore3180.ClientSize.Width, header = px(neonShortLayout3180 ? 52 : 65);
            // In a short viewport the physical monitor remains a real, scrollable
            // control at its readable size; the pinned transport never covers it.
            int manualHeight = neonManualVisible3180 ? manualStudioPanel31710.GetPreferredSize(new Size(Math.Max(1, center - px(32)), 0)).Height : 0;
            int minimumBody = neonManualVisible3180 ? manualHeight : px(90);
            int contentHeight = Math.Max(neonScore3180.ClientSize.Height, header + minimumBody + px(16));
            neonScore3180.AutoScroll = true;
            neonScore3180.AutoScrollMinSize = new Size(0, contentHeight);
            center = Math.Max(1, neonScore3180.ClientSize.Width);
            Point scroll = neonScore3180.AutoScrollPosition;
            neonScoreCaption3180.Bounds = new Rectangle(px(20), scroll.Y + px(neonShortLayout3180 ? 6 : 12), px(112), px(36));
            neonScoreView3180.Bounds = new Rectangle(px(136), neonScoreCaption3180.Top, Math.Max(px(100), Math.Min(px(192), center - px(320))), px(36));
            musicWorkspaceButton.Bounds = new Rectangle(center - px(164), neonScoreCaption3180.Top, px(108), px(36));
            neonPartActions3180.Bounds = new Rectangle(center - px(48), neonScoreCaption3180.Top, px(34), px(36));
            neonScoreCaption3180.Visible = center >= px(480);
            if (!neonScoreCaption3180.Visible) { neonScoreView3180.Left = px(12); neonScoreView3180.Width = Math.Max(px(110), center - px(190)); }
            int bodyHeight = Math.Max(1, contentHeight - header - px(16));
            int rollHeight = neonManualVisible3180 ? bodyHeight - manualHeight - px(12) : bodyHeight;
            bool guide = studioGuideExpanded39;
            manualStudioPanel31710.Visible = neonManualVisible3180 && !guide;
            manualStudioPanel31710.Bounds = new Rectangle(px(16), scroll.Y + header + bodyHeight - manualHeight, Math.Max(1, center - px(32)), manualHeight);
            neonScoreHost3180.Visible = !guide && (!neonManualVisible3180 || rollHeight >= px(64));
            neonScoreHost3180.Bounds = new Rectangle(px(16), scroll.Y + header, Math.Max(1, center - px(32)), Math.Max(1, rollHeight));
            studioGuidePresentationHost3130.Bounds = new Rectangle(px(16), scroll.Y + header, Math.Max(1, center - px(32)), bodyHeight);
            studioGuidePresentationHost3130.Visible = guide;
            if (guide)
            {
                studioGuideSaveStatus3130.Height = studioGuideSaveStatus3130.Font.Height + px(8);
                studioGuidePresentationHost3130.BringToFront(); UpdateStudioGuideWrap39();
            }
        }

        private void ArrangeNeonLibrary3180(float scale, int width, bool shortLayout)
        {
            Func<int, int> px = n => Math.Max(0, (int)Math.Round(n * scale));
            int listTop = px(shortLayout ? 168 : 211);
            int contentHeight = Math.Max(neonLibrary3180.Height, listTop + px(106));
            neonLibrary3180.AutoScroll = contentHeight > neonLibrary3180.Height;
            neonLibrary3180.AutoScrollMinSize = neonLibrary3180.AutoScroll ? new Size(0, contentHeight) : Size.Empty;
            width = Math.Max(1, neonLibrary3180.ClientSize.Width);
            int offset = neonLibrary3180.AutoScrollPosition.Y;
            neonLibraryTitle3180.Bounds = new Rectangle(px(19), offset + px(shortLayout ? 7 : 14), width - px(80), px(33));
            neonCount3180.Bounds = new Rectangle(width - px(60), offset + px(shortLayout ? 9 : 18), px(44), px(28));
            neonAdd3180.Bounds = new Rectangle(px(18), offset + px(shortLayout ? 44 : 59), width - px(77), px(shortLayout ? 32 : 38));
            neonCollection3180.Bounds = new Rectangle(width - px(49), neonAdd3180.Top, px(33), neonAdd3180.Height);
            neonLibraryTabs3180.Bounds = new Rectangle(px(15), offset + px(shortLayout ? 84 : 110), width - px(30), px(shortLayout ? 32 : 36));
            playlistSearchHost3140.Bounds = new Rectangle(px(16), offset + px(shortLayout ? 124 : 158), width - px(32), px(shortLayout ? 34 : 38));
            playlistSearch.Bounds = new Rectangle(px(12), px(shortLayout ? 5 : 8), Math.Max(px(20), playlistSearchHost3140.Width - px(45)), px(24));
            playlistSearchReset3140.Bounds = new Rectangle(playlistSearchHost3140.Width - px(29), px(shortLayout ? 4 : 6), px(23), px(24));
            neonListHost3180.Bounds = new Rectangle(px(8), offset + listTop, width - px(16), Math.Max(1, contentHeight - listTop - px(10)));
            if (neonQueueScroll3182 != null) neonQueueScroll3182.Bounds = neonListHost3180.Bounds;
        }

        private void RefreshNeonDocument3180()
        {
            if (neonTitle3180 == null || IsDisposed) return;
            bool catalog = tabControl1.SelectedTab == MidiFilesTabPage;
            string title = catalog ? "Каталог MIDI" : Autoplayer.HasPlayableSong ? lastLoadedSongTitle ?? MainSongMetaLabel.Text : "Ваша музыка начинается здесь";
            neonTitle3180.Text = title; toolTip1.SetToolTip(neonTitle3180, title);
            var entry = CurrentPlaylistAssociation39();
            string duration = PreparedNeonDocumentDuration3180 > 0 ? FormatPreviewTime(PreparedNeonDocumentDuration3180)
                : entry != null && entry.HasMetadata ? DurationText(entry) : "";
            string tempoSummary = (OutputStatusLabel.Text ?? "").Replace("\r", "").Replace("\n", " · ");
            neonMetadata3180.Text = catalog ? "Найдите мелодию. Послушайте. Откройте в студии." : !Autoplayer.HasPlayableSong ? "Добавьте MIDI или композицию из каталога" :
                (duration.Length > 0 ? duration + "   ·   " : "")
                + (editorPreparationPending ? "Подготовка…" : editorHasError ? "Проверьте ноты" : tempoSummary);
            neonMetadata3180.AccessibleDescription = OutputStatusLabel.AccessibleDescription;
            toolTip1.SetToolTip(neonMetadata3180, catalog ? neonMetadata3180.Text : studioOutputDetails ?? tempoSummary);
            neonGame3180.Text = IsSelectedKeyboardTargetValid() ? keyboardTargetLabel.Text : "Выберите окно игры";
            toolTip1.SetToolTip(neonGame3180, keyboardTargetLabel.Text);
            if (neonLibraryTabs3180.SelectedIndex != 2) neonCount3180.Text = playlistVisibleCount.ToString();
            neonScoreView3180.SelectItem(Autoplayer.IsTimedSong && studioLayoutPreference.MusicalOverview ? 0 : 1, false);
            neonAdd3180.Enabled = playlistAddButton.Enabled;
            neonLibraryTabs3180.Enabled = playlistWorkspace != null && !isClosing && !importBusy;
            neonLibraryTabs3180.SelectItem(neonLibraryTabs3180.SelectedIndex == 2 ? 2 : (playlistWorkspace?.Snapshot.SmartFilter == "favourite" ? 1 : 0), false);
            RefreshNeonFooter3180();
        }

        private void RefreshNeonFooter3180()
        {
            if (neonFooter3180 == null) return;
            bool error = editorHasError && !string.IsNullOrWhiteSpace(ErrorLabel.Text);
            bool canRestore = CanUndoReceipt3130(playlistUndoReceipt3130);
            string message = error ? ErrorLabel.Text : canRestore
                ? (playlistUndoReceipt3130.IsLibrary ? "Удалено композиций: " : "Убрано из подборки: ") + playlistUndoReceipt3130.Count
                : PlaylistStatusLabel.Text;
            if (neonFooter3180.Text != message)
            { neonFooter3180.Text = message; toolTip1.SetToolTip(neonFooter3180, message); }
            neonFooter3180.ForeColor = error || PlaylistStatusLabel.ForeColor == StudioTheme.Error ? StudioTheme.Error : StudioTheme.Muted;
            if (neonRestoreRemoval3181 != null)
            {
                bool changed = neonRestoreRemoval3181.Visible != canRestore;
                neonRestoreRemoval3181.Visible = canRestore;
                neonRestoreRemoval3181.Enabled = canRestore && !IsDocumentBusy() && !playlistQueryPending311 && !isClosing;
                if (changed) ArrangeNeonStudio3180();
            }
        }

        private void SaveNeonPreference3180()
        {
            try
            {
                Directory.CreateDirectory(WorkbenchFolder);
                string path = NeonPreferencePath3180, temporary = path + ".new";
                File.WriteAllText(temporary, new JavaScriptSerializer().Serialize(neonPreference3180));
                if (File.Exists(path)) File.Replace(temporary, path, null); else File.Move(temporary, path);
            }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException)
            { if (!isClosing) SetPlaylistStatus("Не удалось сохранить вид интерфейса: " + error.Message, true); }
        }

        private void AddNeonTools3180(ContextMenuStrip menu)
        {
            var motion = new ToolStripMenuItem("Уменьшить анимацию") { CheckOnClick = true };
            menu.Items.Add(new ToolStripSeparator()); menu.Items.Add(motion);
            menu.Items.Add("Ноты и паузы", null, (s, e) => tabControl1.SelectedIndex = 2);
            menu.Items.Add("Источники нот", null, (s, e) => tabControl1.SelectedIndex = 5);
            menu.Opening += (s, e) => motion.Checked = neonPreference3180.ReducedMotion;
            motion.CheckedChanged += (s, e) => NeonReducedMotion3180 = motion.Checked;
        }
    }
}
