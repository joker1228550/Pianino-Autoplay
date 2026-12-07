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
        private Panel neonShell3180, neonHeader3180, neonNavigation3180, neonHome3180, neonLegacy3180;
        private StudioNeonSurface3180 neonScore3180, neonLibrary3180, neonTransport3180;
        private Control neonScoreHost3180, neonListHost3180;
        private StudioSegment3180 neonDestination3180, neonMode3180, neonLibraryTabs3180, neonScoreView3180;
        private StudioButton neonStart3180, neonPause3180, neonStop3180, neonPrevious3180, neonNext3180;
        private StudioButton neonOverlay3180, neonPartActions3180, neonAdd3180, neonCollection3180;
        private StudioNeonNowPlaying3180 neonNowPlaying3180;
        private StudioSeekBar315 neonSeek3180, neonVolume3180;
        private Label neonEyebrow3180, neonTitle3180, neonMetadata3180, neonTargetCaption3180, neonGame3180,
            neonLibraryTitle3180, neonCount3180, neonScoreCaption3180, neonWhere3180, neonHow3180,
            neonInstruction3180, neonTime3180, neonVolumeLabel3180, neonFooter3180, neonBrand3180, neonBrandSub3180;
        private Label neonMusicGroup3180, neonToolsGroup3180, neonNavigationFooter3180;
        private bool neonArranging3180, neonStartPending3180, neonUpdatingSelection3180, neonManualVisible3180;
        private NeonUiPreference3180 neonPreference3180 = new NeonUiPreference3180();
        private readonly List<Font> neonOwnedFonts3180 = new List<Font>();
        private float neonFontScale3180 = -1;
        private string NeonPreferencePath3180 { get { return Path.Combine(WorkbenchFolder, "neon-ui3180.json"); } }
        internal bool NeonShellReady3180 { get { return neonShell3180 != null; } }
        internal bool NeonReducedMotion3180
        {
            get { return neonPreference3180.ReducedMotion; }
            set { if (neonPreference3180.ReducedMotion == value) return; neonPreference3180.ReducedMotion = value; SaveNeonPreference3180(); RefreshNeonPlayback3180(); }
        }

        private Label NeonLabel3180(string name, string text, bool muted = false)
        { return new Label { Name = name, Text = text, AutoSize = false, AutoEllipsis = true, BackColor = Color.Transparent,
            ForeColor = muted ? StudioTheme.Muted : StudioTheme.Text, TextAlign = ContentAlignment.MiddleLeft, Margin = Padding.Empty }; }
        private StudioButton NeonButton3180(string name, string text, StudioIcon3150 glyph = StudioIcon3150.None)
        { return new StudioButton { Name = name, Text = text, Glyph3150 = glyph, AccessibleName = text,
            AutoSize = false, Margin = Padding.Empty, Padding = new Padding(8, 0, 8, 0), Font = StudioTheme.ButtonFont }; }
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
                neonScore3180 = new StudioNeonSurface3180 { Name = "NeonScore3180" };
                neonLibrary3180 = new StudioNeonSurface3180 { Name = "NeonLibrary3180" };
                neonTransport3180 = new StudioNeonSurface3180 { Name = "NeonGlobalTransport3180" };
                Controls.Add(neonShell3180); neonShell3180.BringToFront();
                NeonAdopt3180(neonShell3180, tabControl1);
                neonShell3180.Controls.AddRange(new Control[] { neonNavigation3180, neonHeader3180, neonTransport3180 });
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
                neonHome3180.Controls.AddRange(new Control[] { neonScore3180, neonLibrary3180 });
                neonScoreHost3180 = FindNeonControl3180(studioHomeGrid, "StudioScoreHost");
                if (neonScoreHost3180 == null) throw new InvalidOperationException("Не найдено действующее представление партитуры.");
                NeonAdopt3180(neonScore3180, neonScoreHost3180);
                NeonAdopt3180(neonScore3180, manualStudioPanel31710); manualStudioPanel31710.Visible = false;
                neonListHost3180 = PlaylistSongsListBox.Parent;
                NeonAdopt3180(neonLibrary3180, neonListHost3180);

                neonBrand3180 = NeonLabel3180("NeonBrand3180", "PIANINO");
                neonBrandSub3180 = NeonLabel3180("NeonBrandSubtitle3180", "S T U D I O"); neonBrandSub3180.ForeColor = StudioTheme.AccentSecondary;
                neonMusicGroup3180 = NeonLabel3180("NeonMusicGroup3180", "МУЗЫКА", true);
                neonToolsGroup3180 = NeonLabel3180("NeonToolsGroup3180", "ИНСТРУМЕНТЫ", true);
                neonNavigationFooter3180 = NeonLabel3180("NeonNavigationFooter3180", "PIANINO  /  STUDIO", true);
                neonNavigation3180.Controls.AddRange(new Control[] { neonBrand3180, neonBrandSub3180, neonMusicGroup3180, neonToolsGroup3180, neonNavigationFooter3180 });
                neonNavigation3180.Paint += (sender, args) =>
                {
                    float scale = StudioDpiScale39; var bounds = new RectangleF(23 * scale, 30 * scale, 34 * scale, 36 * scale);
                    args.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
                    StudioNeonVisuals3180.Gradient(args.Graphics, bounds, Color.FromArgb(18, 40, 56), Color.FromArgb(18, 40, 56), 9 * scale);
                    StudioNeonVisuals3180.Outline(args.Graphics, bounds, 9 * scale, StudioTheme.Accent, StudioTheme.AccentSecondary, false, scale);
                    StudioIcons3150.Draw(args.Graphics, new Rectangle((int)(29 * scale), (int)(37 * scale), (int)(22 * scale), (int)(22 * scale)), StudioIcon3150.Piano, StudioTheme.Accent);
                };
                foreach (int i in new[] { 0, 6, 4, 3, 8, 7, 1, 5 }) NeonAdopt3180(neonNavigation3180, studioNavigation[i]);
                studioNavigation[5].Text = "Помощь"; studioNavigation[7].Text = "Предосмотр";
                NeonAdopt3180(neonHeader3180, studioSectionLabel); NeonAdopt3180(neonHeader3180, studioStateLabel);
                NeonAdopt3180(neonHeader3180, workbenchMenuButton);
                neonEyebrow3180 = NeonLabel3180("NeonEyebrow3180", "ВАШЕ МУЗЫКАЛЬНОЕ ПРОСТРАНСТВО", true); neonHeader3180.Controls.Add(neonEyebrow3180);
                neonTitle3180 = NeonLabel3180("NeonSongTitle3180", MainSongMetaLabel.Text);
                neonTitle3180.ContextMenuStrip = studioMetadataMenu;
                neonMetadata3180 = NeonLabel3180("NeonSongMetadata3180", "Добавьте первую композицию", true);
                neonTargetCaption3180 = NeonLabel3180("NeonTargetCaption3180", "ОКНО ИГРЫ", true);
                neonGame3180 = NeonLabel3180("NeonGameTarget3180", "Выберите окно игры");
                neonOverlay3180 = NeonButton3180("NeonOverlay3180", "Оверлей нот", StudioIcon3150.Window);
                neonOverlay3180.Click += (s, e) => ShowManualOverlaySettings31710();
                toolTip1.SetToolTip(neonOverlay3180, "Показать оверлей без композиции и настроить положение, размер и прозрачность.");
                neonHome3180.Controls.AddRange(new Control[] { neonTitle3180, neonMetadata3180, neonTargetCaption3180, neonGame3180, neonOverlay3180 });
                NeonAdopt3180(neonHome3180, MainSongCoverPictureBox); MainSongCoverPictureBox.SizeMode = PictureBoxSizeMode.Zoom;
                MainSongCoverPictureBox.Paint += (sender, args) =>
                {
                    if (MainSongCoverPictureBox.Image != null || MainSongCoverPictureBox.Width < 30) return;
                    var g = args.Graphics; float scale = StudioDpiScale39; g.Clear(StudioTheme.Background); g.SmoothingMode = SmoothingMode.AntiAlias;
                    var bounds = new RectangleF(1, 1, MainSongCoverPictureBox.Width - 2, MainSongCoverPictureBox.Height - 2);
                    StudioNeonVisuals3180.Gradient(g, bounds, Color.FromArgb(25, 62, 78), Color.FromArgb(47, 28, 83), 16 * scale, 45);
                    StudioNeonVisuals3180.Outline(g, bounds, 16 * scale, Color.FromArgb(120, StudioTheme.AccentSecondary), Color.FromArgb(120, StudioTheme.AccentSecondary), false, scale);
                    using (var pen = new Pen(Color.FromArgb(60, StudioTheme.Accent), 5 * scale)) g.DrawEllipse(pen, 14 * scale, 14 * scale, MainSongCoverPictureBox.Width - 28 * scale, MainSongCoverPictureBox.Height - 28 * scale);
                    using (var pen = new Pen(StudioTheme.Accent, 1.4f * scale)) g.DrawEllipse(pen, 15 * scale, 15 * scale, MainSongCoverPictureBox.Width - 30 * scale, MainSongCoverPictureBox.Height - 30 * scale);
                    StudioNeonVisuals3180.Activity(g, new RectangleF(23 * scale, 21 * scale, 25 * scale, 25 * scale), StudioNavigationActivity3180.Playing, .15);
                };
                NeonAdopt3180(neonHome3180, selectGameWindowButton); selectGameWindowButton.Text = "Выбрать окно";
                NeonAdopt3180(neonHome3180, compositionSettingsButton311); compositionSettingsButton311.Text = "Параметры"; compositionSettingsButton311.Visible = true;
                neonScoreCaption3180 = NeonLabel3180("NeonScoreCaption3180", "Партитура");
                neonScoreView3180 = new StudioSegment3180("Ноты", "Клавиши") { Name = "NeonScoreView3180", AccessibleName = "Вид партитуры" };
                neonScoreView3180.SelectItem(studioLayoutPreference.MusicalOverview ? 0 : 1, false);
                neonScoreView3180.SelectionChanged += async (s, e) =>
                { await SelectStudioNotationViewAsync(neonScoreView3180.SelectedIndex == 0); };
                neonPartActions3180 = NeonButton3180("NeonPartActions3180", "", StudioIcon3150.More); neonPartActions3180.AccessibleName = "Действия с партией";
                neonScore3180.Controls.AddRange(new Control[] { neonScoreCaption3180, neonScoreView3180, neonPartActions3180 });
                NeonAdopt3180(neonScore3180, musicWorkspaceButton); musicWorkspaceButton.Text = "Дорожки";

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
                neonFooter3180 = NeonLabel3180("NeonFooter3180", "", true); neonShell3180.Controls.Add(neonFooter3180);
                MainSongMetaLabel.TextChanged += (s, e) => RefreshNeonDocument3180();
                OutputStatusLabel.TextChanged += (s, e) => RefreshNeonDocument3180();
                keyboardTargetLabel.TextChanged += (s, e) => RefreshNeonDocument3180();
                PlaylistStatusLabel.TextChanged += (s, e) => RefreshNeonFooter3180();
                ErrorLabel.TextChanged += (s, e) => RefreshNeonFooter3180();
                ErrorLabel.VisibleChanged += (s, e) => RefreshNeonFooter3180();
                PlaylistSongsListBox.FontChanged += (s, e) => UpdateNeonPlaylistMetrics3180();
                studioStateTimer.Tick += (s, e) => { if (!isClosing && Visible && WindowState != FormWindowState.Minimized) { RefreshNeonDocument3180(); RefreshNeonPlayback3180(); RefreshNeonQueue3180(); } };
                tabControl1.SelectedIndexChanged += (s, e) => { ArrangeNeonStudio3180(); RefreshNeonPlayback3180(); };
                neonShell3180.SizeChanged += (s, e) => ArrangeNeonStudio3180();
                Shown += (s, e) => { ArrangeNeonStudio3180(); RefreshNeonDocument3180(); RefreshNeonPlayback3180(); };
                FontChanged += (s, e) => { neonFontScale3180 = -1; ArrangeNeonStudio3180(); };
                Disposed += (s, e) => { foreach (var font in neonOwnedFonts3180) font.Dispose(); neonOwnedFonts3180.Clear(); };
                UpdateNeonPlaylistMetrics3180(); RefreshNeonDocument3180(); RefreshNeonPlayback3180(); ArrangeNeonStudio3180();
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

        private void ApplyNeonFonts3180(float scale)
        {
            float factor = scale; // DpiScale already includes the user text scale.
            if (Math.Abs(neonFontScale3180 - factor) < .001) return;
            neonFontScale3180 = factor;
            var old = neonOwnedFonts3180.ToArray(); neonOwnedFonts3180.Clear();
            Action<Control, float, bool> font = (control, size, display) =>
            { var value = display ? StudioFonts3180.Display(size * factor) : StudioFonts3180.Regular(size * factor); neonOwnedFonts3180.Add(value); control.Font = value; };
            font(neonTitle3180, 28, true); font(studioSectionLabel, 23, true); font(neonBrand3180, 19, true);
            foreach (var label in new[] { neonBrandSub3180, neonEyebrow3180, neonTargetCaption3180, neonMusicGroup3180, neonToolsGroup3180, neonWhere3180, neonHow3180, neonNavigationFooter3180 }) font(label, 10, false);
            foreach (var label in new[] { neonMetadata3180, neonGame3180 }) font(label, 14, false);
            foreach (var label in new[] { neonInstruction3180, neonFooter3180, neonVolumeLabel3180, neonTime3180, neonCount3180 }) font(label, 12, false);
            font(neonScoreCaption3180, 16, false); font(neonLibraryTitle3180, 17, false);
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
                bool compact = neonShell3180.Width < px(1500), main = tabControl1.SelectedTab == MainTabPage;
                int nav = px(compact ? 212 : 240), pad = px(compact ? 20 : 28), gap = px(20), header = px(84), footer = px(34);
                int width = Math.Max(px(540), neonShell3180.Width - nav - pad * 2), height = Math.Max(px(500), neonShell3180.Height);
                int listWidth = px(compact ? 304 : 360), center = width - listWidth - gap;
                bool veryNarrow = center < px(530);
                if (veryNarrow) { listWidth = Math.Max(px(250), Math.Min(listWidth, width / 3)); center = width - listWidth - gap; }
                int transportWidth = main ? center : width;
                bool narrowTransport = transportWidth < px(740);
                int transportHeight = px(narrowTransport ? 274 : 220);
                if (transportWidth < px(530)) transportHeight = px(320);
                neonNavigation3180.Bounds = new Rectangle(0, 0, nav, height);
                neonHeader3180.Bounds = new Rectangle(nav, 0, neonShell3180.Width - nav, header);
                neonEyebrow3180.Bounds = new Rectangle(pad, px(13), Math.Max(px(150), width - px(300)), px(16));
                studioSectionLabel.Bounds = new Rectangle(pad, px(34), Math.Max(px(180), width - px(310)), px(37)); studioSectionLabel.Margin = Padding.Empty;
                workbenchMenuButton.Bounds = new Rectangle(neonHeader3180.Width - pad - px(154), px(25), px(154), px(38));
                studioStateLabel.Bounds = new Rectangle(workbenchMenuButton.Left - px(138), px(27), px(126), px(34));
                neonBrand3180.Bounds = new Rectangle(px(66), px(24), nav - px(78), px(31));
                neonBrandSub3180.Bounds = new Rectangle(px(67), px(55), nav - px(79), px(20));
                neonMusicGroup3180.Bounds = new Rectangle(px(26), px(108), nav - px(40), px(20));
                neonToolsGroup3180.Bounds = new Rectangle(px(26), px(336), nav - px(40), px(20));
                int[] indexes = { 0, 6, 4, 3, 8, 7, 1, 5 }, tops = { 136, 198, 260, 364, 426, 488, 565, 627 };
                for (int i = 0; i < indexes.Length; i++) studioNavigation[indexes[i]].Bounds = new Rectangle(px(12), px(tops[i]), nav - px(24), px(56));
                neonNavigationFooter3180.Bounds = new Rectangle(px(26), Math.Max(px(706), height - px(30)), nav - px(42), px(18));
                neonNavigation3180.AutoScrollMinSize = new Size(0, px(730));
                tabControl1.Bounds = new Rectangle(nav + pad, header, width, Math.Max(px(180), height - header - footer - (main ? 0 : transportHeight + px(16))));
                MainTabPage.Padding = Padding.Empty;
                int homeWidth = neonHome3180.ClientSize.Width, homeHeight = neonHome3180.ClientSize.Height;
                int hero = px(142), bottom = Math.Max(px(240), homeHeight), scoreHeight = Math.Max(px(110), bottom - hero - transportHeight - px(16));
                center = homeWidth - listWidth - gap;
                MainSongCoverPictureBox.Bounds = new Rectangle(0, px(21), px(68), px(68));
                neonTitle3180.Bounds = new Rectangle(px(84), px(18), Math.Max(px(100), homeWidth - px(414)), px(43));
                neonMetadata3180.Bounds = new Rectangle(px(85), px(62), Math.Max(px(100), homeWidth - px(414)), px(24));
                neonOverlay3180.Bounds = new Rectangle(homeWidth - px(170), px(29), px(170), px(42));
                compositionSettingsButton311.Bounds = new Rectangle(homeWidth - px(314), px(29), px(132), px(42));
                compositionSettingsButton311.Visible = true;
                neonTargetCaption3180.Bounds = new Rectangle(px(84), px(99), px(91), px(24));
                neonGame3180.Bounds = new Rectangle(px(179), px(95), Math.Max(px(80), Math.Min(px(205), center - px(304))), px(30));
                selectGameWindowButton.Bounds = new Rectangle(Math.Min(center - px(140), px(392)), px(93), px(140), px(32));
                neonScore3180.Bounds = new Rectangle(0, hero, center, scoreHeight);
                neonLibrary3180.Bounds = new Rectangle(center + gap, hero, listWidth, Math.Max(px(200), bottom - hero));
                neonTransport3180.Bounds = new Rectangle(nav + pad, height - footer - transportHeight,
                    main ? center : width, transportHeight);
                neonTransport3180.BringToFront();
                neonFooter3180.Bounds = new Rectangle(nav + pad, height - px(27), width, px(22));
                neonScoreCaption3180.Bounds = new Rectangle(px(20), px(12), px(112), px(36));
                neonScoreView3180.Bounds = new Rectangle(px(136), px(12), Math.Max(px(100), Math.Min(px(192), center - px(320))), px(36));
                musicWorkspaceButton.Bounds = new Rectangle(center - px(164), px(12), px(108), px(36));
                neonPartActions3180.Bounds = new Rectangle(center - px(48), px(12), px(34), px(36));
                if (center < px(480)) { neonScoreCaption3180.Visible = false; neonScoreView3180.Left = px(12); neonScoreView3180.Width = Math.Max(px(110), center - px(190)); }
                else neonScoreCaption3180.Visible = true;
                int scoreBodyHeight = Math.Max(px(45), scoreHeight - px(80));
                int manualHeight = neonManualVisible3180 ? Math.Min(scoreBodyHeight, manualStudioPanel31710.GetPreferredSize(new Size(Math.Max(1, center - px(32)), 0)).Height) : 0;
                manualStudioPanel31710.Visible = neonManualVisible3180;
                manualStudioPanel31710.Bounds = new Rectangle(px(16), px(65) + scoreBodyHeight - manualHeight, Math.Max(1, center - px(32)), manualHeight);
                int rollHeight = neonManualVisible3180 ? scoreBodyHeight - manualHeight - px(12) : scoreBodyHeight;
                neonScoreHost3180.Visible = !neonManualVisible3180 || rollHeight >= px(64);
                neonScoreHost3180.Bounds = new Rectangle(px(16), px(65), Math.Max(1, center - px(32)), Math.Max(1, rollHeight));
                neonLibraryTitle3180.Bounds = new Rectangle(px(19), px(14), listWidth - px(80), px(33));
                neonCount3180.Bounds = new Rectangle(listWidth - px(60), px(18), px(44), px(28));
                neonAdd3180.Bounds = new Rectangle(px(18), px(59), listWidth - px(77), px(38));
                neonCollection3180.Bounds = new Rectangle(listWidth - px(49), px(59), px(33), px(38));
                neonLibraryTabs3180.Bounds = new Rectangle(px(15), px(110), listWidth - px(30), px(36));
                playlistSearchHost3140.Bounds = new Rectangle(px(16), px(158), listWidth - px(32), px(38));
                playlistSearch.Bounds = new Rectangle(px(12), px(8), Math.Max(px(20), playlistSearchHost3140.Width - px(45)), px(24));
                playlistSearchReset3140.Bounds = new Rectangle(playlistSearchHost3140.Width - px(29), px(6), px(23), px(24));
                neonListHost3180.Bounds = new Rectangle(px(8), px(211), listWidth - px(16), Math.Max(px(30), neonLibrary3180.Height - px(221)));
                if (neonQueueList3180 != null) neonQueueList3180.Bounds = neonListHost3180.Bounds;
                ArrangeNeonTransport3180(scale);
            }
            finally { neonArranging3180 = false; }
        }

        private void RefreshNeonDocument3180()
        {
            if (neonTitle3180 == null || IsDisposed) return;
            string title = Autoplayer.HasPlayableSong ? lastLoadedSongTitle ?? MainSongMetaLabel.Text : "Ваша музыка начинается здесь";
            neonTitle3180.Text = title; toolTip1.SetToolTip(neonTitle3180, title);
            var entry = CurrentPlaylistAssociation39();
            string duration = entry != null && entry.HasMetadata ? DurationText(entry) : "";
            neonMetadata3180.Text = !Autoplayer.HasPlayableSong ? "Добавьте первую композицию" :
                (Autoplayer.IsTimedSong ? "MIDI" : "Ноты") + (duration.Length > 0 ? "   ·   " + duration : "")
                + "   ·   " + (editorPreparationPending ? "Подготовка…" : editorHasError ? "Проверьте ноты" : "Готова к игре");
            neonGame3180.Text = IsSelectedKeyboardTargetValid() ? keyboardTargetLabel.Text : "Выберите окно игры";
            toolTip1.SetToolTip(neonGame3180, keyboardTargetLabel.Text);
            neonCount3180.Text = playlistVisibleCount.ToString();
            neonScoreView3180.SelectItem(studioLayoutPreference.MusicalOverview ? 0 : 1, false);
            neonLibraryTabs3180.SelectItem(neonLibraryTabs3180.SelectedIndex == 2 ? 2 : (playlistWorkspace?.Snapshot.SmartFilter == "favourite" ? 1 : 0), false);
            RefreshNeonFooter3180();
        }

        private void RefreshNeonFooter3180()
        {
            if (neonFooter3180 == null) return;
            bool error = editorHasError && !string.IsNullOrWhiteSpace(ErrorLabel.Text);
            neonFooter3180.Text = error ? ErrorLabel.Text : PlaylistStatusLabel.Text;
            neonFooter3180.ForeColor = error || PlaylistStatusLabel.ForeColor == StudioTheme.Error ? StudioTheme.Error : StudioTheme.Muted;
            toolTip1.SetToolTip(neonFooter3180, neonFooter3180.Text);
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
