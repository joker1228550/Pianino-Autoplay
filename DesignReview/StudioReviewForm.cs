using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Linq;
using System.Windows.Forms;

namespace Pianino.DesignReview
{
    // Native approval prototype only: no media engine, game input, profile or update endpoint.
    public sealed class StudioReviewForm : Form
    {
        private readonly Panel navigation = new Panel();
        private readonly Panel header = new Panel();
        private readonly SurfacePanel score = new SurfacePanel();
        private readonly SurfacePanel library = new SurfacePanel();
        private readonly SurfacePanel transport = new SurfacePanel();
        private readonly Label title = DesignTheme.Label("Interstellar", 28);
        private readonly Label detail = DesignTheme.Label("MIDI   ·   4:21   ·   Готова к игре", 14, true);
        private readonly Label section = DesignTheme.Label("Студия", 23);
        private readonly Label sectionEyebrow = DesignTheme.Label("ВАШЕ МУЗЫКАЛЬНОЕ ПРОСТРАНСТВО", 10, true);
        private readonly Label readyStatus = DesignTheme.Label("Готово", 13, true);
        private readonly Label scoreLabel = DesignTheme.Label("Партитура", 16);
        private readonly Label targetLabel = DesignTheme.Label("ОКНО ИГРЫ", 10, true);
        private readonly Label gameTarget = DesignTheme.Label("Majestic — пианино", 14);
        private readonly Label instruction = DesignTheme.Label("Играйте подсвеченные ноты. Композиция подождёт вас.", 13, true);
        private readonly Label locationLabel = DesignTheme.Label("ГДЕ ИГРАТЬ", 10, true);
        private readonly Label methodLabel = DesignTheme.Label("КАК ИГРАТЬ", 10, true);
        private readonly Label volumeLabel = DesignTheme.Label("Громкость  70%", 12, true);
        private readonly Label timer = DesignTheme.Label("0:00 / 4:21", 12, true);
        private readonly Button selectTarget = DesignTheme.Button("Выбрать окно", 140);
        private readonly Button overlayButton = DesignTheme.Button("Оверлей нот", 170);
        private readonly Button parameters = DesignTheme.Button("Параметры", 132);
        private readonly Button start = DesignTheme.Button("Начать · F2", 148, true);
        private readonly Button previous = DesignTheme.Button("‹", 36);
        private readonly Button next = DesignTheme.Button("›", 36);
        private readonly Button pause = DesignTheme.Button("Пауза · F3", 152);
        private readonly Button stop = DesignTheme.Button("Стоп · F4", 112);
        private readonly Button tracks = DesignTheme.Button("Дорожки", 108);
        private readonly Button notationMenu = DesignTheme.Button("···", 40);
        private readonly Button toolsButton = DesignTheme.Button("Инструменты", 154);
        private readonly SegmentControl place = new SegmentControl("В игре", "На компьютере");
        private readonly SegmentControl method = new SegmentControl("Автоматически", "Самостоятельно");
        private readonly SegmentControl scoreView = new SegmentControl("Ноты", "Клавиши");
        private readonly ReviewSlider volume = new ReviewSlider(0, 100, 70);
        private readonly ReviewSeekBar seek = new ReviewSeekBar();
        private readonly PianoRollCanvas piano = new PianoRollCanvas();
        private readonly CatalogBrowserControl catalog = new CatalogBrowserControl();
        private readonly SongListControl songs = new SongListControl();
        private readonly TextBox search = new TextBox();
        private readonly Panel searchBox = new Panel();
        private readonly SegmentControl libraryTabs = new SegmentControl("Все", "Избранное", "Очередь");
        private readonly Button add = DesignTheme.Button("Добавить музыку", 160);
        private readonly Button collectionMenu = DesignTheme.Button("···", 38);
        private readonly Label collectionTitle = DesignTheme.Label("Моя музыка", 17);
        private readonly Label count = DesignTheme.Label("128", 13, true);
        private readonly Label footer = DesignTheme.Label("Выберите композицию, затем нажмите «Начать».", 12, true);
        private readonly Label emptyTitle = DesignTheme.Label("Добавьте первую композицию", 24);
        private readonly Label emptyHelp = DesignTheme.Label("Откройте MIDI или найдите музыку в каталоге.", 14, true);
        private readonly Button emptyImport = DesignTheme.Button("Открыть MIDI", 166, true);
        private readonly NeonArtwork artwork = new NeonArtwork();
        private readonly MiniPlayerControl miniPlayer = new MiniPlayerControl();
        private readonly List<NavItem> navItems = new List<NavItem>();
        private readonly ToolTip tips = new ToolTip { AutoPopDelay = 10000, InitialDelay = 350, ReshowDelay = 120 };
        private readonly System.Windows.Forms.Timer animationTimer = new System.Windows.Forms.Timer { Interval = 33 };
        private readonly NavigationActivity activity = new NavigationActivity();
        private readonly int uiThreadId = System.Threading.Thread.CurrentThread.ManagedThreadId;
        private NavigationSection selectedSection = NavigationSection.Studio;
        private bool empty, reducedMotion;
        private double phase;
        private double? fixedPhase;
        private long previousTick;
        private Guid lastSession;
        private PlaybackActivityStatus lastStatus = PlaybackActivityStatus.Stopped, resumeAfterPause = PlaybackActivityStatus.Playing;
        private string selectedSongTitle = "Interstellar", selectedSongDuration = "4:21";
        public const int AnimationPeriodMilliseconds = 1200;
        public event EventHandler OverlayRequested;
        public Button OverlayButton { get { return overlayButton; } }
        public SongListControl SongList { get { return songs; } }
        public string LastAction { get; private set; }
        public NavigationActivity Activity { get { return activity; } }
        public NavigationSection SelectedSection { get { return selectedSection; } }
        public Rectangle NavigationCaptureBounds { get { return navigation.Bounds; } }
        public double DisplayedAnimationPhase { get { return phase; } }
        public bool NavigationAnimationRunning { get { return animationTimer.Enabled && ShouldAnimate; } }
        public string PlaybackSourceText { get { return miniPlayer.AccessibleName ?? string.Empty; } }
        public bool ReducedMotion
        {
            get { return reducedMotion; }
            set { if (reducedMotion == value) return; reducedMotion = value; UpdateAnimationTimer(); RefreshAnimationFrame(); }
        }
        public double? AnimationPhase
        {
            get { return fixedPhase; }
            set
            {
                if (value.HasValue && (double.IsNaN(value.Value) || double.IsInfinity(value.Value))) throw new ArgumentOutOfRangeException("value");
                fixedPhase = value.HasValue ? (double?)Normalize(value.Value) : null;
                if (fixedPhase.HasValue) phase = fixedPhase.Value;
                UpdateAnimationTimer(); RefreshAnimationFrame();
            }
        }
        private bool ShouldAnimate
        { get { return Visible && WindowState != FormWindowState.Minimized && !IsDisposed && !reducedMotion && !fixedPhase.HasValue && activity.Status == PlaybackActivityStatus.Playing; } }
        private static double Normalize(double value) { return value - Math.Floor(value); }

        public StudioReviewForm()
        {
            FormBorderStyle = FormBorderStyle.None; StartPosition = FormStartPosition.Manual; Location = Point.Empty;
            ClientSize = new Size(1920, 1080); BackColor = DesignTheme.Background; ForeColor = DesignTheme.Text;
            Font = DesignTheme.Regular(15); AutoScaleMode = AutoScaleMode.None; Text = "Pianino Studio — неоновый интерфейс для согласования";
            MinimumSize = new Size(1200, 768); DoubleBuffered = true; KeyPreview = true;
            navigation.BackColor = DesignTheme.Background; header.BackColor = DesignTheme.Background;
            Controls.AddRange(new Control[] { navigation, header, artwork, title, detail, targetLabel, gameTarget, selectTarget, overlayButton, parameters, score, library, transport, footer });
            section.Font = DesignTheme.Display(23); header.Controls.AddRange(new Control[] { sectionEyebrow, section, readyStatus, toolsButton });
            readyStatus.Name = "ReadyStatus"; toolsButton.Name = "ToolsButton";
            toolsButton.Click += (s, e) => ShowToolsMenu();
            BuildNavigation();
            title.Font = DesignTheme.Display(28); collectionTitle.Font = DesignTheme.Medium(17); scoreLabel.Font = DesignTheme.Medium(16);
            count.ForeColor = DesignTheme.Accent; emptyTitle.Font = DesignTheme.Display(23);
            overlayButton.Name = "OverlayNotesButton"; overlayButton.AccessibleName = "Оверлей нот — открыть настройки";
            overlayButton.Click += (s, e) => { if (OverlayRequested != null) OverlayRequested(this, EventArgs.Empty); };
            selectTarget.Click += (s, e) => { gameTarget.Text = "Выберите окно игры…"; SetAction("Выбор окна игры"); };
            parameters.Click += (s, e) => SetAction("Параметры открытой партии");
            score.Controls.AddRange(new Control[] { scoreLabel, scoreView, tracks, notationMenu, piano, catalog, emptyTitle, emptyHelp, emptyImport });
            emptyImport.Click += (s, e) => SetAction("Открыть MIDI");
            scoreView.SelectionChanged += (s, e) => { piano.KeyboardMode = scoreView.SelectedIndex == 1; piano.Invalidate(); };
            tracks.Click += (s, e) => SetAction("Дорожки композиции");
            notationMenu.Click += (s, e) => CompositionMenu.CreatePartActions(SetAction).Show(notationMenu, new Point(0, notationMenu.Height));
            catalog.PlayRequested += (s, e) => { selectedSongTitle = e.Title; selectedSongDuration = e.Duration; place.SelectItem(1); method.SelectItem(0); BeginDemoPlayback(selectedSection, e.Title); };
            library.Controls.AddRange(new Control[] { collectionTitle, count, add, collectionMenu, libraryTabs, searchBox, songs });
            searchBox.BackColor = DesignTheme.Background;
            searchBox.Paint += (s, e) => { using (var pen = new Pen(DesignTheme.Border)) using (var path = DesignTheme.Round(new RectangleF(.5f, .5f, searchBox.Width - 1, searchBox.Height - 1), 9)) e.Graphics.DrawPath(pen, path); };
            var searchIcon = DesignTheme.Label("Поиск", 12, true); searchIcon.Location = new Point(12, 11); searchBox.Controls.Add(searchIcon);
            search.BorderStyle = BorderStyle.None; search.BackColor = DesignTheme.Background; search.ForeColor = DesignTheme.Text; search.Font = DesignTheme.Regular(14); search.AccessibleName = "Поиск в моей музыке"; searchBox.Controls.Add(search);
            search.TextChanged += (s, e) => { songs.Filter = search.Text; songs.Invalidate(); };
            songs.Selected += (s, e) => { selectedSongTitle = songs.SelectedTitle; selectedSongDuration = songs.SelectedDuration; UpdateHero(); UpdateTransport(); };
            songs.MenuRequested += (s, e) => CompositionMenu.Create(SetAction).Show(songs, e.Location);
            add.Click += (s, e) => { var m = CompositionMenu.NewStyledMenu("AddMusicMenu"); m.Items.Add("Открыть MIDI…", null, (ss, ee) => SetAction("Открыть MIDI")); m.Items.Add("Добавить ноты…", null, (ss, ee) => SetAction("Добавить ноты")); m.Show(add, new Point(0, add.Height)); };
            collectionMenu.Click += (s, e) => CompositionMenu.CreateCollection(SetAction).Show(collectionMenu, new Point(0, collectionMenu.Height));
            libraryTabs.SelectionChanged += (s, e) => { songs.Tab = libraryTabs.SelectedIndex; songs.Invalidate(); };
            transport.Controls.AddRange(new Control[] { miniPlayer, locationLabel, methodLabel, place, method, instruction, previous, start, pause, stop, next, volumeLabel, volume, seek, timer });
            transport.Paint += (s, e) => { using (var pen = new Pen(Color.FromArgb(65, DesignTheme.Border))) e.Graphics.DrawLine(pen, 18, 53, transport.Width - 18, 53); };
            previous.Font = DesignTheme.Regular(26); next.Font = DesignTheme.Regular(26);
            start.Name = "StartPlaybackButton"; pause.Name = "PauseResumeButton"; stop.Name = "StopPlaybackButton"; catalog.Name = "CatalogBrowser";
            previous.AccessibleName = "Предыдущая композиция"; next.AccessibleName = "Следующая композиция";
            tips.SetToolTip(previous, "Предыдущая композиция"); tips.SetToolTip(next, "Следующая композиция");
            tips.SetToolTip(overlayButton, "Открыть «Оверлей нот»: показать окно без композиции и настроить его положение.");
            previous.Click += (s, e) => songs.MoveSelection(-1); next.Click += (s, e) => songs.MoveSelection(1);
            method.SelectItem(1);
            place.SelectionChanged += (s, e) => UpdateTransport(); method.SelectionChanged += (s, e) => UpdateTransport();
            volume.Height = 26; volume.BackColor = DesignTheme.Panel;
            volume.ValueChanged += (s, e) => volumeLabel.Text = "Громкость  " + volume.Value + "%";
            start.Click += (s, e) =>
            {
                if (!activity.IsActive) BeginDemoPlayback(PlayableOrigin(selectedSection), selectedSongTitle);
            };
            pause.Click += (s, e) => { if (activity.IsActive) SetDemoPlaybackStatus(activity.SessionId, activity.Status == PlaybackActivityStatus.Paused ? resumeAfterPause : PlaybackActivityStatus.Paused); };
            stop.Click += (s, e) => SetDemoPlaybackStatus(activity.SessionId, PlaybackActivityStatus.Stopped);
            KeyDown += (s, e) =>
            {
                // Text entry and menu navigation never become playback commands in this prototype.
                if (ActiveControl is TextBoxBase) return;
                if (e.KeyCode == Keys.F2) { start.PerformClick(); e.Handled = true; }
                if (e.KeyCode == Keys.F3) { pause.PerformClick(); e.Handled = true; }
                if (e.KeyCode == Keys.F4) { stop.PerformClick(); e.Handled = true; }
            };
            activity.Changed += OnActivityChanged;
            animationTimer.Tick += AnimationTick;
            Resize += (s, e) => { ApplyLayout(); UpdateAnimationTimer(); };
            ApplyLayout(); UpdateHero(); UpdateTransport();
        }

        private void ShowToolsMenu()
        {
            var menu = CompositionMenu.NewStyledMenu("StudioToolsMenu");
            menu.Items.Add("Импорт MIDI", null, (s, e) => SelectSection(NavigationSection.Import));
            menu.Items.Add("YouTube → MIDI", null, (s, e) => SelectSection(NavigationSection.YouTubeMidi));
            menu.Items.Add(new ToolStripSeparator());
            var motion = new ToolStripMenuItem("Уменьшить анимацию") { CheckOnClick = true, Checked = ReducedMotion };
            motion.CheckedChanged += (s, e) => ReducedMotion = motion.Checked;
            menu.Items.Add(motion);
            menu.Items.Add(new ToolStripSeparator());
            menu.Items.Add("Хранение и диагностика", null, (s, e) => SetAction("Хранение и диагностика"));
            menu.Show(toolsButton, new Point(0, toolsButton.Height));
        }
        private void BuildNavigation()
        {
            var brand = new BrandControl { Location = new Point(23, 24), Size = new Size(196, 60), Name = "NavigationBrand" }; navigation.Controls.Add(brand);
            var music = DesignTheme.Label("МУЗЫКА", 10, true); music.Location = new Point(26, 112); navigation.Controls.Add(music);
            AddNav(NavigationSection.Studio, 136); AddNav(NavigationSection.MidiCatalog, 198); AddNav(NavigationSection.NotesCatalog, 260);
            var tools = DesignTheme.Label("ИНСТРУМЕНТЫ", 10, true); tools.Location = new Point(26, 340); navigation.Controls.Add(tools);
            AddNav(NavigationSection.Import, 364); AddNav(NavigationSection.YouTubeMidi, 426); AddNav(NavigationSection.Preview, 488);
            AddNav(NavigationSection.Settings, 565); AddNav(NavigationSection.Help, 627);
            var hint = DesignTheme.Label("PIANINO  /  STUDIO", 10, true); hint.Name = "NavigationFooter"; navigation.Controls.Add(hint);
        }
        private void AddNav(NavigationSection value, int y)
        {
            var item = new NavItem(value) { Location = new Point(12, y), Size = new Size(216, 56), Name = "Navigation" + value.ToString() };
            navigation.Controls.Add(item); navItems.Add(item); item.Click += (s, e) => SelectSection(value);
        }
        private static NavigationSection PlayableOrigin(NavigationSection value)
        { return value == NavigationSection.Studio || value == NavigationSection.MidiCatalog || value == NavigationSection.NotesCatalog || value == NavigationSection.Preview ? value : NavigationSection.Studio; }
        public void SetAction(string text) { LastAction = text; footer.Text = text + " — расположение команды в макете интерфейса"; }
        public void SelectSection(NavigationSection value)
        {
            if (!Enum.IsDefined(typeof(NavigationSection), value)) throw new ArgumentOutOfRangeException("value");
            selectedSection = value; section.Text = NavigationLabels.Title(value);
            UpdateHero(); UpdateTransport();
        }
        public void SetLocalManual() { place.SelectItem(1); method.SelectItem(1); SelectSection(NavigationSection.Preview); }
        public void SetGameManual() { place.SelectItem(0); method.SelectItem(1); SelectSection(NavigationSection.Studio); }
        public Guid BeginDemoPlayback(NavigationSection origin, string compositionName)
        {
            if (empty) SetEmpty(false);
            if (origin == NavigationSection.MidiCatalog || origin == NavigationSection.NotesCatalog)
            { place.SelectItem(1); method.SelectItem(0); }
            else if (origin == NavigationSection.Preview) place.SelectItem(1);
            return activity.Begin(origin, compositionName);
        }
        public bool SetDemoPlaybackStatus(Guid sessionId, PlaybackActivityStatus status, string errorText = null)
        {
            bool applied = activity.SetStatus(sessionId, status, errorText);
            if (applied && status == PlaybackActivityStatus.WaitingForInput) method.SelectItem(1);
            return applied;
        }
        public void SetDemoBackgroundTask(NavigationSection origin, string statusText, int progress)
        {
            if (progress < 0 || progress > 100) throw new ArgumentOutOfRangeException("progress");
            var item = navItems.FirstOrDefault(n => n.Section == origin);
            if (item == null) throw new ArgumentOutOfRangeException("origin");
            item.SetBackgroundTask(string.IsNullOrWhiteSpace(statusText) ? "Обработка" : statusText.Trim(), progress);
            tips.SetToolTip(item, item.ToolTipText);
        }
        public void ClearDemoBackgroundTask(NavigationSection origin)
        {
            var item = navItems.FirstOrDefault(n => n.Section == origin);
            if (item == null) return;
            item.SetBackgroundTask(null, null); tips.SetToolTip(item, item.ToolTipText);
        }
        public NavigationReviewSnapshot CaptureNavigationSnapshot()
        {
            var state = activity.Snapshot();
            return new NavigationReviewSnapshot
            {
                SelectedSection = selectedSection.ToString(), Activity = state, DisplayedAnimationPhase = phase,
                AnimationRunning = NavigationAnimationRunning, ReducedMotion = reducedMotion, DeterministicFrame = fixedPhase.HasValue,
                NavigationBounds = navigation.Bounds, PlaybackSourceText = PlaybackSourceText,
                Rows = navItems.Select(n => new NavigationRowSnapshot { Section = n.Section.ToString(), Title = n.Text, Bounds = n.Bounds, Selected = n.IsSelected, PlaybackBadgeVisible = n.PlaybackBadgeVisible, StatusText = n.StatusText, AccessibleName = n.AccessibleName, BackgroundTaskVisible = n.BackgroundTaskVisible, BackgroundProgress = n.BackgroundProgress, BackgroundStatus = n.BackgroundStatus }).ToArray()
            };
        }
        public void SetEmpty(bool value)
        {
            empty = value;
            if (value) activity.SetStatus(activity.SessionId, PlaybackActivityStatus.Stopped);
            else { selectedSongTitle = "Interstellar"; selectedSongDuration = "4:21"; }
            count.Text = value ? "0" : "128"; parameters.Enabled = !value; songs.Empty = value; songs.Invalidate();
            UpdateHero(); UpdateTransport();
        }
        private void UpdateHero()
        {
            bool browse = selectedSection == NavigationSection.MidiCatalog || selectedSection == NavigationSection.NotesCatalog;
            bool utility = !browse && selectedSection != NavigationSection.Studio && selectedSection != NavigationSection.Preview;
            section.Text = NavigationLabels.Title(selectedSection);
            title.Text = empty ? "Ваша музыка начинается здесь" : browse ? (selectedSection == NavigationSection.MidiCatalog ? "Каталог MIDI" : "Каталог нот") : utility ? NavigationLabels.Title(selectedSection) : selectedSongTitle;
            detail.Text = empty ? "Добавьте MIDI или композицию из каталога" : browse ? "Найдите мелодию. Послушайте. Откройте в студии." : utility ? NavigationLabels.Hint(selectedSection) : "MIDI   ·   " + selectedSongDuration + "   ·   Готова к игре";
            piano.Visible = !empty && !browse && !utility; catalog.Visible = !empty && browse;
            scoreLabel.Visible = !empty && !utility; scoreView.Visible = tracks.Visible = notationMenu.Visible = !empty && !browse && !utility;
            scoreLabel.Text = browse ? "Подборка для вашего пианино" : "Партитура";
            emptyTitle.Visible = emptyHelp.Visible = emptyImport.Visible = empty || utility;
            emptyTitle.Text = empty ? "Добавьте первую композицию" : NavigationLabels.Title(selectedSection);
            emptyHelp.Text = empty ? "Откройте MIDI или найдите музыку в каталоге." : NavigationLabels.Hint(selectedSection);
            emptyImport.Text = empty || selectedSection == NavigationSection.Import ? "Открыть MIDI" : "Открыть раздел";
        }
        private void OnActivityChanged(object sender, EventArgs e)
        {
            if (IsDisposed || Disposing) return;
            if (System.Threading.Thread.CurrentThread.ManagedThreadId != uiThreadId)
            {
                if (!IsHandleCreated) return;
                try { BeginInvoke(new Action(() => OnActivityChanged(sender, EventArgs.Empty))); }
                catch (InvalidOperationException) { if (!IsDisposed && !Disposing && IsHandleCreated) throw; }
                return;
            }
            var current = activity.Snapshot();
            if (current.SessionId != lastSession)
            { lastSession = current.SessionId; resumeAfterPause = PlaybackActivityStatus.Playing; if (!fixedPhase.HasValue) phase = 0; }
            if (current.Status == PlaybackActivityStatus.Paused && lastStatus != PlaybackActivityStatus.Paused)
                resumeAfterPause = lastStatus == PlaybackActivityStatus.WaitingForInput ? PlaybackActivityStatus.WaitingForInput : PlaybackActivityStatus.Playing;
            lastStatus = current.Status;
            UpdateTransport(); UpdateAnimationTimer();
        }
        private void UpdateTransport()
        {
            var state = activity.Snapshot();
            bool local = place.SelectedIndex == 1, manual = method.SelectedIndex == 1;
            bool playing = state.Status == PlaybackActivityStatus.Playing;
            bool paused = state.Status == PlaybackActivityStatus.Paused;
            bool waiting = state.Status == PlaybackActivityStatus.WaitingForInput;
            foreach (var item in navItems)
            {
                item.SetSelected(item.Section == selectedSection); item.SetActivity(state, phase);
                tips.SetToolTip(item, item.ToolTipText);
            }
            miniPlayer.SetState(state, empty ? "Нет композиции" : selectedSongTitle, empty ? "Добавьте композицию, чтобы начать" : "Готово к воспроизведению", phase);
            songs.SetActivity(state, phase);
            readyStatus.Text = state.HasBadge ? state.StatusText : "Готово";
            readyStatus.ForeColor = state.HasBadge ? ActivityVisual.ColorFor(state.Status) : DesignTheme.Muted;
            gameTarget.Visible = targetLabel.Visible = selectTarget.Visible = !local;
            pause.Enabled = state.IsActive; stop.Enabled = state.HasBadge; start.Enabled = !empty && !state.IsActive;
            previous.Enabled = next.Enabled = !empty && !state.IsActive; place.Enabled = method.Enabled = !state.IsActive;
            start.Text = waiting ? "Ждём ноты" : playing ? "Играет" : manual ? "Начать · F2" : "Играть · F2";
            pause.Text = paused ? "Продолжить · F3" : "Пауза · F3";
            ((ReviewButton)pause).Primary = paused; pause.Invalidate();
            instruction.Text = empty ? "Добавьте композицию, чтобы начать." : state.Status == PlaybackActivityStatus.Error ? state.ErrorText : paused ? "Пауза. Продолжим с той же ноты." : waiting ? "Ждём E + O. Уже сыгранная часть аккорда сохранена." : manual ? "Играйте подсвеченные ноты. Композиция подождёт вас." : local ? "Прослушайте композицию на компьютере." : "Приложение исполнит композицию в выбранном окне игры.";
            instruction.ForeColor = state.Status == PlaybackActivityStatus.Error ? DesignTheme.Danger : waiting ? DesignTheme.AccentSecondary : DesignTheme.Muted;
            footer.Text = local ? "Звук воспроизводится в Pianino Studio." : "Громкость меняет звук приложения. Громкость игры настраивается в игре.";
            string duration = state.HasBadge ? songs.DurationForTitle(state.CompositionName) : selectedSongDuration;
            int durationSeconds = DurationSeconds(duration), positionSeconds = state.HasBadge ? Math.Min(42, durationSeconds / 4) : 0;
            string position = (positionSeconds / 60) + ":" + (positionSeconds % 60).ToString("00");
            timer.Text = empty ? "0:00 / 0:00" : position + " / " + duration;
            seek.Fraction = durationSeconds > 0 ? (float)positionSeconds / durationSeconds : 0;
            piano.ManualMode = manual; piano.PlaybackActive = state.HasBadge; piano.Invalidate();
        }
        private static int DurationSeconds(string duration)
        {
            string[] parts = duration.Split(':'); int minutes, seconds;
            return parts.Length == 2 && int.TryParse(parts[0], out minutes) && int.TryParse(parts[1], out seconds) ? minutes * 60 + seconds : 0;
        }
        private void UpdateAnimationTimer()
        {
            if (ShouldAnimate)
            {
                if (!animationTimer.Enabled) { previousTick = Stopwatch.GetTimestamp(); animationTimer.Start(); }
            }
            else animationTimer.Stop();
        }
        private void AnimationTick(object sender, EventArgs e)
        {
            if (!ShouldAnimate) { animationTimer.Stop(); return; }
            long now = Stopwatch.GetTimestamp();
            phase = Normalize(phase + (now - previousTick) * 1000.0 / Stopwatch.Frequency / AnimationPeriodMilliseconds);
            previousTick = now; RefreshAnimationFrame();
        }
        private void RefreshAnimationFrame()
        { foreach (var item in navItems) item.SetAnimationPhase(phase); miniPlayer.SetAnimationPhase(phase); songs.SetAnimationPhase(phase); }
        protected override void OnVisibleChanged(EventArgs e) { base.OnVisibleChanged(e); if (animationTimer != null) UpdateAnimationTimer(); }
        protected override void Dispose(bool disposing)
        {
            if (disposing) { activity.Changed -= OnActivityChanged; animationTimer.Stop(); animationTimer.Dispose(); tips.Dispose(); }
            base.Dispose(disposing);
        }
        public void ApplyLayout()
        {
            if (header == null || header.Controls.Count < 4) return;
            bool compact = ClientSize.Width < 1500; int nav = compact ? 212 : 240, pad = compact ? 20 : 28;
            int x = nav + pad, w = ClientSize.Width - x - pad, listW = compact ? 304 : 360, gap = 20;
            int centerW = w - listW - gap;
            bool narrow = centerW < 740;
            navigation.Bounds = new Rectangle(0, 0, nav, ClientSize.Height); header.Bounds = new Rectangle(nav, 0, ClientSize.Width - nav, 84);
            sectionEyebrow.Location = new Point(pad, 16); section.Location = new Point(pad, 35);
            toolsButton.Bounds = new Rectangle(header.Width - pad - 154, 25, 154, 38);
            readyStatus.Location = new Point(header.Width - pad - 234, 37);
            foreach (var item in navItems) item.Width = nav - 24;
            navigation.Controls["NavigationBrand"].Width = nav - 42;
            navigation.Controls["NavigationFooter"].Location = new Point(26, ClientSize.Height - 30);
            navigation.Controls["NavigationFooter"].Visible = ClientSize.Height >= 738;
            artwork.Bounds = new Rectangle(x, 105, 68, 68);
            title.Location = new Point(x + 84, 105); title.MaximumSize = new Size(Math.Max(200, w - 414), 40);
            detail.Location = new Point(x + 85, 148); detail.MaximumSize = new Size(Math.Max(200, w - 414), 24);
            overlayButton.Bounds = new Rectangle(x + w - 170, 113, 170, 42); parameters.Bounds = new Rectangle(x + w - 314, 113, 132, 42);
            targetLabel.Location = new Point(x + 84, 188); gameTarget.Location = new Point(x + 171, 183); selectTarget.Bounds = new Rectangle(x + 382, 177, 140, 32);
            int y = 226, transportH = narrow ? 274 : 220, footerH = 34, bottom = ClientSize.Height - footerH;
            int scoreH = bottom - y - transportH - 16;
            score.Bounds = new Rectangle(x, y, centerW, scoreH); library.Bounds = new Rectangle(x + centerW + gap, y, listW, bottom - y);
            transport.Bounds = new Rectangle(x, y + scoreH + 16, centerW, transportH); footer.Location = new Point(x, ClientSize.Height - 25); footer.MaximumSize = new Size(w, 20);
            scoreLabel.Location = new Point(20, 20); scoreView.Bounds = new Rectangle(136, 12, 192, 36); tracks.Bounds = new Rectangle(centerW - 164, 12, 108, 36); notationMenu.Bounds = new Rectangle(centerW - 48, 12, 34, 36);
            piano.Bounds = new Rectangle(16, 65, centerW - 32, Math.Max(90, scoreH - 80)); catalog.Bounds = new Rectangle(16, 65, centerW - 32, Math.Max(90, scoreH - 80));
            emptyTitle.Location = new Point(28, Math.Max(50, scoreH / 2 - 52)); emptyTitle.MaximumSize = new Size(centerW - 56, 70);
            emptyHelp.Location = new Point(29, Math.Max(90, scoreH / 2 - 6)); emptyHelp.MaximumSize = new Size(centerW - 58, 45);
            emptyImport.Location = new Point(28, Math.Max(128, scoreH / 2 + 34));
            collectionTitle.Location = new Point(19, 20); count.Location = new Point(listW - 48, 24); add.Bounds = new Rectangle(18, 59, listW - 77, 38); collectionMenu.Bounds = new Rectangle(listW - 49, 59, 33, 38);
            libraryTabs.Bounds = new Rectangle(15, 110, listW - 30, 36); searchBox.Bounds = new Rectangle(16, 158, listW - 32, 38); search.Bounds = new Rectangle(67, 10, listW - 111, 24);
            songs.Bounds = new Rectangle(8, 211, listW - 16, library.Height - 221);
            miniPlayer.Bounds = new Rectangle(17, 8, centerW - 34, 39);
            locationLabel.Location = new Point(18, 61); methodLabel.Location = new Point(compact ? 272 : 304, 61);
            place.Bounds = new Rectangle(16, 78, compact ? 242 : 274, 34); method.Bounds = new Rectangle(compact ? 268 : 300, 78, compact ? 302 : 316, 34);
            if (narrow) { place.Width = 232; method.Left = 258; method.Width = Math.Max(250, centerW - 274); methodLabel.Left = 262; }
            instruction.Location = new Point(18, 121); instruction.MaximumSize = new Size(centerW - 36, 24);
            previous.Bounds = new Rectangle(16, 151, 36, 40); start.Bounds = new Rectangle(60, 151, 148, 40); pause.Bounds = new Rectangle(216, 151, 152, 40); stop.Bounds = new Rectangle(376, 151, 112, 40); next.Bounds = new Rectangle(496, 151, 36, 40);
            int volumeX = narrow ? 18 : centerW - 220, volumeY = narrow ? 204 : 149;
            volumeLabel.Location = new Point(volumeX + 7, volumeY); volume.Bounds = new Rectangle(volumeX, volumeY + 19, narrow ? centerW - 36 : 204, 24);
            seek.Bounds = new Rectangle(18, transportH - 17, Math.Max(130, centerW - 150), 10); timer.Location = new Point(centerW - 112, transportH - 27);
            Invalidate(true);
        }
        protected override void OnPaint(PaintEventArgs e)
        {
            base.OnPaint(e);
            using (var pen = new Pen(DesignTheme.Border)) { e.Graphics.DrawLine(pen, navigation.Right, 20, navigation.Right, Height - 20); e.Graphics.DrawLine(pen, navigation.Right + 24, 83, Width - 24, 83); }
            using (var pen = new Pen(Color.FromArgb(80, DesignTheme.Accent))) e.Graphics.DrawLine(pen, navigation.Right + 25, 83, navigation.Right + 150, 83);
        }
    }

    public sealed class NavItem : Control
    {
        private bool selected, hot;
        private NavigationPlaybackSnapshot activity;
        private double phase;
        private string backgroundStatus;
        private int? backgroundProgress;
        public NavigationSection Section { get; private set; }
        public bool IsSelected { get { return selected; } }
        public bool PlaybackBadgeVisible { get { return activity != null && activity.HasBadge && activity.Origin == Section; } }
        public bool BackgroundTaskVisible { get { return !PlaybackBadgeVisible && backgroundProgress.HasValue; } }
        public int? BackgroundProgress { get { return backgroundProgress; } }
        public string BackgroundStatus { get { return backgroundStatus; } }
        public string StatusText { get { return PlaybackBadgeVisible ? activity.StatusText : BackgroundTaskVisible ? backgroundStatus + " · " + backgroundProgress.Value + "%" : NavigationLabels.Hint(Section); } }
        public string ToolTipText { get; private set; }
        public NavItem(NavigationSection section)
        {
            Section = section; Text = NavigationLabels.Title(section); Font = DesignTheme.Medium(15); Cursor = Cursors.Hand; DoubleBuffered = true; TabStop = true; AccessibleRole = AccessibleRole.PageTab;
            SetStyle(ControlStyles.Selectable | ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer, true);
            UpdateAccessibleText();
        }
        public void SetSelected(bool value) { if (selected == value) return; selected = value; UpdateAccessibleText(); Invalidate(); }
        public void SetActivity(NavigationPlaybackSnapshot value, double animationPhase) { activity = value; phase = animationPhase; UpdateAccessibleText(); Invalidate(); }
        public void SetAnimationPhase(double value) { phase = value; if (PlaybackBadgeVisible && activity.Status == PlaybackActivityStatus.Playing) Invalidate(new Rectangle(7, 11, 34, 35)); }
        public void SetBackgroundTask(string label, int? progress) { backgroundStatus = label; backgroundProgress = progress; UpdateAccessibleText(); Invalidate(); }
        private void UpdateAccessibleText()
        {
            string playback = PlaybackBadgeVisible ? activity.StatusText + ": «" + activity.CompositionName + "»." + (activity.Status == PlaybackActivityStatus.Error ? " " + activity.ErrorText : string.Empty) : BackgroundTaskVisible ? StatusText + "." : NavigationLabels.Hint(Section) + ".";
            AccessibleName = Text + ". " + (selected ? "Текущий раздел. " : string.Empty) + playback;
            AccessibleDescription = PlaybackBadgeVisible ? "Источник воспроизведения сохраняется при переходах между разделами." : NavigationLabels.Hint(Section);
            ToolTipText = AccessibleName;
        }
        protected override void OnMouseEnter(EventArgs e) { hot = true; Invalidate(); base.OnMouseEnter(e); }
        protected override void OnMouseLeave(EventArgs e) { hot = false; Invalidate(); base.OnMouseLeave(e); }
        protected override void OnMouseDown(MouseEventArgs e) { Focus(); base.OnMouseDown(e); }
        protected override void OnKeyDown(KeyEventArgs e) { if (e.KeyCode == Keys.Enter || e.KeyCode == Keys.Space) { OnClick(EventArgs.Empty); e.Handled = true; } base.OnKeyDown(e); }
        protected override void OnGotFocus(EventArgs e) { Invalidate(); base.OnGotFocus(e); }
        protected override void OnLostFocus(EventArgs e) { Invalidate(); base.OnLostFocus(e); }
        protected override void OnPaint(PaintEventArgs e)
        {
            var g = e.Graphics; g.SmoothingMode = SmoothingMode.AntiAlias; g.Clear(DesignTheme.Background);
            var r = new RectangleF(1, 1, Width - 2, Height - 2);
            if (selected)
            {
                using (var path = DesignTheme.Round(r, 12)) using (var fill = new LinearGradientBrush(r, Color.FromArgb(21, 48, 68), Color.FromArgb(30, 30, 62), 0f)) using (var pen = new Pen(Color.FromArgb(110, DesignTheme.Accent))) { g.FillPath(fill, path); g.DrawPath(pen, path); }
                DesignTheme.FillRound(g, DesignTheme.Accent, new RectangleF(1, 15, 3, Height - 30), 2);
            }
            else if (hot) DesignTheme.FillRound(g, Color.FromArgb(18, 29, 48), r, 12);
            Color ink = selected ? DesignTheme.Text : Color.FromArgb(218, 228, 245);
            if (PlaybackBadgeVisible) ActivityVisual.Draw(g, new RectangleF(10, 15, 27, 27), activity.Status, phase);
            else if (BackgroundTaskVisible)
            {
                using (var track = new Pen(Color.FromArgb(55, DesignTheme.AccentSecondary), 2.4f)) g.DrawEllipse(track, 12, 17, 23, 23);
                using (var progress = new Pen(DesignTheme.AccentSecondary, 2.4f)) { progress.StartCap = progress.EndCap = LineCap.Round; g.DrawArc(progress, 12, 17, 23, 23, -90, 360f * backgroundProgress.Value / 100f); }
                using (var dot = new SolidBrush(DesignTheme.AccentSecondary)) g.FillEllipse(dot, 21, 26, 5, 5);
            }
            else ActivityVisual.DrawSection(g, Section, new RectangleF(13, 17, 22, 22), selected ? DesignTheme.Accent : DesignTheme.Muted);
            using (var name = DesignTheme.Medium(15)) using (var hint = DesignTheme.Regular(11))
            {
                DesignTheme.TextAt(g, Text, name, ink, new Rectangle(47, 7, Width - 55, 24));
                DesignTheme.TextAt(g, StatusText, hint, PlaybackBadgeVisible ? ActivityVisual.ColorFor(activity.Status) : BackgroundTaskVisible ? DesignTheme.AccentSecondary : DesignTheme.Muted, new Rectangle(47, 31, Width - 55, 17));
            }
            if (Focused) using (var p = DesignTheme.Round(new RectangleF(4, 4, Width - 9, Height - 9), 9)) using (var pen = new Pen(DesignTheme.AccentSecondary)) g.DrawPath(pen, p);
        }
    }

    public static class ActivityVisual
    {
        public static Color ColorFor(PlaybackActivityStatus status)
        { return status == PlaybackActivityStatus.Error ? DesignTheme.Danger : status == PlaybackActivityStatus.Paused ? Color.FromArgb(255, 202, 113) : status == PlaybackActivityStatus.WaitingForInput ? DesignTheme.AccentSecondary : DesignTheme.Accent; }
        public static void Draw(Graphics g, RectangleF r, PlaybackActivityStatus status, double phase)
        {
            var saved = g.Save(); g.TranslateTransform(r.X, r.Y); g.ScaleTransform(r.Width / 28f, r.Height / 28f);
            Color c = ColorFor(status);
            using (var soft = new SolidBrush(Color.FromArgb(20, c))) g.FillEllipse(soft, 0, 0, 28, 28);
            using (var pen = new Pen(c, 1.8f)) using (var brush = new SolidBrush(c))
            {
                pen.StartCap = pen.EndCap = LineCap.Round; pen.LineJoin = LineJoin.Round;
                if (status == PlaybackActivityStatus.Paused)
                { DesignTheme.FillRound(g, c, new RectangleF(7, 6, 4, 16), 1.5f); DesignTheme.FillRound(g, c, new RectangleF(17, 6, 4, 16), 1.5f); }
                else if (status == PlaybackActivityStatus.WaitingForInput)
                { g.DrawEllipse(pen, 4, 4, 20, 20); g.DrawLine(pen, 14, 8, 14, 15); g.DrawLine(pen, 14, 15, 19, 15); }
                else if (status == PlaybackActivityStatus.Error)
                { g.DrawPolygon(pen, new[] { new PointF(14, 3), new PointF(26, 24), new PointF(2, 24) }); g.DrawLine(pen, 14, 9, 14, 16); g.FillEllipse(brush, 12.8f, 19, 2.4f, 2.4f); }
                else
                {
                    float a = (float)Math.Sin(phase * Math.PI * 2) * 2.1f, b = (float)Math.Sin(phase * Math.PI * 2 + 1.8) * 2.1f;
                    using (var glow = new Pen(Color.FromArgb(35, c), 5)) { g.DrawLine(glow, 10, 6 + a, 10, 21 + a); g.DrawLine(glow, 22, 3 + b, 22, 17 + b); }
                    g.DrawLine(pen, 10, 6 + a, 10, 21 + a); g.DrawLine(pen, 22, 3 + b, 22, 17 + b); g.DrawLine(pen, 10, 6 + a, 16, 8 + a); g.DrawLine(pen, 22, 3 + b, 26, 5 + b);
                    g.FillEllipse(brush, 3, 18 + a, 8, 5); g.FillEllipse(brush, 15, 14 + b, 8, 5);
                }
            }
            g.Restore(saved);
        }
        public static void DrawSection(Graphics g, NavigationSection section, RectangleF r, Color c)
        {
            var saved = g.Save(); g.TranslateTransform(r.X, r.Y); g.ScaleTransform(r.Width / 24f, r.Height / 24f);
            using (var pen = new Pen(c, 1.6f))
            {
                pen.StartCap = pen.EndCap = LineCap.Round; pen.LineJoin = LineJoin.Round;
                switch (section)
                {
                    case NavigationSection.Studio:
                        g.DrawRectangle(pen, 2, 4, 20, 16); for (int i = 1; i < 5; i++) g.DrawLine(pen, 2 + i * 4, 4, 2 + i * 4, 20); using (var b = new SolidBrush(c)) { g.FillRectangle(b, 5, 4, 2, 9); g.FillRectangle(b, 9, 4, 2, 9); g.FillRectangle(b, 17, 4, 2, 9); } break;
                    case NavigationSection.MidiCatalog:
                        g.DrawLine(pen, 2, 5, 10, 5); g.DrawLine(pen, 2, 10, 9, 10); g.DrawLine(pen, 2, 15, 8, 15); g.DrawLine(pen, 16, 5, 16, 18); g.DrawLine(pen, 16, 5, 22, 3); using (var b = new SolidBrush(c)) g.FillEllipse(b, 11, 16, 6, 4); break;
                    case NavigationSection.NotesCatalog:
                        g.DrawRectangle(pen, 4, 2, 15, 20); g.DrawLine(pen, 8, 7, 15, 7); g.DrawLine(pen, 8, 11, 16, 11); g.DrawLine(pen, 8, 15, 13, 15); break;
                    case NavigationSection.Import:
                        g.DrawLine(pen, 12, 2, 12, 15); g.DrawLine(pen, 7, 10, 12, 15); g.DrawLine(pen, 17, 10, 12, 15); g.DrawLines(pen, new[] { new PointF(3, 14), new PointF(3, 21), new PointF(21, 21), new PointF(21, 14) }); break;
                    case NavigationSection.YouTubeMidi:
                        using (var path = DesignTheme.Round(new RectangleF(2, 5, 20, 14), 4)) g.DrawPath(pen, path); g.DrawPolygon(pen, new[] { new PointF(10, 9), new PointF(16, 12), new PointF(10, 15) }); break;
                    case NavigationSection.Preview:
                        g.DrawArc(pen, 4, 3, 16, 17, 180, 180); g.DrawRectangle(pen, 3, 12, 4, 8); g.DrawRectangle(pen, 17, 12, 4, 8); break;
                    case NavigationSection.Settings:
                        g.DrawLine(pen, 4, 2, 4, 22); g.DrawLine(pen, 12, 2, 12, 22); g.DrawLine(pen, 20, 2, 20, 22); using (var b = new SolidBrush(DesignTheme.Background)) { g.FillEllipse(b, 1, 7, 6, 6); g.FillEllipse(b, 9, 13, 6, 6); g.FillEllipse(b, 17, 5, 6, 6); } g.DrawEllipse(pen, 1, 7, 6, 6); g.DrawEllipse(pen, 9, 13, 6, 6); g.DrawEllipse(pen, 17, 5, 6, 6); break;
                    default:
                        g.DrawEllipse(pen, 2, 2, 20, 20); g.DrawArc(pen, 8, 6, 8, 7, 180, 230); g.DrawLine(pen, 12, 13, 12, 15); using (var b = new SolidBrush(c)) g.FillEllipse(b, 11, 18, 2, 2); break;
                }
            }
            g.Restore(saved);
        }
    }

    internal sealed class BrandControl : Control
    {
        public BrandControl() { DoubleBuffered = true; }
        protected override void OnPaint(PaintEventArgs e)
        {
            var g = e.Graphics; g.Clear(DesignTheme.Background); g.SmoothingMode = SmoothingMode.AntiAlias;
            DesignTheme.FillRound(g, Color.FromArgb(18, 40, 56), new RectangleF(0, 6, 34, 36), 9);
            using (var p = DesignTheme.Round(new RectangleF(.5f, 6.5f, 33, 35), 9)) using (var pen = new Pen(DesignTheme.Accent)) g.DrawPath(pen, p);
            ActivityVisual.DrawSection(g, NavigationSection.Studio, new RectangleF(6, 13, 22, 22), DesignTheme.Accent);
            using (var font = DesignTheme.Display(19)) DesignTheme.TextAt(g, "PIANINO", font, DesignTheme.Text, new Rectangle(43, 5, Width - 43, 30));
            using (var font = DesignTheme.Medium(10)) DesignTheme.TextAt(g, "S T U D I O", font, DesignTheme.AccentSecondary, new Rectangle(44, 35, Width - 44, 18));
        }
    }

    internal sealed class NeonArtwork : Control
    {
        public NeonArtwork() { DoubleBuffered = true; }
        protected override void OnPaint(PaintEventArgs e)
        {
            var g = e.Graphics; g.Clear(DesignTheme.Background); g.SmoothingMode = SmoothingMode.AntiAlias;
            var rect = new RectangleF(1, 1, Width - 2, Height - 2);
            using (var path = DesignTheme.Round(rect, 16)) using (var fill = new LinearGradientBrush(rect, Color.FromArgb(25, 62, 78), Color.FromArgb(47, 28, 83), 45f)) using (var pen = new Pen(Color.FromArgb(120, DesignTheme.AccentSecondary))) { g.FillPath(fill, path); g.DrawPath(pen, path); }
            using (var p = new Pen(Color.FromArgb(60, DesignTheme.Accent), 5)) g.DrawEllipse(p, 14, 14, Width - 28, Height - 28);
            using (var p = new Pen(DesignTheme.Accent, 1.4f)) g.DrawEllipse(p, 15, 15, Width - 30, Height - 30);
            ActivityVisual.Draw(g, new RectangleF(23, 21, 25, 25), PlaybackActivityStatus.Playing, .15);
        }
    }

    internal sealed class MiniPlayerControl : Control
    {
        private NavigationPlaybackSnapshot state;
        private string title = "Interstellar", source = "Готово к воспроизведению";
        private double phase;
        public string SourceText { get { return source; } }
        public MiniPlayerControl() { DoubleBuffered = true; AccessibleRole = AccessibleRole.StatusBar; }
        public void SetState(NavigationPlaybackSnapshot value, string idleTitle, string idleSource, double animationPhase)
        {
            state = value; phase = animationPhase; title = value.HasBadge ? value.CompositionName : idleTitle;
            source = value.HasBadge ? "Источник: " + value.OriginTitle + "  ·  " + value.StatusText : idleSource;
            AccessibleName = title + ". " + source; Invalidate();
        }
        public void SetAnimationPhase(double value) { phase = value; if (state != null && state.Status == PlaybackActivityStatus.Playing) Invalidate(new Rectangle(0, 3, 30, 33)); }
        protected override void OnPaint(PaintEventArgs e)
        {
            var g = e.Graphics; g.Clear(DesignTheme.Panel); g.SmoothingMode = SmoothingMode.AntiAlias;
            if (state != null && state.HasBadge) ActivityVisual.Draw(g, new RectangleF(0, 6, 28, 28), state.Status, phase);
            else ActivityVisual.DrawSection(g, NavigationSection.Studio, new RectangleF(2, 7, 24, 24), DesignTheme.Muted);
            using (var f = DesignTheme.Medium(14)) using (var sub = DesignTheme.Regular(11))
            { DesignTheme.TextAt(g, title, f, DesignTheme.Text, new Rectangle(39, 0, Width - 48, 22)); DesignTheme.TextAt(g, source, sub, state != null && state.HasBadge ? ActivityVisual.ColorFor(state.Status) : DesignTheme.Muted, new Rectangle(39, 22, Width - 48, 17)); }
        }
    }

    public sealed class ReviewSeekBar : Control
    {
        private float fraction;
        public float Fraction { get { return fraction; } set { fraction = Math.Max(0, Math.Min(1, value)); Invalidate(); } }
        public ReviewSeekBar() { DoubleBuffered = true; Cursor = Cursors.Hand; AccessibleName = "Позиция в композиции"; }
        protected override void OnMouseDown(MouseEventArgs e) { Fraction = (float)e.X / Math.Max(1, Width); base.OnMouseDown(e); }
        protected override void OnPaint(PaintEventArgs e)
        {
            var g = e.Graphics; g.SmoothingMode = SmoothingMode.AntiAlias; g.Clear(DesignTheme.Panel);
            DesignTheme.FillRound(g, Color.FromArgb(38, 53, 78), new RectangleF(0, Height / 2f - 2, Width, 4), 2);
            if (fraction > 0) { DesignTheme.FillRound(g, Color.FromArgb(50, DesignTheme.Accent), new RectangleF(0, Height / 2f - 4, Width * fraction, 8), 4); DesignTheme.FillRound(g, DesignTheme.Accent, new RectangleF(0, Height / 2f - 2, Width * fraction, 4), 2); }
            using (var brush = new SolidBrush(DesignTheme.Accent)) g.FillEllipse(brush, Math.Max(0, Width * fraction - 4), Height / 2f - 4, 8, 8);
        }
    }

    public sealed class SongListControl : Control
    {
        private readonly string[] names = { "Interstellar", "Experience", "River Flows in You", "Comptine d’un autre été", "Time", "Blinding Lights", "Fallout 4 Theme", "Rush E", "GTA: San Andreas — Intro", "Harry Potter — Main Theme" };
        private readonly string[] durations = { "4:21", "5:16", "3:08", "2:21", "4:35", "3:20", "2:49", "2:25", "0:29", "1:03" };
        private int selected;
        private NavigationPlaybackSnapshot activity;
        private double phase;
        public string Filter { get; set; } public bool Empty { get; set; } public int Tab { get; set; }
        public event EventHandler Selected; public event MouseEventHandler MenuRequested;
        public string SelectedTitle { get { return names[selected]; } } public string SelectedDuration { get { return durations[selected]; } }
        public SongListControl() { DoubleBuffered = true; Cursor = Cursors.Hand; Font = DesignTheme.Regular(15); }
        public string DurationForTitle(string title) { int index = Array.IndexOf(names, title); return index < 0 ? "—" : durations[index]; }
        public void MoveSelection(int delta) { if (Empty) return; selected = Math.Max(0, Math.Min(names.Length - 1, selected + delta)); Invalidate(); if (Selected != null) Selected(this, EventArgs.Empty); }
        public void SetActivity(NavigationPlaybackSnapshot value, double animationPhase) { activity = value; phase = animationPhase; Invalidate(); }
        public void SetAnimationPhase(double value) { phase = value; if (activity != null && activity.Status == PlaybackActivityStatus.Playing) Invalidate(new Rectangle(5, 0, 42, Height)); }
        private int[] VisibleItems() { return Enumerable.Range(0, names.Length).Where(i => (string.IsNullOrEmpty(Filter) || names[i].IndexOf(Filter, StringComparison.OrdinalIgnoreCase) >= 0) && (Tab == 0 || Tab == 1 && i < 3 || Tab == 2 && i < 3)).ToArray(); }
        protected override void OnMouseDown(MouseEventArgs e) { base.OnMouseDown(e); if (Empty) return; int row = e.Y / 68; var items = VisibleItems(); if (row < 0 || row >= items.Length) return; selected = items[row]; Invalidate(); if (Selected != null) Selected(this, EventArgs.Empty); if (e.Button == MouseButtons.Right && MenuRequested != null) MenuRequested(this, e); }
        protected override void OnPaint(PaintEventArgs e)
        {
            var g = e.Graphics; g.SmoothingMode = SmoothingMode.AntiAlias; g.Clear(DesignTheme.Panel);
            if (Empty) { using (var f = DesignTheme.Regular(15)) DesignTheme.TextAt(g, "Пока нет композиций", f, DesignTheme.Muted, new Rectangle(14, 22, Width - 28, 30)); return; }
            var items = VisibleItems();
            using (var f = DesignTheme.Medium(15)) using (var sub = DesignTheme.Regular(11))
            for (int row = 0; row < items.Length; row++)
            {
                int i = items[row], y = row * 68; if (y >= Height) break; bool current = i == selected, playing = activity != null && activity.HasBadge && activity.CompositionName == names[i];
                if (current)
                {
                    var r = new RectangleF(3, y + 3, Width - 6, 61);
                    using (var path = DesignTheme.Round(r, 10)) using (var fill = new LinearGradientBrush(r, Color.FromArgb(21, 46, 65), Color.FromArgb(24, 30, 55), 0f)) using (var pen = new Pen(Color.FromArgb(95, DesignTheme.Accent))) { g.FillPath(fill, path); g.DrawPath(pen, path); }
                    DesignTheme.FillRound(g, DesignTheme.Accent, new RectangleF(3, y + 18, 3, 30), 2);
                }
                if (playing) ActivityVisual.Draw(g, new RectangleF(14, y + 20, 25, 25), activity.Status, phase);
                else
                {
                    DesignTheme.FillRound(g, current ? Color.FromArgb(31, 62, 78) : Color.FromArgb(24, 35, 57), new RectangleF(13, y + 18, 28, 30), 7);
                    DesignTheme.TextAt(g, (i + 1).ToString("00"), sub, current ? DesignTheme.Accent : DesignTheme.Muted, new Rectangle(13, y + 18, 28, 30), TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPadding);
                }
                DesignTheme.TextAt(g, names[i], f, DesignTheme.Text, new Rectangle(52, y + 12, Width - 105, 24));
                DesignTheme.TextAt(g, durations[i], sub, DesignTheme.Muted, new Rectangle(Width - 47, y + 15, 36, 20), TextFormatFlags.Right | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPadding);
                DesignTheme.TextAt(g, playing ? activity.StatusText + "  ·  MIDI" : current ? "Выбрана  ·  MIDI" : "MIDI", sub, playing ? ActivityVisual.ColorFor(activity.Status) : current ? DesignTheme.Accent : DesignTheme.Muted, new Rectangle(53, y + 38, Width - 66, 18));
            }
        }
    }

    public sealed class PianoRollCanvas : Control
    {
        public bool KeyboardMode { get; set; } public bool ManualMode { get; set; } public bool PlaybackActive { get; set; }
        public PianoRollCanvas() { DoubleBuffered = true; BackColor = DesignTheme.Panel; }
        protected override void OnPaint(PaintEventArgs e)
        {
            var g = e.Graphics; g.SmoothingMode = SmoothingMode.AntiAlias; g.Clear(DesignTheme.Panel);
            int left = 43, top = 33, right = Width - 12, bottom = Height - 29; float h = bottom - top, w = right - left; if (h <= 0 || w <= 0) return;
            using (var fill = new LinearGradientBrush(new Rectangle(left, top, (int)w, (int)h), Color.FromArgb(12, 22, 40), Color.FromArgb(20, 25, 46), 90f)) g.FillRectangle(fill, left, top, w, h);
            using (var f = DesignTheme.Regular(11)) using (var pen = new Pen(Color.FromArgb(37, 52, 77)))
            {
                for (int i = 0; i < 8; i++) { float x = left + w * i / 7; g.DrawLine(pen, x, top, x, bottom); DesignTheme.TextAt(g, (i * 2) + "с", f, DesignTheme.Muted, new Rectangle((int)x - 10, 0, 42, 22)); }
                for (int i = 0; i < 5; i++) { float y = top + h * i / 4; g.DrawLine(pen, left, y, right, y); DesignTheme.TextAt(g, "C" + (6 - i), f, DesignTheme.Muted, new Rectangle(0, (int)y - 11, 34, 22)); }
            }
            float[][] notes = { new float[] { .04f, .47f, .96f }, new float[] { .34f, .37f, .17f }, new float[] { .51f, .33f, .17f }, new float[] { .68f, .37f, .04f }, new float[] { .72f, .33f, .04f }, new float[] { .76f, .31f, .17f }, new float[] { .93f, .33f, .07f }, new float[] { .34f, .61f, .17f }, new float[] { .51f, .57f, .17f }, new float[] { .68f, .61f, .04f }, new float[] { .72f, .57f, .04f }, new float[] { .76f, .55f, .17f }, new float[] { .93f, .57f, .07f }, new float[] { .34f, .83f, .17f }, new float[] { .51f, .79f, .17f }, new float[] { .68f, .83f, .04f }, new float[] { .72f, .79f, .04f }, new float[] { .76f, .77f, .17f }, new float[] { .93f, .79f, .07f } };
            foreach (var n in notes)
            {
                Color c = n[1] > .7f ? DesignTheme.AccentSecondary : DesignTheme.Accent;
                float height = Math.Max(5, .017f * h); var rect = new RectangleF(left + n[0] * w, top + n[1] * h, Math.Max(3, n[2] * w - 2), height);
                DesignTheme.FillRound(g, Color.FromArgb(30, c), new RectangleF(rect.X - 2, rect.Y - 3, rect.Width + 4, rect.Height + 6), 5);
                DesignTheme.FillRound(g, Color.FromArgb(210, c), rect, 3);
                using (var pen = new Pen(Color.FromArgb(240, 240, 255, 255))) g.DrawLine(pen, rect.X + 2, rect.Y + 1, rect.Right - 2, rect.Y + 1);
            }
            float playX = PlaybackActive ? left + w * .16f : left;
            using (var p = new Pen(Color.FromArgb(35, DesignTheme.Accent), 7)) g.DrawLine(p, playX, top, playX, bottom);
            using (var p = new Pen(DesignTheme.Accent, 1.5f)) g.DrawLine(p, playX, top, playX, bottom);
            if (KeyboardMode) using (var f = DesignTheme.Regular(12)) DesignTheme.TextAt(g, "1 2 3 4 5 6 7 8 9 0   Q W E R T Y U I O P   A S D F G H J K L   Z X C V B N M", f, DesignTheme.Muted, new Rectangle(left, bottom + 4, (int)w, 22));
        }
    }

    internal sealed class CatalogCompositionEventArgs : EventArgs
    {
        public string Title { get; private set; } public string Duration { get; private set; }
        public CatalogCompositionEventArgs(string title, string duration) { Title = title; Duration = duration; }
    }
    internal sealed class CatalogBrowserControl : Control
    {
        private readonly string[] names = { "Interstellar", "Experience", "River Flows in You", "Time", "Comptine d’un autre été", "Blinding Lights" };
        private readonly string[] artists = { "Hans Zimmer", "Ludovico Einaudi", "Yiruma", "Hans Zimmer", "Yann Tiersen", "The Weeknd" };
        private readonly string[] durations = { "4:21", "5:16", "3:08", "4:35", "2:21", "3:20" };
        private int scrollOffset, dragStartY, dragStartOffset;
        private bool draggingScroll;
        public int ScrollOffset { get { return scrollOffset; } }
        public event EventHandler<CatalogCompositionEventArgs> PlayRequested;
        public CatalogBrowserControl() { DoubleBuffered = true; Cursor = Cursors.Hand; TabStop = true; AccessibleName = "Композиции каталога. Прокрутка колесом, стрелками или Page Down."; }
        private int Columns { get { return ClientSize.Width >= 950 ? 3 : 2; } }
        private int CardHeight { get { return ClientSize.Height < 240 ? 88 : Math.Max(116, Math.Min(156, (ClientSize.Height - 14) / 2)); } }
        private int ContentHeight { get { return ((names.Length + Columns - 1) / Columns) * (CardHeight + 14) - 14; } }
        private int MaximumScroll { get { return Math.Max(0, ContentHeight - ClientSize.Height); } }
        private Rectangle ScrollTrack { get { return new Rectangle(Math.Max(0, Width - 12), 4, 10, Math.Max(1, Height - 8)); } }
        private Rectangle ScrollThumb
        {
            get
            {
                Rectangle track = ScrollTrack;
                int height = Math.Min(track.Height, Math.Max(28, track.Height * Math.Max(1, Height) / Math.Max(1, ContentHeight)));
                int top = track.Top + (MaximumScroll == 0 ? 0 : (track.Height - height) * scrollOffset / MaximumScroll);
                return new Rectangle(track.X + 2, top, 6, height);
            }
        }
        private void ScrollTo(int value) { int next = Math.Max(0, Math.Min(MaximumScroll, value)); if (next != scrollOffset) { scrollOffset = next; Invalidate(); } }
        protected override void OnResize(EventArgs e)
        {
            base.OnResize(e);
            ScrollTo(scrollOffset); Invalidate();
        }
        private Rectangle Card(int index)
        { int columns = Columns, gap = 14, width = Math.Max(1, (ClientSize.Width - (MaximumScroll > 0 ? 20 : 0) - (columns - 1) * gap) / columns); return new Rectangle(index % columns * (width + gap), index / columns * (CardHeight + gap), width, CardHeight); }
        protected override void OnMouseWheel(MouseEventArgs e) { base.OnMouseWheel(e); ScrollTo(scrollOffset - e.Delta * 48 / 120); }
        protected override bool IsInputKey(Keys keyData)
        { Keys key = keyData & Keys.KeyCode; return key == Keys.Up || key == Keys.Down || key == Keys.PageUp || key == Keys.PageDown || key == Keys.Home || key == Keys.End || base.IsInputKey(keyData); }
        protected override void OnKeyDown(KeyEventArgs e)
        {
            base.OnKeyDown(e);
            if (e.KeyCode == Keys.Up) ScrollTo(scrollOffset - 48);
            else if (e.KeyCode == Keys.Down) ScrollTo(scrollOffset + 48);
            else if (e.KeyCode == Keys.PageUp) ScrollTo(scrollOffset - Height + 28);
            else if (e.KeyCode == Keys.PageDown) ScrollTo(scrollOffset + Height - 28);
            else if (e.KeyCode == Keys.Home) ScrollTo(0);
            else if (e.KeyCode == Keys.End) ScrollTo(MaximumScroll);
            else return;
            e.Handled = true; e.SuppressKeyPress = true;
        }
        protected override void OnMouseDown(MouseEventArgs e)
        {
            base.OnMouseDown(e); if (e.Button != MouseButtons.Left) return; Focus();
            if (MaximumScroll > 0 && e.X >= Width - 18)
            {
                if (!ScrollThumb.Contains(e.Location)) ScrollTo(scrollOffset + (e.Y < ScrollThumb.Top ? -Height + 28 : Height - 28));
                draggingScroll = true; dragStartY = e.Y; dragStartOffset = scrollOffset; Capture = true; return;
            }
            for (int i = 0; i < names.Length; i++) if (Card(i).Contains(new Point(e.X, e.Y + scrollOffset))) { if (PlayRequested != null) PlayRequested(this, new CatalogCompositionEventArgs(names[i], durations[i])); break; }
        }
        protected override void OnMouseMove(MouseEventArgs e)
        { base.OnMouseMove(e); if (draggingScroll) ScrollTo(dragStartOffset + (e.Y - dragStartY) * MaximumScroll / Math.Max(1, ScrollTrack.Height - ScrollThumb.Height)); }
        protected override void OnMouseUp(MouseEventArgs e) { base.OnMouseUp(e); if (e.Button == MouseButtons.Left) { draggingScroll = false; Capture = false; } }
        protected override void OnMouseCaptureChanged(EventArgs e) { base.OnMouseCaptureChanged(e); if (!Capture) draggingScroll = false; }
        protected override void OnPaint(PaintEventArgs e)
        {
            var g = e.Graphics; g.Clear(DesignTheme.Panel); g.SmoothingMode = SmoothingMode.AntiAlias;
            for (int i = 0; i < names.Length; i++)
            {
                var r = Card(i); r.Offset(0, -scrollOffset); if (r.Top >= Height) break; if (r.Bottom < 0) continue; Color accent = i % 2 == 0 ? DesignTheme.Accent : DesignTheme.AccentSecondary;
                using (var path = DesignTheme.Round(new RectangleF(r.X + 1, r.Y + 1, r.Width - 2, r.Height - 2), 13)) using (var fill = new LinearGradientBrush(r, Color.FromArgb(20, 36, 57), Color.FromArgb(24, 26, 49), 30f)) using (var pen = new Pen(Color.FromArgb(65, accent))) { g.FillPath(fill, path); g.DrawPath(pen, path); }
                bool compactCard = r.Height < 110;
                if (!compactCard) using (var pen = new Pen(Color.FromArgb(45, accent), 2))
                for (int n = 0; n < 8; n++) { float height = 8 + (float)(Math.Sin(n * 1.4 + i) + 1) * 10; g.DrawLine(pen, r.Right - 95 + n * 9, r.Y + 32 - height / 2, r.Right - 95 + n * 9, r.Y + 32 + height / 2); }
                ActivityVisual.Draw(g, new RectangleF(r.X + 17, r.Y + 16, 29, 29), PlaybackActivityStatus.Playing, i * .12);
                using (var title = DesignTheme.Medium(16)) using (var sub = DesignTheme.Regular(12))
                {
                    DesignTheme.TextAt(g, names[i], title, DesignTheme.Text, new Rectangle(r.X + (compactCard ? 58 : 18), r.Y + (compactCard ? 14 : 52), r.Width - (compactCard ? 76 : 40), 25));
                    DesignTheme.TextAt(g, artists[i] + "  ·  " + durations[i], sub, DesignTheme.Muted, new Rectangle(r.X + (compactCard ? 58 : 18), r.Y + (compactCard ? 42 : 78), r.Width - (compactCard ? 110 : 72), 22));
                    if (r.Height >= 135) DesignTheme.TextAt(g, "MIDI  /  Слушать", sub, accent, new Rectangle(r.X + 18, r.Bottom - 30, r.Width - 60, 22));
                }
                using (var pen = new Pen(accent, 1.4f)) g.DrawEllipse(pen, r.Right - 42, r.Bottom - 37, 25, 25);
                using (var b = new SolidBrush(accent)) g.FillPolygon(b, new[] { new Point(r.Right - 32, r.Bottom - 30), new Point(r.Right - 32, r.Bottom - 19), new Point(r.Right - 23, r.Bottom - 24) });
            }
            if (MaximumScroll > 0)
            {
                Rectangle track = ScrollTrack, thumb = ScrollThumb;
                DesignTheme.FillRound(g, Color.FromArgb(29, 42, 63), new RectangleF(track.X + 3, track.Y, 4, track.Height), 2);
                DesignTheme.FillGradient(g, thumb, DesignTheme.Accent, DesignTheme.AccentSecondary, 3, 90);
            }
        }
    }
}
