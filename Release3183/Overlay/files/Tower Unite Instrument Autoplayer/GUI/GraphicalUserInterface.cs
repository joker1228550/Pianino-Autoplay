using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Utilities;
//This is how to tell the form application to use the core
//You will need to use this if you want to make your own GUI
//vvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvv
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface : DarkUI.Forms.DarkForm
    {
        //A single UI session owns playback, cancellation and the final UI reset.
        Task playbackTask = Task.FromResult(0);
        CancellationTokenSource playbackCancellation;
        PlaybackStopSignal3175 managedPlaybackStop3175;
        CancellationTokenSource importCancellation;
        Task importTask = Task.FromResult(0);
        bool importBusy;
        volatile bool isClosing;
        bool closeReady;
        bool updatingHotkeys;
        volatile string lastPlaybackError;
        volatile bool lastPlaybackFocusLost3183;
        readonly CheckBox AutoMidiOctaveCheckBox = new CheckBox();
        readonly System.Windows.Forms.Timer editorParseTimer = new System.Windows.Forms.Timer { Interval = 180 };
        bool editorDirty;
        bool editorHasError;
        string editorErrorMessage;
        int documentGeneration;
        readonly CancellationTokenSource lifetimeCancellation = new CancellationTokenSource();
        CancellationTokenSource genreCoverCancellation;
        CancellationTokenSource mainCoverCancellation;
        bool bpmLookupBusy;
        bool apiKeyCheckBusy;

        //This is the hook for the key bindings, until I find a better solution
        GlobalKeyboardHook gkh = new GlobalKeyboardHook();

        //The key bind to start playing
        Keys startKey;
        //The key bind to stop playing
        Keys stopKey;

        //This variable is used to ignore changes to the note box when loading a saved file
        bool isLoading = false;

        //Tracks which characters in NoteTextBox are currently painted red for the "now playing"
        //highlight, so the previous highlight can be reset back to normal before a new one is
        //applied. -1/0 means nothing is currently highlighted.
        int highlightedStart = -1;
        int highlightedLength = 0;
        //Support coalescing: NotePlaying can fire far faster than the UI thread can actually
        //process a highlight update (each one does several native calls - see
        //HighlightPlayingNote), so for a long or fast song, queuing one BeginInvoke per note
        //without limit builds up a backlog the UI thread then has to work through even after
        //playback itself has stopped - that backlog, proportional to how many notes were played,
        //is what a stop-triggered freeze scaling with song length actually was.
        private readonly PlaybackUiDispatchGate highlightDispatch = new PlaybackUiDispatchGate(60);
        volatile int latestRequestedHighlightIndex = -1;
        //A RichTextBox's WM_SETREDRAW suppression (used in HighlightPlayingNote) isn't perfectly
        //leak-free for that particular control - at the note rate a fast/dense song can reach
        //(some of the faster imports calibrate down around 100ms between notes, or less), the
        //select/recolour/select cycle running essentially back-to-back reads as visible
        //flickering even with redraw suspended around each individual cycle. Capping how often the
        //highlight actually repaints keeps every cycle's own suppression intact while cutting how
        //many of those cycles happen per second - a person watching text scroll by can't
        //distinguish this from updating every single note anyway.
        //Incremented on every stop/clear - a queued callback checks its own captured generation
        //against this before doing any work, so anything still in the queue from before a stop
        //no-ops immediately instead of running (and scrolling/repainting) anyway.
        int playbackGeneration = 0;

        //True for the whole playlist session, including preparation and gaps.
        //Only the explicit previous/next buttons change its track.
        bool isPlaylistPlaying = false;
        //True while "play selection" has temporarily swapped in just the highlighted text for
        //playback - checked by IsAnythingPlaying so a regular Play click can't start a second,
        //conflicting playback while this is going on.
        bool isSelectionPlaying = false;
        //Where playlist entries are saved/loaded from - a "playlist" folder created next to the
        //executable the first time it's needed.
        static readonly string PlaylistFolder = System.IO.Path.Combine(Application.StartupPath, "playlist");
        //The title of whatever song is currently loaded, if it's known (set from a Virtual
        //Piano import's title, or a regular loaded file's name) - used so "Save to Playlist"
        //can name the file after the actual song instead of only ever using a timestamp.
        //Cleared when the notes are cleared, since it no longer refers to anything meaningful.
        string lastLoadedSongTitle = null;
        //Non-null exactly when the currently loaded song came from an existing playlist entry
        //(double-clicked, played as part of "Играть плейлист", or manually opened straight from
        //the playlist folder) and hasn't since been replaced by a fresh import/load - editing the
        //notes/tempo/delays of a song loaded this way and clicking "В плейлист" again should save
        //those changes back into this exact file, not create a numbered sibling of it. Cleared
        //wherever a genuinely different song gets loaded (see ApplyImportResult, LoadButton_Click)
        //but deliberately left alone by ordinary editing, since accumulating edits before saving
        //back is the entire point.
        string currentPlaylistEntryPath = null;
        //The most recently auto-applied normal delay (from a song import), if any hasn't
        //already been "consumed" by a manual correction - used so a manual edit to
        //NormalDelayBox right after an import can be recognised as a correction to that
        //specific suggestion, rather than an unrelated edit.
        int? lastSuggestedNormalDelayMs = null;

        /// <summary>
        /// This is the constructor for the GUI
        /// It is called when the GUI starts
        /// </summary>
        //A flat, modern light palette applied app-wide by ApplyModernTheme below - kept as named
        //constants rather than inline literals so the same exact colors are reused everywhere
        //(the accent border on a text box and the accent used for group box captions, for
        //instance, are the same value on purpose) instead of several near-identical hardcoded
        //ARGB triples that could quietly drift apart over future edits.
        private static readonly System.Drawing.Color ThemeBackColor = System.Drawing.Color.FromArgb(247, 248, 250);
        private static readonly System.Drawing.Color ThemePanelBackColor = System.Drawing.Color.White;
        private static readonly System.Drawing.Color ThemeTextColor = System.Drawing.Color.FromArgb(33, 37, 41);
        private static readonly System.Drawing.Color ThemeBorderColor = System.Drawing.Color.FromArgb(206, 212, 218);
        private static readonly System.Drawing.Color ThemeAccentColor = System.Drawing.Color.FromArgb(43, 108, 176);
        private static readonly System.Drawing.Color ThemeButtonHoverColor = System.Drawing.Color.FromArgb(233, 236, 239);
        private static System.Drawing.Font ThemeFont { get { return StudioTheme.BodyFont; } }

        /// <summary>
        /// Applies a flat, modern light theme app-wide (Segoe UI instead of the classic Microsoft
        /// Sans Serif default; flat, not sunken/3D, borders on inputs; a soft neutral background
        /// instead of the dated system gray) by walking the whole control tree once, recursively,
        /// rather than needing a line for each of the several hundred individual controls spread
        /// across every tab. Deliberately touches only visual properties (color, font, flat style)
        /// and never Location/Size/Anchor/Dock, so it can't disturb the pixel layout
        /// InitializeComponent and the various Layout*/SplitPanelsEvenly calls already establish.
        /// </summary>
        /// <summary>
        /// Applies a flat, modern light theme app-wide (Segoe UI instead of the classic Microsoft
        /// Sans Serif default; flat, not sunken/3D, borders on inputs; a soft neutral background
        /// instead of the dated system gray) by walking the whole control tree once, recursively,
        /// rather than needing a line for each of the several hundred individual controls spread
        /// across every tab. Deliberately touches only visual properties (color, font, flat style)
        /// and never Location/Size/Anchor/Dock, so it can't disturb the pixel layout
        /// InitializeComponent and the various Layout*/SplitPanelsEvenly calls already establish.
        /// Static (not tied to any one form's instance state) so MidiTrackPickerForm's own
        /// constructor can call this exact same theme rather than needing its own copy.
        /// </summary>
        internal static void ApplyModernTheme(Control root)
        {
            StudioTheme.Apply(root);
        }

        public GraphicalUserInterface()
        {
            // Buffer this owned window before its first paint; native children
            // retain their own painting and input styles.
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint
                | ControlStyles.OptimizedDoubleBuffer, true);
            Properties.Settings.Default.RestorePreviousUserSettings();
            ReadStudioLayoutPreference();
            InitializeComponent();
            InitializeNotationViews();
            NormalDelayBox.Maximum = FastDelayBox.Maximum = 3600000;
            SingleKeyHoldBox.Maximum = ChordDelayBox.Maximum = BurstGapBox.Maximum = 10000;
            ChordDelayBox.Minimum = 0;
            MaxNotesBox.Maximum = 128;
            CustomDelayTimeBox.Minimum = 0;
            CustomDelayTimeBox.Maximum = 3600000;
            ApplyModernTheme(this);
            //Applied after the blanket theme above specifically overwrote it - the Designer's own
            //red is what makes an actual error still read as one instead of blending into every
            //other label's now-identical neutral color.
            ErrorLabel.ForeColor = StudioTheme.Error;

            //Play/Stop are this program's two most central actions and already have a
            //near-universal color convention (green = go, red = stop) - called out from the
            //otherwise-neutral flat theme above for exactly those two buttons, rather than
            //recoloring every button individually and losing that convention's whole point.
            PlayButton.BackColor = System.Drawing.Color.FromArgb(40, 167, 69);
            PlayButton.ForeColor = System.Drawing.Color.White;
            PlayButton.FlatAppearance.BorderColor = System.Drawing.Color.FromArgb(30, 126, 52);
            StopButton.BackColor = System.Drawing.Color.FromArgb(220, 53, 69);
            StopButton.ForeColor = System.Drawing.Color.White;
            StopButton.FlatAppearance.BorderColor = System.Drawing.Color.FromArgb(176, 42, 55);

            ErrorLabel.Hide();
            VersionLabel.Text = "Версия: " + GetType().Assembly.GetName().Version.ToString(3) + " · клавиатура и предпросмотр";
            Autoplayer.SongWasInteruptedByException += ExceptionHandler;
            Autoplayer.NotePlaying += OnNotePlaying;

            //Subscribe the method "GKS_KeyDown" to the KeyDown event of the GlobalKeyboardHook
            gkh.KeyDown += new KeyEventHandler(GKS_KeyDown);

            //This converts the text from the keybind settings window to actual keys
            //Then we add them to the global hook (This is done so the keypresses will be detected when the application is not in focus)
            RestoreHotkeys();
            StartKeyTextBox.ReadOnly = true;
            StopKeyTextBox.ReadOnly = true;
            StartKeyTextBox.KeyDown += (s, e) => CaptureHotkey(e, true);
            StopKeyTextBox.KeyDown += (s, e) => CaptureHotkey(e, false);
            toolTip1.SetToolTip(StartKeyTextBox, "Нажмите на поле и нажмите одну клавишу запуска.");
            toolTip1.SetToolTip(StopKeyTextBox, "Нажмите на поле и нажмите одну клавишу остановки.");

            //Populate the Song Selection tab's genre list.
            foreach (VirtualPianoGenre genre in VirtualPianoImporter.GetKnownGenres())
            {
                GenreComboBox.Items.Add(genre);
            }
            if (GenreComboBox.Items.Count > 0)
            {
                GenreComboBox.SelectedIndex = 0;
            }

            VPPasteDifficultyBox.Items.AddRange(new object[] { "Super Easy", "Easy", "Intermediate", "Expert" });
            VPPasteDifficultyBox.SelectedIndex = 1;

            GetSongBpmApiKeyBox.Text = Properties.Settings.Default.GetSongBpmApiKey;

            //Restore the timing settings that aren't part of the older SaveSong file format.
            // A previous correction must never change the source tempo of a new MIDI.
            SpeedMultiplierBox.Value = 1m;
            SingleKeyHoldBox.Value = ClampToNumericRange(Properties.Settings.Default.SingleKeyHoldMs, SingleKeyHoldBox);
            ChordDelayBox.Value = ClampToNumericRange(Properties.Settings.Default.ChordInternalDelayMs, ChordDelayBox);
            MaxNotesBox.Value = ClampToNumericRange(Properties.Settings.Default.MaxNotesPerBurst, MaxNotesBox);
            BurstGapBox.Value = ClampToNumericRange(Properties.Settings.Default.BurstGapMs, BurstGapBox);
            Autoplayer.SingleKeyHoldMs = (int)SingleKeyHoldBox.Value;
            Autoplayer.ChordInternalDelayMs = (int)ChordDelayBox.Value;
            Autoplayer.MaxNotesPerBurst = (int)MaxNotesBox.Value;
            Autoplayer.BurstGapMs = (int)BurstGapBox.Value;

            bool sessionRestored = false;
            string lastSessionPath = GetLastSessionPath();
            string portableSessionPath = System.IO.Path.Combine(Application.StartupPath, "lastsession.autoplay");
            string restorePath = System.IO.File.Exists(lastSessionPath) ? lastSessionPath : portableSessionPath;
            if (System.IO.File.Exists(restorePath))
            {
                try
                {
                    isLoading = true;
                    Autoplayer.LoadSong(restorePath);
                    UpdateEverything();
                    sessionRestored = true;
                }
                catch (Exception error) { SetPlaylistStatus("Последний сеанс не загружен: " + error.Message, true); }
                finally { isLoading = false; }
            }
            if (!sessionRestored)
            {
                isLoading = true;
                Autoplayer.ReplaceSongFromString("");
                VirtualPianoImporter.RegisterPauseDelays();
                UpdateEverything();
                isLoading = false;
            }

            isLoading = false;
            UpdateDelayListBox();
            UpdateCustomNoteListBox();
            LoopCheckBox.Checked = Properties.Settings.Default.LoopEnabled;
            ApplyTempoToCustomizationCheckBox.Checked = Properties.Settings.Default.ApplyTempoToCustomization;
            foreach (char pauseChar in Properties.Settings.Default.CustomizedPauseCharacters ?? "")
                if (Autoplayer.CheckDelayExists(pauseChar)) manuallyCustomizedPauseChars.Add(pauseChar);
            lastLoadedSongTitle = sessionRestored ? Properties.Settings.Default.LastSongTitle : null;
            SetCurrentPlaylistSource(sessionRestored ? Properties.Settings.Default.LastSongSource : null,
                sessionRestored ? Properties.Settings.Default.LastSongSourceKind : null);
            string storedPlaylistPath = Properties.Settings.Default.CurrentPlaylistEntryPath;
            if (sessionRestored && IsPlaylistEntryPath(storedPlaylistPath)) currentPlaylistEntryPath = storedPlaylistPath;
            AutoMidiOctaveCheckBox.Name = "AutoMidiOctaveCheckBox";
            AutoMidiOctaveCheckBox.Text = "Октава автоматически";
            AutoMidiOctaveCheckBox.AutoSize = true;
            AutoMidiOctaveCheckBox.Checked = Properties.Settings.Default.AutoMidiOctave;
            AutoMidiOctaveCheckBox.CheckedChanged += (s, e) => MidiOctaveOffsetBox.Enabled = !AutoMidiOctaveCheckBox.Checked && !IsDocumentBusy();
            VirtualPianoTabPage.Controls.Add(AutoMidiOctaveCheckBox);
            MidiOctaveOffsetBox.Value = ClampToNumericRange(Properties.Settings.Default.MidiOctaveOffset, MidiOctaveOffsetBox);
            MidiOctaveOffsetBox.Enabled = !AutoMidiOctaveCheckBox.Checked;
            editorParseTimer.Tick += (s, e) => { editorParseTimer.Stop(); BeginEditorPreparation(); };
            InitializeStudioTransportContext();
            tabControl1.SelectedIndexChanged += StudioTabSelectionChanged;
            FormClosing += GraphicalUserInterface_FormClosing;

            RefreshPlaylistSongsList();

            //These pairs sit side by side and should each grow to fill their share of the
            //available width as the window resizes - plain Anchor properties can pin a control
            //to an edge or stretch it across its whole parent, but there's no Anchor combination
            //that splits newly-available space evenly between two separate controls, so this is
            //done by hand on every resize instead. Each pair's own Anchor is set to Top|Bottom
            //only (no Left/Right) in the Designer, leaving X position and width entirely to this.
            groupBox2.Anchor = AnchorStyles.Top | AnchorStyles.Bottom;
            groupBox3.Anchor = AnchorStyles.Top | AnchorStyles.Bottom;
            CustomizeTabButton.Resize += (s, e) => SplitPanelsEvenly(CustomizeTabButton, groupBox2, groupBox3, 6, 0);
            SplitPanelsEvenly(CustomizeTabButton, groupBox2, groupBox3, 6, 0);

            groupBox1.Resize += (s, e) => LayoutMainTabBottomArea();
            LayoutMainTabBottomArea();

            VirtualPianoTabPage.Resize += (s, e) => LayoutVirtualPianoTab();
            LayoutVirtualPianoTab();

            genreArtistGroup.Anchor = AnchorStyles.Top | AnchorStyles.Bottom | AnchorStyles.Left;
            genreSongGroup.Anchor = AnchorStyles.Top | AnchorStyles.Bottom;
            GenreTabPage.Resize += (s, e) => SplitPanelsEvenly(GenreTabPage, genreArtistGroup, genreSongGroup, 8, 8);
            SplitPanelsEvenly(GenreTabPage, genreArtistGroup, genreSongGroup, 8, 8);
            InitializePlaybackOptions();
            InitializeStudioLayout();
            InitializeOnlineCatalog();
            InitializeWorkbench();
            InitializeMetadata39();
            InitializeStudioHistory39();
            InitializeStudioPreview3130();
            InitializeLastGame3130();
            InitializeGamePause31710();
            InitializeManualPiano31710();
            InitializeManualOverlay31710();
            Disposed += (sender, args) => { DisposeManualOverlay31710(); DisposeManualPiano31710(); };
            ApplyStudioDensity39();
            Disposed += (sender, args) => DisposePlaylistResources();
            RefreshDocumentModeControls();
            MainSongMetaLabel.Text = lastLoadedSongTitle ?? "Композиция не выбрана";
            string draft = Properties.Settings.Default.DraftNotation;
            if (!string.IsNullOrEmpty(draft))
            {
                isLoading = true;
                SetNotationViewText(NoteTextBox, draft);
                SetNotationViewText(PianoOnlineNoteTextBox, draft);
                isLoading = false;
                editorDirty = true;
                editorParseTimer.Start();
            }
            SetDocumentBusyControls();
            if (!string.IsNullOrEmpty(Properties.Settings.Default.MigrationWarning))
                SetPlaylistStatus(Properties.Settings.Default.MigrationWarning, true);
            InitializeAutomaticUpdates();
            InitializeStudioPresentation3150();
            InitializeNeonStudio3180();
            InitializeOnlineCatalogCards3180();
        }

        /// <summary>
        /// Resizes two side-by-side controls to each fill half of the container's available
        /// width (minus margin on each outer edge and gap between them), keeping each control's
        /// existing Y position and height untouched. Called once up front and again on every
        /// resize of the given container.
        /// </summary>
        private void SplitPanelsEvenly(Control container, Control left, Control right, int gap, int margin)
        {
            if (studioLayoutReady) return;
            int totalWidth = container.ClientSize.Width - margin * 2 - gap;
            if (totalWidth < 100)
                return; //Avoid nonsensical sizes while minimized or mid-layout.

            int leftWidth = totalWidth / 2;
            int rightWidth = totalWidth - leftWidth;

            left.Location = new System.Drawing.Point(margin, left.Location.Y);
            left.Width = leftWidth;
            right.Location = new System.Drawing.Point(left.Right + gap, right.Location.Y);
            right.Width = rightWidth;
        }

        /// <summary>
        /// Positions everything below NoteTextBox on the Main tab explicitly, in code, rather
        /// than through Anchor properties - NoteTextBox itself still uses Anchor (Top+Bottom) to
        /// stretch with the window, but the button row, playlist controls, and loop checkbox
        /// below it are repositioned here, directly, every time groupBox1 resizes. Multiple
        /// rounds of hand-checking the Anchor "distance from parent's bottom edge" arithmetic
        /// for this specific combination (a Top+Bottom-anchored control growing alongside several
        /// Bottom-only-anchored siblings) produced numbers that didn't match the actual observed
        /// overlap, which means that arithmetic can't currently be trusted here - explicit,
        /// directly-computed positions remove that uncertainty entirely.
        /// </summary>
        /// <summary>
        /// Positions vpGroupPaste and VPStatusLabel on the Virtual Piano tab explicitly, in code -
        /// same fix as LayoutMainTabBottomArea, for the same underlying reason: a Top+Bottom
        /// anchored box growing alongside a Bottom-only anchored sibling kept producing overlaps
        /// that didn't match what the Anchor "distance from parent's edge" arithmetic predicted
        /// by hand, so this removes that arithmetic from the equation entirely.
        /// </summary>
        private void LayoutVirtualPianoTab()
        {
            if (studioLayoutReady) return;
            const int gapAfterPasteGroup = 6;
            const int minPasteGroupHeight = 60;

            int available = VirtualPianoTabPage.ClientSize.Height;
            int statusLabelHeight = VPStatusLabel.Height;

            int pasteGroupBottom = Math.Max(
                vpGroupPaste.Top + minPasteGroupHeight,
                available - gapAfterPasteGroup - statusLabelHeight - gapAfterPasteGroup);
            vpGroupPaste.Height = pasteGroupBottom - vpGroupPaste.Top;

            VPStatusLabel.Top = pasteGroupBottom + gapAfterPasteGroup;

            //Difficulty row (label, dropdown, "Преобразовать" button) - originally Right-anchored
            //to float near the group's right edge as the window grows, but that Anchor math kept
            //producing positions that overlapped VPPasteTextBox's own fixed-width right edge at
            //some sizes (the "Сложность:" clipping). Computed explicitly here instead: same
            //"distance from the group's right edge" as before when there's room, with a hard
            //floor that can never overlap VPPasteTextBox regardless of window width.
            int groupWidth = vpGroupPaste.Width;
            int minRowLeft = VPPasteTextBox.Left + VPPasteTextBox.Width + 6;

            pasteDifficultyLabel.Left = Math.Max(minRowLeft, groupWidth - 340);
            VPPasteDifficultyBox.Left = Math.Max(
                pasteDifficultyLabel.Left + pasteDifficultyLabel.Width + 5, groupWidth - 280);
            VPPasteLoadButton.Left = Math.Max(
                VPPasteDifficultyBox.Left + VPPasteDifficultyBox.Width + 5, groupWidth - 184);
        }

        private void LayoutMainTabBottomArea()
        {
            if (studioLayoutReady) return;
            //These match the vertical gaps between each control and whatever is directly above
            //it in the original design-time layout (Note box bottom 224 -> buttons top 228 is a
            //4px gap; buttons bottom 251 -> playlist row top 254 is a 3px gap; label bottom 267 ->
            //listbox top 270 is a 3px gap) - preserved here as explicit constants instead of
            //asking the Anchor system to reproduce them.
            const int gapAfterNoteBox = 4;
            const int gapAfterButtonRow = 3;
            const int gapAfterPlaylistLabel = 3;
            const int minNoteBoxHeight = 80;

            int buttonRowHeight = PlaySelectionButton.Height;
            int playlistLabelHeight = PlaylistSongsLabel.Height;
            int listBoxHeight = PlaylistSongsListBox.Height;

            int reservedBelowNoteBox = gapAfterNoteBox + buttonRowHeight + gapAfterButtonRow
                + playlistLabelHeight + gapAfterPlaylistLabel + listBoxHeight;

            int available = groupBox1.ClientSize.Height;
            int noteBoxBottom = Math.Max(NoteTextBox.Top + minNoteBoxHeight, available - reservedBelowNoteBox);
            NoteTextBox.Height = noteBoxBottom - NoteTextBox.Top;

            int y = noteBoxBottom + gapAfterNoteBox;
            PlaySelectionButton.Top = y;
            SaveToPlaylistButton.Top = y;
            PlayPlaylistButton.Top = y;

            y += buttonRowHeight + gapAfterButtonRow;
            PlaylistSongsLabel.Top = y;
            PlaylistStatusLabel.Top = y;

            y += playlistLabelHeight + gapAfterPlaylistLabel;
            PlaylistSongsListBox.Top = y;

            //Placed on the button row, to the right of "Играть плейлист" - there's open space
            //there regardless of window width, unlike squeezing it into the narrow playlist-label
            //row (where it ended up overlapping PlaylistStatusLabel's own text) or leaving it at a
            //fixed X near the right-side button column (where it ended up overlapping those
            //buttons instead, depending on window size). This spot doesn't move at all, so it
            //can't drift into anything.
            LoopCheckBox.Left = PlayPlaylistButton.Left + PlayPlaylistButton.Width + 10;
            LoopCheckBox.Top = PlayPlaylistButton.Top + (buttonRowHeight - LoopCheckBox.Height) / 2;
        }

        /// <summary>
        /// This method handles the key bind presses
        /// NOTE: This might trigger anti-virus software
        /// as this is a popular method used in keyloggers
        /// </summary>
        private void GKS_KeyDown(object sender, KeyEventArgs e)
        {
            IntPtr requestedTarget;
            int generation;
            StudioShortcutStopRequest3123 stopRequest = null;
            if (Thread.CurrentThread.ManagedThreadId == studioUiThreadId)
            {
                if (!CanRouteStudioShortcut(e.KeyCode, PlaybackWindows.ForegroundWindow, out requestedTarget)) return;
                generation = studioShortcutGeneration;
                if (e.KeyCode == stopKey) stopRequest = CaptureStudioShortcutStopRequest3123();
            }
            else if (!CanRouteBackgroundStudioShortcut(e.KeyCode,
                e is GlobalKeyboardHook.ShortcutKeyEventArgs physical ? physical.PhysicalModifiersDown : gkh.PhysicalModifiersDown,
                out requestedTarget, out generation, out stopRequest,
                e is GlobalKeyboardHook.ShortcutKeyEventArgs physicalOther ? physicalOther.PhysicalOtherModifiersDown : gkh.PhysicalOtherModifiersDown)) return;
            Keys key = e.KeyCode;
            if (generation != Volatile.Read(ref studioShortcutGeneration)) return;
            object pauseOwner31710 = key == pauseKey ? CapturePauseOwner31710() : null;
            var pauseEngine31710 = pauseOwner31710 as PlaybackEngine;
            bool pauseRequestedImmediately31710 = pauseEngine31710 != null && !pauseEngine31710.IsPaused31710
                && pauseEngine31710.RequestPause31710();
            if (stopRequest != null) studioShortcutOrder3123.RecordStop();
            long acceptedStartEpoch = studioShortcutOrder3123.CaptureStart();
            e.Handled = true;
            // Signal only this accepted session without waiting for the WinForms
            // queue. CTS callbacks run on a worker, never inside the native hook.
            stopRequest?.Queue();
            try { BeginInvoke((MethodInvoker)(async () =>
            {
                // A native key can be queued just before a tab or foreground switch.
                // Recheck both at dispatch; the queued callback never restores Studio.
                IntPtr currentTarget;
                if (generation != studioShortcutGeneration
                    || !CanRouteStudioShortcut(key, PlaybackWindows.ForegroundWindow, out currentTarget)
                    || currentTarget != requestedTarget) return;
                try
                {
                    if (key == stopKey)
                    {
                        // A previous session can finish and a new one can start
                        // on the same Studio page before this UI message runs.
                        if (stopRequest == null || !stopRequest.Matches(playbackCancellation,
                            targetSelectionCancellation, audioCalibrationCancellation39, ManualPianoCancellation31710,
                            localPreviewCancellation, songRecognitionPreviewCancellation3170)) return;
                        await StopStudioPlaybackWithCause3175Async(PlaybackStopCause3175.Shortcut);
                    }
                    else if (key == pauseKey)
                    {
                        if (!ReferenceEquals(pauseOwner31710, CapturePauseOwner31710())) return;
                        if (pauseRequestedImmediately31710) RefreshGamePauseControls31710();
                        else await ToggleActivePause31710Async(pauseOwner31710);
                    }
                    else if (studioShortcutOrder3123.IsCurrent(acceptedStartEpoch) && !IsDocumentBusy())
                    {
                        IntPtr startTarget = requestedTarget;
                        if (neonDestination3180 != null && neonDestination3180.SelectedIndex == 0)
                        {
                            // F2 may be pressed while Studio itself is foreground.
                            // Keep the explicit game identity instead of turning
                            // that zero foreground target into a free countdown.
                            if (!IsSelectedKeyboardTargetValid())
                            {
                                SetPlaylistStatus("Сначала выберите игру: нажмите «Выбрать окно» в Студии.", false);
                                return;
                            }
                            if (startTarget == IntPtr.Zero) startTarget = selectedKeyboardTarget;
                        }
                        await StartNeonPlaybackWithOrder3180Async(acceptedStartEpoch, startTarget);
                    }
                }
                catch (Exception error)
                { if (!isClosing && !IsDisposed) SetPlaylistStatus("Не удалось выполнить команду студии: " + error.Message, true); }
            })); }
            catch (InvalidOperationException) { }
        }

        /// <summary>
        /// This method will run all the update methods.
        /// </summary>
        public void UpdateEverything()
        {
            bool previousLoading = isLoading;
            isLoading = true;
            try
            {
                UpdateNoteBox();
                UpdateDelayListBox();
                UpdateCustomNoteListBox();
                BindTimingNumeric3180(NormalDelayBox, Autoplayer.DelayAtNormalSpeed);
                BindTimingNumeric3180(FastDelayBox, Autoplayer.DelayAtFastSpeed);
                BindTimingNumeric3180(SingleKeyHoldBox, Autoplayer.SingleKeyHoldMs);
                BindTimingNumeric3180(ChordDelayBox, Autoplayer.ChordInternalDelayMs);
                BindTimingNumeric3180(MaxNotesBox, Autoplayer.MaxNotesPerBurst);
                BindTimingNumeric3180(BurstGapBox, Autoplayer.BurstGapMs);
                editorHasError = false;
            }
            finally { isLoading = previousLoading; }
            RefreshDocumentModeControls();
            RefreshWorkbenchPosition();
        }
        /// <summary>
        /// This method updates the DelayListBox with all delays from the Delays list in the main program
        /// Each custom delay has its own line
        /// </summary>
        public void UpdateDelayListBox()
        {
            DelayListBox.Items.Clear();
            foreach (Delay delay in Autoplayer.Delays)
            {
                //Adding the Delay object itself (rather than a formatted string) is what makes
                //clicking an entry meaningful - DelayListBox_SelectedIndexChanged can read the
                //selected item's own Character/Time straight back out, instead of the list being
                //just an unselectable block of text with no link back to the underlying data.
                DelayListBox.Items.Add(delay);
            }
        }
        /// <summary>
        /// This method updates the CustomNotesListBox with all notes from the CustomNotes list in the main program
        /// Each custom note has its own line
        /// </summary>
        public void UpdateCustomNoteListBox()
        {
            CustomNoteListBox.Items.Clear();
            foreach (Note note in Autoplayer.CustomNotes.Keys)
            {
                Note newNote;
                Autoplayer.CustomNotes.TryGetValue(note, out newNote);
                CustomNoteListBox.Items.Add(new CustomNoteMapping { FromChar = note.Character, ToChar = newNote.Character });
            }
        }
        /// <summary>
        /// This method updates the NoteTextBox with all notes from the Song list in the main program
        /// </summary>
        public void UpdateNoteBox()
        {
            CancelEditorPreparation();
            ReleaseStaleStudioOverview39(Autoplayer.CurrentDocumentRevision);
            bool previousLoading = isLoading;
            isLoading = true;
            try
            {
                string notation = Autoplayer.CurrentNotation;
                SetNotationViewText(NoteTextBox, notation);
                SetNotationViewText(PianoOnlineNoteTextBox, notation);
                highlightedStart = pianoOnlineHighlightedStart = -1;
                highlightedLength = pianoOnlineHighlightedLength = 0;
                editorDirty = false;
                editorHasError = false;
                editorParseTimer.Stop();
                if (!IsDocumentBusy() && tabControl1.SelectedTab == PianoOnlineTabPage) ResetPianoMonitor();
            }
            finally { isLoading = previousLoading; }
        }
        /// <summary>
        /// This method makes or remakes the song by clearing all notes and adding the ones from NoteTextBox
        /// </summary>
        private void MakeSong()
        {
            if (isLoading || IsDocumentBusy()) return;
            CancelEditorPreparation();
            if (Autoplayer.IsTimedSong)
            {
                UpdateNoteBox();
                SetPlaylistStatus("MIDI-нотация защищена. Для изменения текста выберите «В ручную нотацию».", false);
                return;
            }
            try
            {
                Autoplayer.ReplaceSongFromString(GetNotationViewSource(NoteTextBox));
                editorDirty = false;
                editorHasError = false;
                editorErrorMessage = null;
                ErrorLabel.Hide();
                documentGeneration++;
                SetNotationViewText(PianoOnlineNoteTextBox, GetNotationViewSource(NoteTextBox));
                PianoKeyboardPreview.ClearActiveKeys();
                if (tabControl1.SelectedTab == PianoOnlineTabPage) ResetPianoMonitor();
            }
            catch (Exception error)
            {
                editorHasError = true;
                editorErrorMessage = error.Message;
                ErrorLabel.Text = "Ноты не применены: " + error.Message;
                ErrorLabel.Show();
            }
            SetDocumentBusyControls();
        }
        
        /// <summary>
        /// This method disables the play button so the user cannot press it
        /// </summary>
        private void DisablePlayButton()
        {
            PlayButton.Enabled = false;
        }
        /// <summary>
        /// This method enables the play button and makes it interactable.
        /// This can be called from the background playback thread (via SongFinishedPlaying/
        /// SongWasStopped) as well as the UI thread (via AddingNoteFinished), so it needs the
        /// same cross-thread marshaling as EnableClearButton below.
        /// </summary>
        private void EnablePlayButton()
        {
            PostToUi(SetDocumentBusyControls);
        }

        /// <summary>
        /// Unlocks the notes textbox and clears any red "now playing" highlight left over from
        /// the song that just finished or was stopped. Uses BeginInvoke (non-blocking) rather than
        /// a synchronous Invoke - nothing here needs the background playback thread to wait for
        /// this UI update to actually finish before it moves on and wraps up.
        /// </summary>
        private void ClearNoteHighlight()
        {
            PostToUi(ClearNoteHighlightOnUiThread);
        }

        private void ClearNoteHighlightOnUiThread()
        {
            playbackGeneration++;
            ResetPianoMonitor();
            NoteTextBox.ReadOnly = IsDocumentBusy() || Autoplayer.IsTimedSong;
            if (highlightedLength > 0 && highlightedStart + highlightedLength <= NoteTextBox.TextLength)
            {
                NoteTextBox.Select(highlightedStart, highlightedLength);
                NoteTextBox.SelectionColor = NoteTextBox.ForeColor;
                NoteTextBox.Select(0, 0);
            }
            highlightedStart = -1;
            highlightedLength = 0;

            if (pianoOnlineHighlightedLength > 0
                && pianoOnlineHighlightedStart + pianoOnlineHighlightedLength <= PianoOnlineNoteTextBox.TextLength)
            {
                PianoOnlineNoteTextBox.Select(pianoOnlineHighlightedStart, pianoOnlineHighlightedLength);
                PianoOnlineNoteTextBox.SelectionColor = PianoOnlineNoteTextBox.ForeColor;
                PianoOnlineNoteTextBox.Select(0, 0);
            }
            pianoOnlineHighlightedStart = -1;
            pianoOnlineHighlightedLength = 0;
            PianoKeyboardPreview.ClearActiveKeys();

        }

        /// <summary>
        /// This is called from Autoplayer's background playback thread, once for every note,
        /// right before it plays - so it deliberately uses BeginInvoke (fire-and-forget) rather
        /// than Invoke. Invoke would block the playback thread until the UI thread gets round to
        /// processing it, and with this firing on every single note that delay would accumulate
        /// across the whole song, drifting the actual playback timing away from what's configured.
        /// </summary>
        private void OnNotePlaying(int songIndex)
        {
            if (!studioNotationHighlightEnabled || temporaryDocumentPlaying || isClosing || !NoteTextBox.IsHandleCreated || NoteTextBox.IsDisposed)
                return;

            latestRequestedHighlightIndex = songIndex;
            // Bound the producer as well as drawing. Throttling only inside the
            // callback still posts one native message per note on a fast UI.
            if (!highlightDispatch.TryQueue(Environment.TickCount)) return;
            QueueNoteHighlight();
        }

        private void QueueNoteHighlight()
        {
            // Keep the captured callback in a separate method so a rejected
            // high-frequency notification allocates neither delegate nor closure.
            int capturedGeneration = Volatile.Read(ref playbackGeneration);

            try { NoteTextBox.BeginInvoke((MethodInvoker)delegate ()
            {
                highlightDispatch.Complete(Environment.TickCount);
                if (isClosing || IsDisposed || capturedGeneration != playbackGeneration)
                    return; //Stopped/cleared since this was queued - stale, do nothing.

                if (WindowState == FormWindowState.Minimized) return;
                if (tabControl1.SelectedTab == MainTabPage)
                    HighlightPlayingNote(latestRequestedHighlightIndex);
                else if (tabControl1.SelectedTab == PianoOnlineTabPage)
                {
                    int index = latestRequestedHighlightIndex;
                    if (index >= 0 && index < Autoplayer.SongEntryStart.Count && index < Autoplayer.SongEntryLength.Count)
                        MirrorHighlightToPianoOnlineTab(Autoplayer.SongEntryStart[index], Autoplayer.SongEntryLength[index]);
                    UpdatePianoKeyboardPreview(index);
                }
            }); }
            catch (InvalidOperationException) { highlightDispatch.CancelPending(); }
        }

        private void HighlightPlayingNote(int songIndex)
        {
            if (tabControl1.SelectedTab != MainTabPage || WindowState == FormWindowState.Minimized) return;
            if (songIndex < 0 || songIndex >= Autoplayer.SongEntryStart.Count || songIndex >= Autoplayer.SongEntryLength.Count)
                return;

            int start = Autoplayer.SongEntryStart[songIndex];
            int length = Autoplayer.SongEntryLength[songIndex];
            MapNotationRange(NoteTextBox, ref start, ref length);

            //Suspending redraw for the whole select/colour/select sequence below avoids the
            //text box visibly flickering through its intermediate states (old highlight still
            //selected, colour not yet reapplied, etc.) on every single note.
            NativeMethods.SendMessage(NoteTextBox.TextHandle, NativeMethods.WM_SETREDRAW, false, 0);
            try
            {
                //Reset the previously highlighted range back to the box's normal text colour.
                if (highlightedLength > 0 && highlightedStart + highlightedLength <= NoteTextBox.TextLength)
                {
                    NoteTextBox.Select(highlightedStart, highlightedLength);
                    NoteTextBox.SelectionColor = NoteTextBox.ForeColor;
                }

                int collapseTo = 0;

                //The text can only have changed since this song was parsed if something went wrong
                //elsewhere, but check bounds defensively anyway rather than risk an exception on the
                //playback thread's UI callback.
                if (start >= 0 && length > 0 && start + length <= NoteTextBox.TextLength)
                {
                    NoteTextBox.Select(start, length);
                    NoteTextBox.SelectionColor = StudioTheme.Accent;

                    //Only actually scroll if the highlighted note has landed outside what's
                    //currently visible - ScrollToCaret() repositions the view on every call
                    //regardless of whether anything was off-screen, which is what was causing a
                    //visible jump/snap on every single note even while playing through a line
                    //that was already fully in view.
                    bool outsideView = !NoteTextBox.IsCharacterVisible(start);
                    if (outsideView)
                    {
                        NoteTextBox.ScrollToCaret();
                    }

                    highlightedStart = start;
                    highlightedLength = length;
                    collapseTo = start + length;
                }
                else
                {
                    highlightedStart = -1;
                    highlightedLength = 0;
                }

                //Collapse the selection so only the text colour changes - it shouldn't look like
                //a dragged/selected block of text.
                NoteTextBox.Select(collapseTo, 0);
                NoteTextBox.SelectionColor = NoteTextBox.ForeColor;
            }
            finally
            {
                NativeMethods.SendMessage(NoteTextBox.TextHandle, NativeMethods.WM_SETREDRAW, true, 0);
                NoteTextBox.Invalidate();
            }

        }

        //Tracks the same highlighted range as highlightedStart/highlightedLength above, just for
        //PianoOnlineNoteTextBox - a separate pair since the two boxes' WM_SETREDRAW suspension
        //above runs (and can finish) independently of one another.
        int pianoOnlineHighlightedStart = -1;
        int pianoOnlineHighlightedLength = 0;

        /// <summary>
        /// Repeats the exact same select/colour/collapse steps HighlightPlayingNote just did for
        /// NoteTextBox, onto its read-only mirror on the Пианино онлайн tab - the two always hold
        /// identical text (see UpdateNoteBox), so the same start/length applies to both.
        /// </summary>
        private void MirrorHighlightToPianoOnlineTab(int start, int length)
        {
            if (tabControl1.SelectedTab != PianoOnlineTabPage || WindowState == FormWindowState.Minimized) return;
            MapNotationRange(PianoOnlineNoteTextBox, ref start, ref length);
            NativeMethods.SendMessage(PianoOnlineNoteTextBox.TextHandle, NativeMethods.WM_SETREDRAW, false, 0);
            try
            {
                if (pianoOnlineHighlightedLength > 0
                    && pianoOnlineHighlightedStart + pianoOnlineHighlightedLength <= PianoOnlineNoteTextBox.TextLength)
                {
                    PianoOnlineNoteTextBox.Select(pianoOnlineHighlightedStart, pianoOnlineHighlightedLength);
                    PianoOnlineNoteTextBox.SelectionColor = PianoOnlineNoteTextBox.ForeColor;
                }

                int collapseTo = 0;
                if (start >= 0 && length > 0 && start + length <= PianoOnlineNoteTextBox.TextLength)
                {
                    PianoOnlineNoteTextBox.Select(start, length);
                    PianoOnlineNoteTextBox.SelectionColor = StudioTheme.Accent;

                    bool outsideView = !PianoOnlineNoteTextBox.IsCharacterVisible(start);
                    if (outsideView)
                    {
                        PianoOnlineNoteTextBox.ScrollToCaret();
                    }

                    pianoOnlineHighlightedStart = start;
                    pianoOnlineHighlightedLength = length;
                    collapseTo = start + length;
                }
                else
                {
                    pianoOnlineHighlightedStart = -1;
                    pianoOnlineHighlightedLength = 0;
                }

                PianoOnlineNoteTextBox.Select(collapseTo, 0);
                PianoOnlineNoteTextBox.SelectionColor = PianoOnlineNoteTextBox.ForeColor;
            }
            finally
            {
                NativeMethods.SendMessage(PianoOnlineNoteTextBox.TextHandle, NativeMethods.WM_SETREDRAW, true, 0);
                PianoOnlineNoteTextBox.Invalidate();
            }
        }

        //Built once from Autoplayer.VirtualDictionary/PianoKeyboardControl.Keys - maps a
        //VirtualKeyCode back to which of the 36 keys PianoKeyboardPreview actually draws, so
        //UpdatePianoKeyboardPreview below can go from "this Note presses VK_Q" to "highlight the
        //'q' key" without caring whether the note's own Character was 'q', 'Q', or (for the
        //ten AlwaysHighNotes symbols) something else again like '¤'.
        private static readonly Dictionary<WindowsInput.Native.VirtualKeyCode, char> pianoVkToBaseChar = BuildPianoVkToBaseChar();

        private static Dictionary<WindowsInput.Native.VirtualKeyCode, char> BuildPianoVkToBaseChar()
        {
            Dictionary<WindowsInput.Native.VirtualKeyCode, char> map = new Dictionary<WindowsInput.Native.VirtualKeyCode, char>();
            foreach (char c in PianoKeyboardControl.Keys)
            {
                WindowsInput.Native.VirtualKeyCode vk;
                if (Autoplayer.VirtualDictionary.TryGetValue(char.ToUpperInvariant(c), out vk))
                {
                    map[vk] = c;
                }
            }
            return map;
        }

        /// <summary>
        /// Reflects whatever Autoplayer.Song[songIndex] actually presses (a single Note, or every
        /// Note inside a MultiNote/chord) onto PianoKeyboardPreview. DelayNote/SpeedChangeNote
        /// entries press nothing, so the keyboard just goes blank for those - same as a rest.
        /// </summary>
        private void UpdatePianoKeyboardPreview(int songIndex)
        {
            if (tabControl1.SelectedTab != PianoOnlineTabPage || WindowState == FormWindowState.Minimized) return;
            if (songIndex < 0 || songIndex >= Autoplayer.Song.Count)
            {
                PianoKeyboardPreview.ClearActiveKeys();
                return;
            }

            List<char> lowKeys = new List<char>();
            List<char> highKeys = new List<char>();
            INote note = Autoplayer.Song[songIndex];

            if (note is Note)
            {
                AddPianoKey((Note)note, lowKeys, highKeys);
            }
            else if (note is MultiNote)
            {
                foreach (Note chordNote in ((MultiNote)note).Notes)
                {
                    AddPianoKey(chordNote, lowKeys, highKeys);
                }
            }

            if (lowKeys.Count == 0 && highKeys.Count == 0)
            {
                PianoKeyboardPreview.ClearActiveKeys();
            }
            else
            {
                PianoKeyboardPreview.SetActiveKeys(lowKeys, highKeys);
            }
        }

        private static void AddPianoKey(Note note, List<char> lowKeys, List<char> highKeys)
        {
            note = Autoplayer.ResolveNote(note);
            char baseChar;
            if (!pianoVkToBaseChar.TryGetValue(note.NoteToPlay, out baseChar))
                return; //Not one of the 36 keys this preview draws (shouldn't normally happen).

            (note.IsHighNote ? highKeys : lowKeys).Add(baseChar);
        }

        private void ResetPianoMonitor()
        {
            if (isClosing) return;
            if (IsLocalPreviewActive) return;
            PianoKeyboardPreview.ClearActiveKeys();
            RefreshPreviewIdleState();
        }

        /// <summary>
        /// This method disables the clear button so the user cannot press it
        /// </summary>
        private void DisableClearButton()
        {
            ClearNotesButton.Enabled = false;
        }
        /// <summary>
        /// This method enables the clear button and makes it interactable
        /// </summary>
        private void EnableClearButton()
        {
            PostToUi(SetDocumentBusyControls);
        }
        
        /// <summary>
        /// This method will handle exceptions thrown from other threads than the current one
        /// This was added because I had some problems with exceptions from other threads not being catched
        /// </summary>
        private void ExceptionHandler(AutoplayerException exception)
        {
            bool focusLost = exception is AutoplayerTargetNotFoundException;
            lastPlaybackFocusLost3183 = focusLost;
            lastPlaybackError = exception.Message;
            // The managed playback owner writes its single final status after
            // the worker and queue finish. Do not write a second log here.
            if (Volatile.Read(ref playbackCancellation) != null) return;
            PostToUi(() =>
            {
                if (!focusLost) { ErrorLabel.Text = exception.Message; ErrorLabel.Show(); }
                SetPlaylistStatus(exception.Message, !focusLost);
            });
        }

        #region Custom delay buttons
        /// <summary>
        /// This is called when the selected item in DelayListBox changes - populates the
        /// Символ/Задержка fields with the clicked entry's own values, so editing an existing
        /// delay is just: click it, adjust the number, click "Добавить задержку" again (which
        /// already updates rather than duplicates an existing character).
        /// </summary>
        private void DelayListBox_SelectedIndexChanged(object sender, EventArgs e)
        {
            Delay selected = DelayListBox.SelectedItem as Delay;
            if (selected == null)
                return;

            //Guards CustomDelayTimeBox_ValueChanged below - without this, populating the box from
            //a click would immediately trigger that handler's own UpdateDelayListBox(), which
            //clears DelayListBox.Items and so wipes out the very selection highlight the person
            //just clicked to make.
            isPopulatingDelayFields = true;
            CustomDelayCharacterBox.Text = selected.Character.ToString();
            CustomDelayTimeBox.Value = ClampToNumericRange(selected.Time, CustomDelayTimeBox);
            isPopulatingDelayFields = false;
        }
        /// <summary>
        /// This is called whenever the Символ box's text changes - either the person typing
        /// directly, or DelayListBox_SelectedIndexChanged filling it in from a clicked entry
        /// (a TextBox's TextChanged fires either way). Relabels AddDelayButton so it's honest
        /// about what clicking it will actually do: the underlying add-or-update logic in
        /// AddDelayButton_Click already worked either way, but a button that always says
        /// "Добавить" gives no visible hint that it can also edit an existing entry in place.
        /// </summary>
        private void CustomDelayCharacterBox_TextChanged(object sender, EventArgs e)
        {
            UpdateAddDelayButtonLabel();
        }

        private void UpdateAddDelayButtonLabel()
        {
            bool editingExisting = CustomDelayCharacterBox.Text.Length == 1
                && Autoplayer.CheckDelayExists(CustomDelayCharacterBox.Text[0]);
            AddDelayButton.Text = editingExisting ? "Изменить" : "Добавить";
        }

        /// <summary>
        /// Saves immediately the moment the number itself changes - by the spinner arrows, by
        /// typing, or programmatically from DelayListBox_SelectedIndexChanged - for an EXISTING
        /// delay, rather than only ever on a separate "Изменить" click. Selecting a row already
        /// fills this box with that same value, so this fires right back at it with no visible
        /// effect in that specific case; the actual point is that adjusting the number for a
        /// character that's already saved takes effect immediately, with nothing further to
        /// click, so there's no in-between state where a typed number is showing here but isn't
        /// what's actually saved yet.
        /// </summary>
        //Guards CustomDelayTimeBox_ValueChanged - see DelayListBox_SelectedIndexChanged.
        bool isPopulatingDelayFields = false;

        private void CustomDelayTimeBox_ValueChanged(object sender, EventArgs e)
        {
            if (isPopulatingDelayFields || isLoading || IsDocumentBusy())
                return;
            if (CustomDelayCharacterBox.Text.Length != 1)
                return;

            char character = CustomDelayCharacterBox.Text[0];
            if (!Autoplayer.CheckDelayExists(character))
                return; //Not an existing delay yet - typing a number before an Добавить click for
                         //a brand new character shouldn't invent an entry on every keystroke.

            Autoplayer.ChangeDelay(character, (int)CustomDelayTimeBox.Value);
            manuallyCustomizedPauseChars.Add(character);
            UpdateDelayListBox();
            RefreshNotationRules();
        }

        /// <summary>
        /// This is called when we click the AddDelayButton
        /// </summary>
        //Characters the person has explicitly set/edited via AddDelayButton - checked by
        //ApplySuggestedPauseDelay so a manual edit to ';'/'.'/',' sticks across future imports
        //instead of being silently overwritten the next time any song loads. See there.
        readonly HashSet<char> manuallyCustomizedPauseChars = new HashSet<char>();

        private void AddDelayButton_Click(object sender, EventArgs e)
        {
            try
            {
                char character;
                if (!TryReadCharacter(CustomDelayCharacterBox, "Укажите символ задержки.", out character)) return;
                if(Autoplayer.CheckDelayExists(character))
                {
                    //If the delay already exists, just update the time value
                    Autoplayer.ChangeDelay(character, (int)CustomDelayTimeBox.Value);
                }
                else
                {
                    //If the delay does not exist, add a new entry
                    Autoplayer.AddDelay(character, (int)CustomDelayTimeBox.Value);
                }

                //';'/'.'/','' are also the 3 characters ApplySuggestedPauseDelay recalibrates on
                //every import (see there) - marking whichever one was just hand-set here means
                //that recalibration will leave THIS character alone from now on, rather than
                //silently overwriting a value the person just deliberately typed the next time
                //any song gets loaded. Only actually matters for those 3; harmless to record for
                //any other character too.
                manuallyCustomizedPauseChars.Add(character);

                //Update the GUI element to show the delays in the GUI
                UpdateDelayListBox();
                UpdateAddDelayButtonLabel();

                //Update the current notes to with the new rules
                RefreshNotationRules();
            }
            catch (AutoplayerCustomDelayException error)
            {
                MessageBox.Show(error.Message);
            }
        }
        /// <summary>
        /// This is called when we click the RemoveDelayButton
        /// </summary>
        private void RemoveDelayButton_Click(object sender, EventArgs e)
        {
            try
            {
                //Prefer the selected entry in the list - this is what makes "remove just this
                //one" actually usable, rather than needing to already know and retype the exact
                //character. Falls back to whatever's typed in Символ if nothing is selected, so
                //typing a character directly still works too.
                Delay selected = DelayListBox.SelectedItem as Delay;
                char character;
                if (selected != null) character = selected.Character;
                else if (!TryReadCharacter(CustomDelayCharacterBox, "Выберите задержку или укажите её символ.", out character)) return;

                //Remove the delay from the list
                Autoplayer.RemoveDelay(character);
                //Undoes the "leave this one alone" from AddDelayButton_Click above - removing it
                //entirely reads as "go back to normal" at least as much as "lock it at nothing",
                //and leaving it locked would mean the next import can't (re-)seed a sensible
                //value here at all.
                manuallyCustomizedPauseChars.Remove(character);
                //Update the GUI
                UpdateDelayListBox();
                UpdateAddDelayButtonLabel();

                //Update the current notes wtih the new rules
                RefreshNotationRules();
            }
            catch (AutoplayerCustomDelayException error)
            {
                MessageBox.Show(error.Message);
            }
        }
        /// <summary>
        /// This is called when we click the RemoveAllDelayButton
        /// </summary>
        private void RemoveAllDelayButton_Click(object sender, EventArgs e)
        {
            //Clear the list of delays
            Autoplayer.ResetDelays();
            manuallyCustomizedPauseChars.Clear();

            //Update the GUI
            UpdateDelayListBox();
            UpdateAddDelayButtonLabel();

            //Update the current notes wtih the new rules
            RefreshNotationRules();
        }
        #endregion

        #region Custom note buttons
        /// <summary>
        /// This is called when we click the AddNoteButton
        /// </summary>
        /// <summary>
        /// A single custom note remapping, shown as an item in CustomNoteListBox. Note itself
        /// isn't reused here since a mapping needs both the original and replacement character
        /// together, not just one Note's own identity.
        /// </summary>
        private class CustomNoteMapping
        {
            public char FromChar { get; set; }
            public char ToChar { get; set; }

            public override string ToString()
            {
                return $"Изменено с '{FromChar}' на '{ToChar}'";
            }
        }

        /// <summary>
        /// This is called when the selected item in CustomNoteListBox changes - populates both
        /// character fields with the clicked entry's own values, the same way
        /// DelayListBox_SelectedIndexChanged does for delays.
        /// </summary>
        private void CustomNoteListBox_SelectedIndexChanged(object sender, EventArgs e)
        {
            CustomNoteMapping selected = CustomNoteListBox.SelectedItem as CustomNoteMapping;
            if (selected == null)
                return;

            CustomNoteCharacterBox.Text = selected.FromChar.ToString();
            CustomNoteNewCharacterBox.Text = selected.ToChar.ToString();
        }

        private void AddNoteButton_Click(object sender, EventArgs e)
        {
            try
            {
                char character, newCharacter;
                if (!TryReadCharacter(CustomNoteCharacterBox, "Укажите исходную ноту.", out character)
                    || !TryReadCharacter(CustomNoteNewCharacterBox, "Укажите новую ноту.", out newCharacter)) return;

                WindowsInput.Native.VirtualKeyCode vkOld;
                WindowsInput.Native.VirtualKeyCode vkNew;
                try
                {
                    Autoplayer.VirtualDictionary.TryGetValue(char.ToUpperInvariant(character), out vkOld);
                    Autoplayer.VirtualDictionary.TryGetValue(char.ToUpperInvariant(newCharacter), out vkNew);

                    if (vkOld == 0 || vkNew == 0)
                    {
                        SetCustomizationStatus("Неизвестная нота «" + (vkOld == 0 ? character : newCharacter)
                            + "». Используйте латинскую букву, цифру или поддерживаемую клавишу с Shift.", true);
                        (vkOld == 0 ? CustomNoteCharacterBox : CustomNoteNewCharacterBox).Focus();
                        return;
                    }
                }
                catch (ArgumentNullException)
                {
                    return;
                }

                //This will check if the note is an uppercase letter, or if the note is in the list of high notes
                bool isOldHighNote = char.IsUpper(character) || Autoplayer.AlwaysHighNotes.Contains(character);
                bool isNewHighNote = char.IsUpper(newCharacter) || Autoplayer.AlwaysHighNotes.Contains(newCharacter);

                Note note = new Note(character, vkOld, isOldHighNote);
                Note newNote = new Note(newCharacter, vkNew, isNewHighNote);

                if (Autoplayer.CheckNoteExists(note))
                {
                    //If the note already exists, just update it
                    Autoplayer.ChangeNote(note, newNote);
                }
                else
                {
                    //If the note does not exist, add a new entry
                    Autoplayer.AddNote(note, newNote);
                }
                //Update the GUI element to show the delays in the GUI
                UpdateCustomNoteListBox();

                //Update the current notes to with the new rules
                RefreshNotationRules();
                SetCustomizationStatus("Замена сохранена: «" + character + "» → «" + newCharacter + "».", false);
            }
            catch (AutoplayerCustomNoteException error)
            {
                SetCustomizationStatus(error.Message, true);
            }
        }
        /// <summary>
        /// This is called when we click the RemoveNoteButton
        /// </summary>
        private void RemoveNoteButton_Click(object sender, EventArgs e)
        {
            try
            {
                //Prefer the selected entry in the list, the same way RemoveDelayButton_Click
                //does - falls back to whatever's typed in Символ if nothing is selected.
                CustomNoteMapping selected = CustomNoteListBox.SelectedItem as CustomNoteMapping;
                char character;
                if (selected != null) character = selected.FromChar;
                else if (!TryReadCharacter(CustomNoteCharacterBox, "Выберите замену или укажите исходную ноту.", out character)) return;

                WindowsInput.Native.VirtualKeyCode vk;
                try
                {
                    Autoplayer.VirtualDictionary.TryGetValue(char.ToUpperInvariant(character), out vk);

                    if (vk == 0)
                    {
                        SetCustomizationStatus("Неизвестная нота. Выберите замену из списка или укажите её латинский символ.", true);
                        CustomNoteCharacterBox.Focus();
                        return;
                    }
                }
                catch (ArgumentNullException)
                {
                    return;
                }

                //This will check if the note is an uppercase letter, or if the note is in the list of high notes
                bool isHighNote = char.IsUpper(character) || Autoplayer.AlwaysHighNotes.Contains(character);

                Note note = new Note(character, vk, isHighNote);

                //Remove the note from the dictonary
                Autoplayer.RemoveNote(note);
                //Update the GUI
                UpdateCustomNoteListBox();

                //Update the current notes wtih the new rules
                RefreshNotationRules();
            }
            catch (AutoplayerCustomNoteException error)
            {
                MessageBox.Show(error.Message);
            }
        }
        /// <summary>
        /// This is called when we click the RemoveAllNotesButton
        /// </summary>
        private void RemoveAllNotesButton_Click(object sender, EventArgs e)
        {
            //Clear the dictonary of custom notes
            Autoplayer.ResetNotes();

            //Update the GUI
            UpdateCustomNoteListBox();

            //Update the current notes wtih the new rules
            RefreshNotationRules();
        }
        #endregion

        /// <summary>
        /// This is called when we click the ClearNotesButton
        /// </summary>
        private async void ClearNotesButton_Click(object sender, EventArgs e)
        {
            await ClearStudioDocumentAsync();
        }
        /// <summary>
        /// True if a regular playback thread, a playlist, or "play selection" is currently
        /// active. Used everywhere that needs to guard against starting a second, conflicting
        /// playback - see the comment on PlayButton_Click for why that matters.
        /// </summary>
        private bool IsAnythingPlaying()
        {
            return playbackCancellation != null || targetSelectionCancellation != null || Autoplayer.IsPlaying || IsLocalPreviewActive || IsSongRecognitionPreviewActive3170 || IsManualPianoActive31710;
        }

        /// <summary>
        /// This is called when we click the PlayButton
        /// </summary>
        private async void PlayButton_Click(object sender, EventArgs e)
        {
            await HandlePlayCommandAsync(IntPtr.Zero);
        }

        private Task HandlePlayCommandAsync(IntPtr target)
        { return HandlePlayCommandWithOrder3123Async(target, studioShortcutOrder3123.CaptureStart()); }

        private async Task HandlePlayCommandWithOrder3123Async(IntPtr target, long acceptedStartEpoch)
        {
            if (!studioShortcutOrder3123.IsCurrent(acceptedStartEpoch)
                || isClosing || !Enabled || importBusy || tabControl1.SelectedTab != MainTabPage) return;
            // Play is idempotent during a running session. Track navigation has its
            // own explicit controls and cannot be triggered by a repeated F2.
            if (IsAnythingPlaying() || !await FlushEditorAsync()) return;
            if (!studioShortcutOrder3123.IsCurrent(acceptedStartEpoch)
                || isClosing || IsDocumentBusy() || tabControl1.SelectedTab != MainTabPage) return;
            int scope = studioExecutionScope == null ? 0 : studioExecutionScope.SelectedIndex;
            if (scope == 1)
            {
                int sourceStart, sourceLength; GetNotationSelection(NoteTextBox, out sourceStart, out sourceLength);
                string selection = GetSelectedNotationSource(NoteTextBox);
                if (string.IsNullOrWhiteSpace(selection)) { SetPlaylistStatus("Выделите ноты или выберите режим «Композиция».", true); return; }
                await StartManagedPlaybackWithOrder3123Async(false, selection, sourceStart, target, acceptedStartEpoch);
            }
            else if (scope == 2)
            {
                if (!EnsurePlaylistLibrary() || GetPlaylistFiles().Length == 0) { SetPlaylistStatus("Плейлист пуст. Добавьте композиции.", true); return; }
                playlistPendingStartId = SelectedPlaylistEntry?.Id; playlistSingleRequested = false;
                await StartManagedPlaybackWithOrder3123Async(true, null, 0, target, acceptedStartEpoch);
            }
            else await StartManagedPlaybackWithOrder3123Async(false, null, 0, target, acceptedStartEpoch);
        }
        /// <summary>
        /// This is called when we click the StopButton
        /// </summary>
        private async void StopButton_Click(object sender, EventArgs e)
        {
            try { await StopManagedPlaybackAsync(); }
            catch (Exception error) { if (!isClosing) SetPlaylistStatus("Не удалось завершить воспроизведение: " + error.Message, true); }
        }

        /// <summary>
        /// Local preview is independent from keyboard playback. It never starts the
        /// game countdown, changes tabs, selects a MIDI port or injects key presses.
        /// </summary>
        private async void PianoOnlineStartButton_Click(object sender, EventArgs e)
        {
            await StartLocalPreviewAsync();
        }

        private void PianoOnlineStopButton_Click(object sender, EventArgs e)
        {
            StopButton_Click(sender, e);
        }

        private void SongStopped()
        {
            // Playback cleanup is awaited by RunManagedPlaybackAsync, never forced by a callback.
        }
        /// <summary>
        /// This is called when we click the LoadButton
        /// </summary>
        private async void LoadButton_Click(object sender, EventArgs e)
        { await ChooseCompositionFile3180Async(); }

        private async Task ChooseCompositionFile3180Async()
        {
            if (IsDocumentBusy()) return;
            using (OpenFileDialog dialog = new OpenFileDialog
            {
                Filter = "Композиции и MIDI (*.txt;*.autoplay;*.mid;*.midi;*.sequence)|*.txt;*.autoplay;*.mid;*.midi;*.sequence|MIDI (*.mid;*.midi)|*.mid;*.midi|Online Sequencer (*.sequence)|*.sequence|Композиции (*.txt;*.autoplay)|*.txt;*.autoplay|Все файлы (*.*)|*.*",
                Title = "Открыть композицию или MIDI"
            })
            {
                if (dialog.ShowDialog(this) != DialogResult.OK) return;
                string file = dialog.FileName;
                if (string.Equals(System.IO.Path.GetExtension(file), ".sequence", StringComparison.OrdinalIgnoreCase))
                {
                    await ImportSequenceFileAsync(file, false);
                    return;
                }
                if (IsMidiFilePath(file))
                {
                    await ImportMidiFileAsync(file, false);
                    return;
                }
                bool opened = false;
                await RunImportActionAsync(async token =>
                {
                    await LoadPreparedSongFileAsync(file, token);
                    ForgetManualConversion();
                    isLoading = true;
                    try { UpdateEverything(); }
                    finally { isLoading = false; }
                    lastLoadedSongTitle = CleanMidiFileNameForTitle(System.IO.Path.GetFileNameWithoutExtension(file));
                    currentPlaylistEntryPath = IsPlaylistEntryPath(file) ? file : null;
                    SetCurrentPlaylistSource(file, "Ноты");
                    lastSuggestedNormalDelayMs = null;
                    documentGeneration++;
                    Task unused = UpdateMainSongCoverAsync(lastLoadedSongTitle, "");
                    SetPlaylistStatus("Загружено: " + lastLoadedSongTitle, false);
                    opened = true;
                }, SetPlaylistStatus);
                if (opened && !isClosing && !IsDisposed) tabControl1.SelectedTab = MainTabPage;
            }
        }

        internal static bool IsMidiFilePath(string file)
        {
            string extension = System.IO.Path.GetExtension(file);
            return string.Equals(extension, ".mid", StringComparison.OrdinalIgnoreCase)
                || string.Equals(extension, ".midi", StringComparison.OrdinalIgnoreCase);
        }
        /// <summary>
        /// This is called when we click the SaveButton
        /// </summary>
        private async void SaveButton_Click(object sender, EventArgs e)
        {
            if (IsDocumentBusy() || !await FlushEditorAsync()) return;
            using (SaveFileDialog dialog = new SaveFileDialog { InitialDirectory = StudioExportLocation3174.DefaultDirectory, Filter = "Композиция (*.txt)|*.txt", AddExtension = true, DefaultExt = "txt" })
            {
                if (dialog.ShowDialog(this) != DialogResult.OK) return;
                string path = dialog.FileName;
                await RunReadOnlyOperationAsync(async token =>
                {
                    long revision; var snapshot = Autoplayer.CaptureImportSnapshot(out revision);
                    var savedCheckpoint3130 = CaptureStudioSaveCheckpoint3130(snapshot);
                    await Task.Run(() => { token.ThrowIfCancellationRequested(); SongDocumentCodec.SaveAtomic(path, snapshot); }, token);
                    await MarkStudioFileSaved3130Async(savedCheckpoint3130, path);
                    SetPlaylistStatus("Сохранено в файл: " + System.IO.Path.GetFileName(path), false);
                }, SetPlaylistStatus);
            }
        }

        /// <summary>
        /// This is called when we change the state of the loop checkbox
        /// </summary>
        private void LoopCheckBox_CheckedChanged(object sender, EventArgs e)
        {
            Autoplayer.Loop = LoopCheckBox.Checked;
        }

        /// <summary>
        /// This is called when the text in StartKeyTextBox is changed
        /// </summary>
        private void StartKeyTextBox_TextChanged(object sender, EventArgs e)
        {
            if (!updatingHotkeys) UpdateHotkeyCaptions();
        }
        /// <summary>
        /// This is called when the text in StopKeyTextBox is changed
        /// </summary>
        private void StopKeyTextBox_TextChanged(object sender, EventArgs e)
        {
            if (!updatingHotkeys) UpdateHotkeyCaptions();
        }

        /// <summary>
        /// This is called when the value of NormalDelayBox is changed
        /// </summary>
        private async void CheckApiKeyButton_Click(object sender, EventArgs e)
        {
            if (IsDocumentBusy() || apiKeyCheckBusy) return;
            string key = GetSongBpmApiKeyBox.Text.Trim();
            if (key.Length == 0) { ApiKeyStatusLabel.Text = "Укажите API-ключ."; return; }
            apiKeyCheckBusy = true;
            SetDocumentBusyControls();
            ApiKeyStatusLabel.Text = "Проверка…";
            try
            {
                int? bpm = await GetSongBpmClient.TryGetBpmAsync(key, "Bohemian Rhapsody", "Queen", lifetimeCancellation.Token);
                if (isClosing || IsDisposed) return;
                if (key != GetSongBpmApiKeyBox.Text.Trim()) { ApiKeyStatusLabel.Text = "Ключ изменён. Повторите проверку."; return; }
                ApiKeyStatusLabel.ForeColor = bpm.HasValue ? StudioTheme.Accent : StudioTheme.Error;
                ApiKeyStatusLabel.Text = bpm.HasValue ? "Ключ подтверждён · " + bpm.Value + " BPM" : "Не удалось проверить: проверьте ключ и соединение.";
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { if (!isClosing && !IsDisposed) ApiKeyStatusLabel.Text = "Не удалось проверить: " + error.Message; }
            finally { apiKeyCheckBusy = false; if (!isClosing && !IsDisposed) SetDocumentBusyControls(); }
        }
        /// <summary>
        /// This is called when we click FindBpmButton. Unlike CheckApiKeyButton above (which
        /// only ever looks up a fixed test song to confirm the key itself works), this looks up
        /// the real song typed into BpmLookupTitleBox/BpmLookupArtistBox and, on a match, applies
        /// the suggested delay the same way an automatic virtualpiano.net import already does -
        /// so a manually pasted song (or one imported from a site with no title/artist metadata,
        /// like the sites on the MIDI files tab) can still be calibrated from a real measured
        /// tempo instead of only the notation-based guess.
        /// </summary>
        private async void FindBpmButton_Click(object sender, EventArgs e)
        {
            if (IsDocumentBusy() || bpmLookupBusy) return;
            if (Autoplayer.IsTimedSong) { BpmLookupStatusLabel.Text = "MIDI уже содержит точный темп. Используйте процент темпа MIDI и кнопку 100%."; return; }
            string key = GetSongBpmApiKeyBox.Text.Trim();
            string title = BpmLookupTitleBox.Text.Trim();
            string artist = BpmLookupArtistBox.Text.Trim();
            if (key.Length == 0 || title.Length == 0) { BpmLookupStatusLabel.Text = "Укажите API-ключ и название песни."; return; }
            int generation = documentGeneration;
            int originalNormal = Autoplayer.DelayAtNormalSpeed;
            int originalFast = Autoplayer.DelayAtFastSpeed;
            bpmLookupBusy = true;
            SetDocumentBusyControls();
            BpmLookupStatusLabel.Text = "Поиск…";
            try
            {
                int? bpm = await GetSongBpmClient.TryGetBpmAsync(key, title, artist, lifetimeCancellation.Token);
                if (isClosing || IsDisposed) return;
                if (generation != documentGeneration || IsDocumentBusy()
                    || originalNormal != Autoplayer.DelayAtNormalSpeed || originalFast != Autoplayer.DelayAtFastSpeed
                    || key != GetSongBpmApiKeyBox.Text.Trim() || title != BpmLookupTitleBox.Text.Trim() || artist != BpmLookupArtistBox.Text.Trim())
                { BpmLookupStatusLabel.Text = "Композиция, темп или запрос изменились. Повторите поиск."; return; }
                if (!bpm.HasValue || bpm.Value <= 0) { BpmLookupStatusLabel.Text = "Темп не найден. Проверьте название, ключ и соединение."; return; }
                isLoading = true;
                try
                {
                    int normal = Clamp(60000 / bpm.Value, 200, 1500);
                    NormalDelayBox.Value = normal;
                    FastDelayBox.Value = Clamp(normal / 2, 100, 750);
                    lastSuggestedNormalDelayMs = normal;
                }
                finally { isLoading = false; }
                BpmLookupStatusLabel.Text = "Найдено " + bpm.Value + " BPM. Задержки обновлены.";
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { if (!isClosing && !IsDisposed) BpmLookupStatusLabel.Text = "Поиск не выполнен: " + error.Message; }
            finally { bpmLookupBusy = false; if (!isClosing && !IsDisposed) SetDocumentBusyControls(); }
        }

        private static int Clamp(int value, int min, int max)
        {
            if (value < min) return min;
            if (value > max) return max;
            return value;
        }

        private void CopyWebsiteUrlButton_Click(object sender, EventArgs e)
        {
            Clipboard.SetText(WebsiteUrlBox.Text);
        }
        private void CopyBacklinkUrlButton_Click(object sender, EventArgs e)
        {
            Clipboard.SetText(BacklinkUrlBox.Text);
        }
        private void OpenGetSongBpmSiteButton_Click(object sender, EventArgs e)
        {
            OpenLink("https://getsongbpm.com/api");
        }
        private void LowerTempoButton_Click(object sender, EventArgs e)
        {
            NudgeTempo(1.1);
        }
        private void RaiseTempoButton_Click(object sender, EventArgs e)
        {
            NudgeTempo(1.0 / 1.1);
        }
        private void NudgeTempo(double factor)
        {
            decimal newNormal = Math.Round(NormalDelayBox.Value * (decimal)factor);
            decimal newFast = Math.Round(FastDelayBox.Value * (decimal)factor);
            NormalDelayBox.Value = Math.Max(NormalDelayBox.Minimum, Math.Min(NormalDelayBox.Maximum, newNormal));
            FastDelayBox.Value = Math.Max(FastDelayBox.Minimum, Math.Min(FastDelayBox.Maximum, newFast));

            if (!ApplyTempoToCustomizationCheckBox.Checked)
                return;

            //Same 10%-per-click nudge, applied to whichever of the three pause characters are
            //actually already configured on the Кастомизация tab - unlike an import's own
            //automatic recalibration (see ApplySuggestedPauseDelay), this is a direct, deliberate
            //action the person just took by clicking this button with the box checked, so it
            //applies regardless of manuallyCustomizedPauseChars and also (re-)marks whichever
            //characters it touches as manually set, same as editing them directly would.
            bool anyChanged = false;
            anyChanged |= NudgeCustomPauseDelay(VirtualPianoImporter.ShortPauseChar, factor);
            anyChanged |= NudgeCustomPauseDelay(VirtualPianoImporter.LongPauseChar, factor);
            anyChanged |= NudgeCustomPauseDelay(VirtualPianoImporter.ExtendedPauseChar, factor);

            if (anyChanged)
            {
                UpdateDelayListBox();
                RefreshNotationRules();
            }
        }

        /// <summary>
        /// Nudges one pause character's delay by the same factor NudgeTempo just applied to
        /// Normal/FastDelayBox, if that character is actually configured at all. Returns whether
        /// anything changed, so NudgeTempo only pays for UpdateDelayListBox()/MakeSong() once,
        /// after all three, rather than once per character.
        /// </summary>
        private bool NudgeCustomPauseDelay(char character, double factor)
        {
            if (!Autoplayer.CheckDelayExists(character))
                return false;

            Delay existing = Autoplayer.Delays.Find(d => d.Character == character);
            if (existing == null)
                return false;

            int newTime = (int)Math.Max(0, Math.Min(3600000, Math.Round(existing.Time * factor)));
            Autoplayer.ChangeDelay(character, newTime);
            manuallyCustomizedPauseChars.Add(character);
            return true;
        }
        /// <summary>
        /// This is called when we click CustomDelayLowerTempoButton/CustomDelayRaiseTempoButton -
        /// the same per-click ±10% nudge NudgeTempo applies to the three pause characters when
        /// its own "Применять к кастомизации" checkbox is ticked, just unconditional and without
        /// also touching Normal/FastDelayBox - for adjusting only this tab's own delays on their
        /// own, rather than needing to go to Настройки for that.
        /// </summary>
        private void CustomDelayLowerTempoButton_Click(object sender, EventArgs e)
        {
            NudgeCustomDelaysOnly(1.1);
        }

        private void CustomDelayRaiseTempoButton_Click(object sender, EventArgs e)
        {
            NudgeCustomDelaysOnly(1.0 / 1.1);
        }

        private void NudgeCustomDelaysOnly(double factor)
        {
            bool anyChanged = false;
            anyChanged |= NudgeCustomPauseDelay(VirtualPianoImporter.ShortPauseChar, factor);
            anyChanged |= NudgeCustomPauseDelay(VirtualPianoImporter.LongPauseChar, factor);
            anyChanged |= NudgeCustomPauseDelay(VirtualPianoImporter.ExtendedPauseChar, factor);

            if (anyChanged)
            {
                UpdateDelayListBox();
                RefreshNotationRules();
            }
        }

        private void GetSongBpmApiKeyBox_TextChanged(object sender, EventArgs e)
        {
            Properties.Settings.Default.GetSongBpmApiKey = GetSongBpmApiKeyBox.Text.Trim();
        }
        private void NormalDelayBox_ValueChanged(object sender, EventArgs e)
        {
            Autoplayer.DelayAtNormalSpeed = (int)NormalDelayBox.Value;
        }
        /// <summary>
        /// This is called when the value of FastDelayBox is changed
        /// </summary>
        private void SingleKeyHoldBox_ValueChanged(object sender, EventArgs e)
        {
            Autoplayer.SingleKeyHoldMs = (int)SingleKeyHoldBox.Value;
            if (playbackOptionsReady && !isLoading && !AutoTuneKeyboardCheckBox.Checked) manualHoldMs = (int)SingleKeyHoldBox.Value;
        }
        private void ChordDelayBox_ValueChanged(object sender, EventArgs e)
        {
            Autoplayer.ChordInternalDelayMs = (int)ChordDelayBox.Value;
            if (playbackOptionsReady && !isLoading && !AutoTuneKeyboardCheckBox.Checked) manualModifierLeadMs = (int)ChordDelayBox.Value;
        }
        private void MaxNotesBox_ValueChanged(object sender, EventArgs e)
        {
            Autoplayer.MaxNotesPerBurst = (int)MaxNotesBox.Value;
            if (playbackOptionsReady && !isLoading && !AutoTuneKeyboardCheckBox.Checked) manualBurstSize = (int)MaxNotesBox.Value;
        }
        private void BurstGapBox_ValueChanged(object sender, EventArgs e)
        {
            Autoplayer.BurstGapMs = (int)BurstGapBox.Value;
            if (playbackOptionsReady && !isLoading && !AutoTuneKeyboardCheckBox.Checked) manualBurstGapMs = (int)BurstGapBox.Value;
        }
        private void FastDelayBox_ValueChanged(object sender, EventArgs e)
        {
            Autoplayer.DelayAtFastSpeed = (int)FastDelayBox.Value;
        }

        private void NoteTextBox_TextChanged(object sender, EventArgs e)
        {
            if (isLoading || IsDocumentBusy()) return;
            // An actual manual edit owns its visible whitespace. Never apply an
            // older presentation's positions to changed editor text.
            studioNotationPresentation = null;
            CancelEditorPreparation();
            editorDirty = true;
            editorParseTimer.Stop();
            editorParseTimer.Start();
        }

        /// <summary>
        /// This is called when we click the AuthorSiteButton. Opens the Discord server of the
        /// author who put together this fork/set of improvements, in the user's default browser.
        /// </summary>
        private string GetLastSessionPath()
        {
            string folder = WorkspaceStorage.Current.Settings;
            return System.IO.Path.Combine(folder, "lastsession.autoplay");
        }

        private async void GraphicalUserInterface_FormClosing(object sender, FormClosingEventArgs e)
        {
            if (closeReady) return;
            e.Cancel = true;
            if (isClosing) return;
            if (!ConfirmSongRecognitionClose3170()) return;
            if (!IsDocumentBusy()) FlushEditor();
            isClosing = true;
            managedPlaybackStop3175?.Record(PlaybackStopCause3175.ApplicationClosing);
            if (Autoplayer.IsPlaying) Autoplayer.StopSong(PlaybackStopCause3175.ApplicationClosing);
            RefreshStudioShortcutScope();
            lifetimeCancellation.Cancel();
            CancelEditorPreparation();
            genreCoverCancellation?.Cancel();
            mainCoverCancellation?.Cancel();
            editorParseTimer.Stop();
            SetDocumentBusyControls();
            try
            {
                importCancellation?.Cancel();
                await StopSongRecognition3170Async();
                await StopAutomaticUpdatesAsync();
                await StopCatalogReadAsync();
                await StopGenreCatalogReadAsync();
                await StopManagedPlaybackWithCause3175Async(PlaybackStopCause3175.ApplicationClosing);
                await StopGameAudioDiagnostic3173Async();
                await FlushPreviewAudioPreferences311Async();
                await FlushLastGame3130Async();
                await StopPlaylistMetadataAsync();
                try { await playlistViewChangeTask; }
                catch (Exception error) { System.Diagnostics.Trace.TraceWarning("Состояние библиотеки перед закрытием: " + error.Message); }
                await FlushPlaylistSessionAsync();
                await FlushCatalogPersistenceAsync();
                await editorPreparationTask;
                await studioOverviewTask;
                await diagnosticWriteTask;
                await FlushOperationErrorReportsAsync();
                await SaveWorkspaceLayoutAsync();
                try { await layoutPreferenceWrite; }
                catch (Exception error) { System.Diagnostics.Trace.TraceWarning("Вид интерфейса перед закрытием: " + error.Message); }
                try { await importTask; } catch (OperationCanceledException) { }
                try
                {
                    try { await studioHistoryWrite; }
                    catch (OperationCanceledException) { }
                    catch (Exception error) { System.Diagnostics.Trace.TraceWarning("Предыдущее сохранение истории: " + error.Message); }
                    long finalRevision;
                    var finalDraft = CaptureStudioDraft(Autoplayer.CaptureImportSnapshot(out finalRevision));
                    if (finalDraft != null && studioVersionHistory != null)
                        await Task.Run(() => studioVersionHistory.Save(finalDraft, "Перед закрытием приложения", CancellationToken.None));
                }
                catch (Exception error) { System.Diagnostics.Trace.TraceWarning("История перед закрытием: " + error.Message); }
                try
                {
                    string sessionPath = GetLastSessionPath();
                    System.IO.Directory.CreateDirectory(System.IO.Path.GetDirectoryName(sessionPath));
                    Autoplayer.SaveSong(sessionPath);
                    SaveUserSettings();
                }
                catch (Exception error)
                {
                    MessageBox.Show(this, "Не удалось сохранить последний сеанс: " + error.Message,
                        "Сохранение сеанса", MessageBoxButtons.OK, MessageBoxIcon.Warning);
                }
            }
            finally
            {
                gkh.KeyDown -= GKS_KeyDown;
                gkh.Dispose();
                Autoplayer.SongWasInteruptedByException -= ExceptionHandler;
                Autoplayer.NotePlaying -= OnNotePlaying;
                ResetPianoMonitor();
                editorParseTimer.Dispose();
                lifetimeCancellation.Dispose();
                ClearSongCover();
                System.Drawing.Image mainCover = MainSongCoverPictureBox.Image;
                MainSongCoverPictureBox.Image = null;
                mainCover?.Dispose();
                closeReady = true;
                Close();
            }
        }

        private void AuthorSiteButton_Click(object sender, EventArgs e)
        {
            try
            {
                Process.Start(new ProcessStartInfo("https://discord.gg/MW2Z9TdrY") { UseShellExecute = true });
            }
            catch (Exception ex)
            {
                MessageBox.Show($"Не удалось открыть ссылку: {ex.Message}");
            }
        }

        /// <summary>
        /// This is called when we click any of the three OpenXSiteButton buttons on the Notes tab
        /// </summary>
        private void OpenVpSiteButton_Click(object sender, EventArgs e)
        {
            OpenLink("https://virtualpiano.net/");
        }

        private void OpenForumSiteButton_Click(object sender, EventArgs e)
        {
            OpenLink("https://forums.pixeltailgames.com/t/piano-lessons-sharing-thread/1941");
        }

        private void OpenTrelloSiteButton_Click(object sender, EventArgs e)
        {
            OpenLink("https://trello.com/b/mpmwXlhA/a-certain-vp-trello");
        }

        /// <summary>
        /// This is called when we click any of the three OpenXSiteButton buttons on the MIDI
        /// files tab
        /// </summary>
        private void OpenMidiFindSiteButton_Click(object sender, EventArgs e)
        {
            OpenLink("https://midifind.com");
        }

        private void OpenBitMidiSiteButton_Click(object sender, EventArgs e)
        {
            OpenLink("https://bitmidi.com");
        }

        private void OpenOnlineSequencerSiteButton_Click(object sender, EventArgs e)
        {
            OpenLink("https://onlinesequencer.net/sequences");
        }

        private void OpenLink(string url)
        {
            try
            {
                Process.Start(new ProcessStartInfo(url) { UseShellExecute = true });
            }
            catch (Exception ex)
            {
                MessageBox.Show($"Не удалось открыть ссылку: {ex.Message}");
            }
        }

        #region Virtual Piano tab
        //Holds the most recent search results so the list box only needs to store the
        //display text while we keep the full result (including the URL) here.
        private List<VirtualPianoSearchResult> vpLastResults = new List<VirtualPianoSearchResult>();

        /// <summary>
        /// Shows a status message on the Virtual Piano tab, in red for errors.
        /// </summary>
        private void SetVpStatus(string text, bool isError)
        {
            VPStatusLabel.ForeColor = isError ? StudioTheme.Error : StudioTheme.Text;
            VPStatusLabel.Text = text;
        }

        /// <summary>
        /// This is called when we click the VPSearchButton
        /// </summary>
        private async void VPSearchButton_Click(object sender, EventArgs e)
        {
            string query = VPSearchTextBox.Text.Trim();
            if (query.Length == 0) { SetVpStatus("Введите название песни или исполнителя.", true); return; }
            await RunReadOnlyOperationAsync(async token =>
            {
                SetVpStatus("Ищу на virtualpiano.net…", false);
                var results = await VirtualPianoImporter.SearchAsync(query, token);
                token.ThrowIfCancellationRequested();
                vpLastResults = results;
                VPResultsListBox.BeginUpdate();
                try
                {
                    VPResultsListBox.Items.Clear();
                    foreach (var result in results) VPResultsListBox.Items.Add(result.ToString());
                }
                finally { VPResultsListBox.EndUpdate(); }
                SetVpStatus(results.Count == 0 ? "Ничего не найдено. Можно загрузить прямую ссылку." : results.Count >= 100 ? "Первые 100 результатов. Уточните запрос, чтобы сузить поиск." : "Найдено: " + results.Count + ". Выберите композицию.", results.Count == 0);
            }, SetVpStatus);
        }

        /// <summary>
        /// This is called when the user presses a key while focused on VPSearchTextBox,
        /// so that pressing Enter triggers a search.
        /// </summary>
        private void VPSearchTextBox_KeyDown(object sender, KeyEventArgs e)
        {
            if (e.KeyCode == Keys.Enter)
            {
                e.SuppressKeyPress = true;
                VPSearchButton.PerformClick();
            }
        }

        /// <summary>
        /// This is called when we click the VPLoadSelectedButton
        /// </summary>
        private async void VPLoadSelectedButton_Click(object sender, EventArgs e)
        {
            int index = VPResultsListBox.SelectedIndex;
            if (index < 0 || index >= vpLastResults.Count) { SetVpStatus("Сначала выберите песню.", true); return; }
            string url = vpLastResults[index].Url;
            bool append = VPAppendCheckBox.Checked;
            await RunImportActionAsync(token => LoadVirtualPianoUrlAsync(url, append, SetVpStatus), SetVpStatus);
        }

        /// <summary>
        /// This is called when we double-click an entry in VPResultsListBox
        /// </summary>
        private void VPResultsListBox_DoubleClick(object sender, EventArgs e)
        {
            VPLoadSelectedButton_Click(sender, e);
        }

        /// <summary>
        /// This is called when we click the VPImportMidiButton. Reads an actual Standard MIDI
        /// File's note/timing data (via MidiImporter, which uses the DryWetMidi library) rather
        /// than attempting to read notation from a picture of sheet music, which would need
        /// genuine optical music recognition this program has no reliable way to do.
        /// </summary>
        private async void VPImportMidiButton_Click(object sender, EventArgs e)
        {
            if (IsDocumentBusy()) return;
            string file;
            using (var dialog = new OpenFileDialog { Filter = "MIDI (*.mid;*.midi)|*.mid;*.midi|Все файлы (*.*)|*.*", Title = "Выберите MIDI-файл" })
            {
                if (dialog.ShowDialog(this) != DialogResult.OK) return;
                file = dialog.FileName;
            }
            await ImportMidiFileAsync(file, VPAppendCheckBox.Checked);
        }

        private Task ImportMidiFileAsync(string file, bool append)
        {
            Action<string, bool> setStatus = (text, error) =>
            {
                SetVpStatus(text, error);
                SetPlaylistStatus(text, error);
            };
            return RunImportActionAsync(async token =>
            {
                setStatus("Читаю MIDI-файл…", false);
                List<MidiTrackInfo> tracks = await Task.Run(() => MidiImporter.ListTracks(file, token), token);
                token.ThrowIfCancellationRequested();
                List<MidiTrackInfo> available = tracks.Where(track => track.NoteCount > 0).ToList();
                if (available.Count == 0) throw new InvalidOperationException("В MIDI-файле нет нот.");
                List<int> selected;
                int primary = -1;
                double secondaryDelay = 0;
                if (available.Count == 1) selected = new List<int> { available[0].Index };
                else
                {
                    using (var picker = new MidiTrackPickerForm(available))
                    {
                        if (picker.ShowDialog(this) != DialogResult.OK) return;
                        selected = picker.SelectedTrackIndices;
                        primary = picker.PrimaryTrackIndex;
                        secondaryDelay = picker.SecondaryEntryDelaySeconds;
                    }
                }
                token.ThrowIfCancellationRequested();
                if (selected.Count == 0) throw new InvalidOperationException("Выберите хотя бы одну дорожку.");
                var selectedTracks = tracks.Where(track => selected.Contains(track.Index)).ToList();
                double multiplier = 1.0;
                int octave = AutoMidiOctaveCheckBox.Checked
                    ? (int)ClampToNumericRange(MidiImporter.ComputeAutoOctaveOffset(selectedTracks.Min(track => track.MinNote), selectedTracks.Max(track => track.MaxNote)), MidiOctaveOffsetBox)
                    : (int)MidiOctaveOffsetBox.Value;
                setStatus("Преобразую MIDI с сохранением таймингов…", false);
                var midi = await Task.Run(() => MidiImporter.ConvertMidiFile(file, selected, multiplier, octave, primary, secondaryDelay, token), token);
                token.ThrowIfCancellationRequested();
                var result = new VirtualPianoImportResult
                {
                    Title = CleanMidiFileNameForTitle(System.IO.Path.GetFileNameWithoutExtension(file)),
                    SourceUrl = System.IO.Path.GetFullPath(file),
                    Artist = "", ConvertedNotation = midi.ConvertedNotation,
                    ChordCount = midi.ChordCount, FastGroupCount = 0, PauseCount = 0,
                    SkippedCharacterCount = midi.SkippedOutOfRangeCount,
                    KeyboardSkippedNoteCount = midi.KeyboardSkippedNoteCount,
                    SpeedSuggestionApplied = true,
                    SuggestedNormalDelayMs = midi.SuggestedNormalDelayMs,
                    SuggestedFastDelayMs = midi.SuggestedFastDelayMs,
                    SuggestedBpm = midi.SuggestedBpm,
                    SuggestedDelaySource = "из MIDI",
                    SuggestedShortPauseMs = midi.SuggestedShortPauseMs,
                    SuggestedLongPauseMs = midi.SuggestedLongPauseMs,
                    SuggestedExtendedPauseMs = midi.SuggestedExtendedPauseMs,
                    TimedNotes = midi.TimedNotes, DurationMs = midi.DurationMs,
                    MusicWorkspace = midi.MusicWorkspace,
                    MidiEvents = midi.MidiEvents, NativeNoteCount = midi.NativeNoteCount,
                    KeyboardOctaveOffset = octave, Warnings = midi.Warnings
                };
                await ApplyImportResult(result, append, setStatus);
                MidiOctaveOffsetBox.Value = ClampToNumericRange(Autoplayer.CaptureDocument().KeyboardOctaveOffset, MidiOctaveOffsetBox);
            }, setStatus);
        }

        /// <summary>
        /// This is called when we click the VPPasteLoadButton. Converts whatever notation text
        /// the user has pasted in (copied by hand from wherever they found it) using the
        /// selected difficulty tier for calibration, since there's no page here to scrape one
        /// from.
        /// </summary>
        private async void VPPasteLoadButton_Click(object sender, EventArgs e)
        {
            if (string.IsNullOrWhiteSpace(VPPasteTextBox.Text)) { SetVpStatus("Вставьте текст нот.", true); return; }
            string difficulty = VPPasteDifficultyBox.SelectedItem as string;
            string sourceText = VPPasteTextBox.Text;
            double multiplier = (double)SpeedMultiplierBox.Value;
            bool append = VPAppendCheckBox.Checked;
            await RunImportActionAsync(async token =>
            {
                var result = await Task.Run(() => VirtualPianoImporter.ImportFromPastedText(sourceText, difficulty, multiplier, token), token);
                token.ThrowIfCancellationRequested();
                await ApplyImportResult(result, append, SetVpStatus);
                VPPasteTextBox.Clear();
            }, SetVpStatus);
        }

        /// <summary>
        /// This is called when we click the VPLoadUrlButton
        /// </summary>
        private async void VPLoadUrlButton_Click(object sender, EventArgs e)
        {
            string url = VPUrlTextBox.Text;
            bool append = VPAppendCheckBox.Checked;
            await RunImportActionAsync(token => LoadVirtualPianoUrlAsync(url, append, SetVpStatus), SetVpStatus);
        }

        /// <summary>
        /// Downloads and converts the music sheet at the given virtualpiano.net URL, then applies
        /// the result via ApplyImportResult. Shared between the Virtual Piano tab and the Song
        /// Selection tab - each supplies its own append flag and status callback, and is
        /// responsible for managing its own buttons' enabled state and catching exceptions
        /// around this call (so each can phrase its own error message through its own status
        /// label, without this shared method needing to know which tab called it).
        /// </summary>
        private async Task LoadVirtualPianoUrlAsync(string url, bool append, Action<string, bool> setStatus)
        {
            setStatus("Загружаю ноты…", false);
            var token = CurrentImportToken;
            var result = await VirtualPianoImporter.ImportFromUrlAsync(url, (double)SpeedMultiplierBox.Value, token);
            token.ThrowIfCancellationRequested();
            await ApplyImportResult(result, append, setStatus);
        }

        /// <summary>
        /// Inserts a converted song's notes into the song (replacing or appending, per the append
        /// parameter), updates the Main tab's note box, sets suggested playback speeds in the
        /// Settings tab, switches to the Main tab, and reports what happened both on the calling
        /// tab (via setStatus) and on the Main tab itself. Shared by every way a song can get
        /// into this program from outside (a virtualpiano.net URL, a Song Selection pick, or
        /// manually pasted notation) - each of those only needs to produce a
        /// VirtualPianoImportResult and hand it to this, rather than repeating this whole block.
        /// </summary>
        private async Task ApplyImportResult(VirtualPianoImportResult result, bool append, Action<string, bool> setStatus)
        {
            CancellationToken token = CurrentImportToken;
            token.ThrowIfCancellationRequested();
            bool nativePlayable = result != null && result.MidiEvents != null
                && result.MidiEvents.Any(item => (item.Status & 0xF0) == 0x90 && item.Data2 > 0);
            bool exactImport = result != null && (result.TimedNotes != null || nativePlayable);
            if (result == null || (!nativePlayable && (exactImport ? result.TimedNotes == null || result.TimedNotes.Count == 0 : string.IsNullOrWhiteSpace(result.ConvertedNotation))))
                throw new InvalidOperationException("В источнике нет распознаваемых нот. Текущая композиция сохранена.");
            long revision;
            SongDocument previous = Autoplayer.CaptureImportSnapshot(out revision);
            StudioDraft previousDraft = CaptureStudioDraft(previous);
            int generation = documentGeneration;
            bool hasPreviousNotes = Autoplayer.HasPlayableSong;
            int normalSuggestion = (int)ClampToNumericRange(result.SuggestedNormalDelayMs, NormalDelayBox);
            int fastSuggestion = (int)ClampToNumericRange(result.SuggestedFastDelayMs, FastDelayBox);
            HashSet<char> customPauses = new HashSet<char>(manuallyCustomizedPauseChars);
            PreparedImport prepared = await Task.Run(() => PrepareImport(previous, result, append, exactImport,
                normalSuggestion, fastSuggestion, customPauses, token), token);
            token.ThrowIfCancellationRequested();
            if (isClosing || IsDisposed || generation != documentGeneration)
                throw new OperationCanceledException("Текущая композиция изменилась во время подготовки импорта.");
            using (var draft = await StageStudioDraftAsync(previousDraft, token))
            {
                token.ThrowIfCancellationRequested();
                if (isClosing || IsDisposed || generation != documentGeneration)
                    throw new OperationCanceledException("Текущая композиция изменилась во время сохранения черновика.");
                bool previousLoading = isLoading, committed = false;
                isLoading = true;
                try
                {
                    Autoplayer.RestorePreparedDocument(prepared.Next, revision);
                    committed = true;
                    token.ThrowIfCancellationRequested();
                    UpdateEverything();
                    token.ThrowIfCancellationRequested();
                    draft?.Commit();
                }
                catch
                {
                    if (committed)
                    {
                        // Do not overwrite another newer document if an external caller changed it.
                        try { Autoplayer.RestorePreparedDocument(prepared.Previous, revision + 1); }
                        catch (OperationCanceledException) { }
                        UpdateEverything();
                    }
                    throw;
                }
                finally { isLoading = previousLoading; }
            }
            ForgetManualConversion();
            currentPlaylistEntryPath = null;
            SetCurrentPlaylistSource(append ? null : result.SourceUrl, result.TimedNotes != null && result.TimedNotes.Count > 0 ? "MIDI" : "Ноты");
            lastLoadedSongTitle = string.IsNullOrWhiteSpace(result.Artist) ? result.Title : result.Title + " - " + result.Artist;
            BpmLookupTitleBox.Text = result.Title ?? "";
            BpmLookupArtistBox.Text = result.Artist ?? "";
            documentGeneration++;
            Task unused = UpdateMainSongCoverAsync(result.Title, result.Artist);
            string detail = exactImport ? (append && hasPreviousNotes ? "MIDI добавлен в исходном темпе. Для всей композиции сохранён прежний октавный сдвиг." : "Исходный MIDI-темп сохранён: 100%.") : "Ноты преобразованы.";
            string message = "Загружено: " + (lastLoadedSongTitle ?? "композиция") + ". " + detail;
            if (exactImport)
            {
                SongDocument adapted = prepared.Next.Document;
                message += " Клавиатурная партия: " + adapted.TimedNotes.Count + " нот. " + DescribeKeyboardAdaptation(adapted);
                if (adapted.KeyboardSkippedNoteCount > 0) message += " Недоступно клавиатуре: " + adapted.KeyboardSkippedNoteCount + ". Выберите другие дорожки или октаву при импорте.";
                if (result.Warnings != null && result.Warnings.Count > 0) message += " " + string.Join(" ", result.Warnings);
            }
            else
            {
                if (result.SkippedCharacterCount > 0) message += " Пропущено символов: " + result.SkippedCharacterCount + ".";
                if (result.Warnings != null && result.Warnings.Count > 0) message += " " + string.Join(" ", result.Warnings);
            }
            setStatus(message, false);
            SetPlaylistStatus(message, false);
            RefreshDocumentModeControls();
            tabControl1.SelectedTab = MainTabPage;

        }

        /// <summary>
        /// Sets a pause character's custom delay to a freshly suggested value - a no-op when
        /// suggestedMs is null (the importer had no real gaps in that bucket for this song, so
        /// the character's existing delay, whatever it is, is left alone rather than reset to
        /// something arbitrary), and ALSO a no-op when the person has manually set this exact
        /// character on the Кастомизация tab (see manuallyCustomizedPauseChars) - a deliberate
        /// edit there should stick across every future import, not get silently overwritten the
        /// next time any song loads. Same "already exists → update, otherwise add" branching
        /// AddDelayButton_Click already uses, just driven by an import's suggestion instead of
        /// the Кастомизация tab's own input boxes.
        /// </summary>
        private void ApplySuggestedPauseDelay(char character, int? suggestedMs)
        {
            if (!suggestedMs.HasValue)
                return;
            if (manuallyCustomizedPauseChars.Contains(character))
                return;

            if (Autoplayer.CheckDelayExists(character))
            {
                Autoplayer.ChangeDelay(character, suggestedMs.Value);
            }
            else
            {
                Autoplayer.AddDelay(character, suggestedMs.Value);
            }
        }
        #endregion

        #region Genre (Song Selection) tab

        //Holds every song fetched for the currently loaded genre, so switching the artist
        //filter is just a client-side re-filter rather than a new network request.
        private List<VirtualPianoCategorySong> genreSongs = new List<VirtualPianoCategorySong>();
        private const string AllArtistsEntry = "— Все исполнители —";

        /// <summary>
        /// Shows a status message on the Song Selection tab, in red for errors.
        /// </summary>
        private void SetGenreStatus(string text, bool isError)
        {
            GenreStatusLabel.ForeColor = isError ? StudioTheme.Error : StudioTheme.Text;
            GenreStatusLabel.Text = text;
            toolTip1.SetToolTip(GenreStatusLabel, text);
        }

        /// <summary>
        /// This is called when we click the LoadGenreButton. Fetches the selected genre's songs
        /// (across a few pages) from virtualpiano.net, then fills in the artist and song lists.
        /// </summary>
        private async void LoadGenreButton_Click(object sender, EventArgs e)
        {
            if (genreCatalogReadCancellation != null)
            {
                genreCatalogReadCancellation.Cancel();
                SetDocumentBusyControls();
                return;
            }
            await LoadGenrePageAsync(false);
        }

        /// <summary>
        /// This is called when the selected artist changes - re-filters GenreSongListBox from
        /// the already-fetched genreSongs, without any new network request.
        /// </summary>
        private void ArtistListBox_SelectedIndexChanged(object sender, EventArgs e)
        {
            string selectedArtist = ArtistListBox.SelectedItem as string;
            GenreSongListBox.Items.Clear();

            IEnumerable<VirtualPianoCategorySong> songsToShow;
            if (selectedArtist == null || selectedArtist == AllArtistsEntry)
            {
                songsToShow = genreSongs;
            }
            else
            {
                songsToShow = genreSongs.Where(s =>
                    string.Equals(string.IsNullOrWhiteSpace(s.Artist) ? "(автор не указан)" : s.Artist.Trim(),
                        selectedArtist, StringComparison.OrdinalIgnoreCase));
            }

            foreach (VirtualPianoCategorySong song in songsToShow)
            {
                GenreSongListBox.Items.Add(song);
            }
        }

        /// <summary>
        /// This is called when we click the LoadGenreSongButton
        /// </summary>
        private async void LoadGenreSongButton_Click(object sender, EventArgs e)
        {
            await LoadSelectedGenreSongAsync();
        }

        /// <summary>
        /// This is called when we double-click an entry in GenreSongListBox
        /// </summary>
        private async void GenreSongListBox_DoubleClick(object sender, EventArgs e)
        {
            await LoadSelectedGenreSongAsync();
        }

        //Bumped on every new selection - an in-flight cover art fetch checks this against the
        //value it captured before applying its result, so a slower older request can't land after
        //a newer one and show the wrong song's cover.
        int coverArtRequestGeneration = 0;

        /// <summary>
        /// This is called whenever the selection in GenreSongListBox changes - a single click,
        /// not just the double-click/button that actually loads a song into the playlist (see
        /// GenreSongListBox_DoubleClick and LoadGenreSongButton_Click above). Only previews cover
        /// art for whichever song is now highlighted; loading the song itself still needs a
        /// deliberate double-click or button press, exactly as before.
        /// </summary>
        private async void GenreSongListBox_SelectedIndexChanged(object sender, EventArgs e)
        {
            if (isClosing || IsDisposed) return;
            VirtualPianoCategorySong song = GenreSongListBox.SelectedItem as VirtualPianoCategorySong;
            int requestGeneration = ++coverArtRequestGeneration;
            genreCoverCancellation?.Cancel();
            genreCoverCancellation = null;
            ClearSongCover();
            SetGenreCatalogAvailability(IsDocumentBusy());
            if (song == null || string.IsNullOrWhiteSpace(song.Title)) return;
            ApplyGenreSongMetadata(song, null);
            var cancellation = CancellationTokenSource.CreateLinkedTokenSource(lifetimeCancellation.Token);
            genreCoverCancellation = cancellation;
            try
            {
                SongMetadata metadata = await AlbumArtClient.TryGetSongMetadataAsync(song.Title, song.Artist, cancellation.Token);
                if (isClosing || IsDisposed || cancellation.IsCancellationRequested || requestGeneration != coverArtRequestGeneration) return;
                ApplyGenreSongMetadata(song, metadata);
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { Trace.TraceWarning("Обложка не загружена: " + error.Message); }
            finally
            {
                if (ReferenceEquals(genreCoverCancellation, cancellation)) genreCoverCancellation = null;
                cancellation.Dispose();
            }
        }

        private void ApplyGenreSongMetadata(VirtualPianoCategorySong song, SongMetadata metadata)
        {
            ApplySongMetadataToUi(metadata, SongCoverPictureBox, SongMetaLabel);
            string detail = SongMetaLabel.Text;
            if (string.IsNullOrWhiteSpace(metadata?.Artist) && !string.IsNullOrWhiteSpace(song.Artist))
                detail = "Исполнитель: " + song.Artist + (string.IsNullOrWhiteSpace(detail) ? "" : "\n" + detail);
            SongMetaLabel.Text = song.Title + (string.IsNullOrWhiteSpace(detail) ? "" : "\n" + detail);
            SongMetaLabel.AccessibleName = song.Title;
            toolTip1.SetToolTip(SongMetaLabel, SongMetaLabel.Text);
        }

        /// <summary>
        /// Shared between the Выбор песен tab's own cover preview and Главная's "now loaded"
        /// panel (see ApplyImportResult) - downloads/decodes the cover once and writes the same
        /// Исполнитель/Альбом/Год text format to whichever label each caller passes in, rather
        /// than duplicating either step per tab.
        /// </summary>
        private static void ApplySongMetadataToUi(SongMetadata metadata, PictureBox coverBox, Label metaLabel)
        {
            ReplaceCoverImage(coverBox, metadata?.CoverBytes);

            if (metaLabel == null)
                return;

            List<string> lines = new List<string>();
            if (metadata != null)
            {
                if (!string.IsNullOrWhiteSpace(metadata.Artist))
                    lines.Add("Исполнитель: " + metadata.Artist);
                if (!string.IsNullOrWhiteSpace(metadata.Album))
                    lines.Add("Альбом: " + metadata.Album);
                if (!string.IsNullOrWhiteSpace(metadata.Year))
                    lines.Add("Год: " + metadata.Year);
            }
            metaLabel.Text = lines.Count > 0 ? string.Join("\n", lines) : "";
        }

        private void ClearSongCover()
        {
            System.Drawing.Image old = SongCoverPictureBox.Image;
            SongCoverPictureBox.Image = null;
            SongMetaLabel.Text = "";
            SongMetaLabel.AccessibleName = "";
            toolTip1.SetToolTip(SongMetaLabel, "");
            if (old != null)
            {
                old.Dispose();
            }
        }

        //Separate from coverArtRequestGeneration (the Выбор песен tab's own counter) - imports
        //can be triggered from several different places (VP url/paste/genre, MIDI file), any of
        //which could overlap with a Выбор песен selection in flight, and the two panels update
        //independently of one another.
        private int mainCoverArtRequestGeneration = 0;

        /// <summary>
        /// A raw MIDI filename makes a poor search term as-is: underscores standing in for
        /// spaces, and (for files from midifind.com specifically - see the MIDI файлы tab) often
        /// a trailing "MIDIfind_com_" source credit once those underscores are gone there's no
        /// bracket or parenthesis left around it for AlbumArtClient/GetSongBpmClient's own
        /// candidate-cleaning to catch. This runs before any of that, once, right where the title
        /// is first read from the file.
        /// </summary>
        private static string CleanMidiFileNameForTitle(string fileNameWithoutExtension)
        {
            string title = fileNameWithoutExtension.Replace('_', ' ');
            title = System.Text.RegularExpressions.Regex.Replace(title, @"\s{2,}", " ").Trim();
            title = System.Text.RegularExpressions.Regex.Replace(
                title, @"\s+MIDIfind\s*\.?\s*com\s*$", "", System.Text.RegularExpressions.RegexOptions.IgnoreCase).Trim();
            return title;
        }

        private Task UpdateMainSongCoverAsync(string title, string artist)
        {
            return UpdateStudioMetadataAsync(title, artist);
        }

        private async Task LoadSelectedGenreSongAsync()
        {
            var song = GenreSongListBox.SelectedItem as VirtualPianoCategorySong;
            if (song == null) { SetGenreStatus("Сначала выберите песню.", true); return; }
            bool append = GenreAppendCheckBox.Checked;
            await StopGenreCatalogReadAsync();
            if (isClosing || IsDisposed || catalogCacheCleanup311) return;
            await RunImportActionAsync(token => LoadVirtualPianoUrlAsync(song.Url, append, SetGenreStatus), SetGenreStatus);
        }

        #endregion

        #region Segment playback and playlist

        /// <summary>
        /// This is called when we click the PlaySelectionButton. Temporarily swaps in just the
        /// highlighted text as the song to play (so a specific excerpt can be practiced/tested
        /// without deleting everything around it), then restores the full song from
        /// NoteTextBox.Text - which is never itself modified by this - once done.
        /// </summary>
        private async void PlaySelectionButton_Click(object sender, EventArgs e)
        {
            long acceptedStartEpoch = studioShortcutOrder3123.CaptureStart();
            if (IsDocumentBusy() || !await FlushEditorAsync()) return;
            if (!studioShortcutOrder3123.IsCurrent(acceptedStartEpoch)) return;
            int sourceStart, sourceLength; GetNotationSelection(NoteTextBox, out sourceStart, out sourceLength);
            string selectedText = GetSelectedNotationSource(NoteTextBox);
            if (string.IsNullOrWhiteSpace(selectedText)) { SetPlaylistStatus("Выделите ноты для автоматического воспроизведения фрагмента.", true); return; }
            await StartManagedPlaybackWithOrder3123Async(false, selectedText, sourceStart, IntPtr.Zero, acceptedStartEpoch);
        }

        /// <summary>
        /// Keeps a value saved in a playlist entry from throwing if it's outside a NumericUpDown's
        /// configured Minimum/Maximum (this can't normally happen from the Settings tab itself,
        /// but a hand-edited or older save file could contain anything).
        /// </summary>
        private void BindTimingNumeric3180(NumericUpDown box, int value)
        {
            decimal target = ClampToNumericRange(value, box);
            // Value assignment can raise ValueChanged before it replaces pending
            // edit text. The existing handlers read Value and would then parse
            // that old text back into the document. Publish the authoritative
            // text first, so native validation and those same handlers agree.
            // Keep normal ValueChanged/manual-profile behavior; isLoading alone
            // cannot prevent NumericUpDown itself from parsing stale text.
            box.Text = target.ToString(System.Globalization.CultureInfo.CurrentCulture);
            box.Value = target;
        }

        private decimal ClampToNumericRange(int value, NumericUpDown box)
        {
            if (value < box.Minimum) return box.Minimum;
            if (value > box.Maximum) return box.Maximum;
            return value;
        }

        /// <summary>
        /// Shows a status message about the playlist on the Main tab, in red for errors.
        /// </summary>
        private void SetPlaylistStatus(string text, bool isError)
        {
            if (isError) text += " · код " + QueueOperationErrorReport("Студия и библиотека", text);
            studioIssue3130 = isError ? UserFacingIssue3130.Describe("studio", text) : null;
            PlaylistStatusLabel.ForeColor = isError ? StudioTheme.Error : StudioTheme.Text;
            PlaylistStatusLabel.Text = studioIssue3130 == null ? text : studioIssue3130.DisplayText;
            toolTip1.SetToolTip(PlaylistStatusLabel, text);
            RefreshStudioIssueActions3130();
        }

        private bool IsDocumentBusy() { return isClosing || importBusy || audioCalibrationPreparing39 || IsAnythingPlaying(); }

        private CancellationToken CurrentImportToken
        {
            get { return importCancellation == null ? CancellationToken.None : importCancellation.Token; }
        }

        private void PostToUi(Action action)
        {
            if (isClosing || IsDisposed || !IsHandleCreated) return;
            try
            {
                if (InvokeRequired) BeginInvoke((MethodInvoker)(() => { if (!isClosing && !IsDisposed) action(); }));
                else action();
            }
            catch (InvalidOperationException) { }
        }

        private void SetDocumentBusyControls()
        {
            if (IsDisposed) return;
            bool busy = IsDocumentBusy();
            RefreshStudioOperationState3180();
            NoteTextBox.ReadOnly = busy;
            ClearNotesButton.Enabled = !busy;
            LoadButton.Enabled = !busy;
            SaveButton.Enabled = !busy && !editorHasError && !editorPreparationPending;
            SaveToPlaylistButton.Enabled = !busy && !editorHasError && !editorPreparationPending;
            if (studioExecutionScope != null) studioExecutionScope.Enabled = !busy && !editorPreparationPending;
            PlaySelectionButton.Enabled = !busy && !editorHasError && !editorPreparationPending;
            PlayPlaylistButton.Enabled = !busy && !editorHasError && !editorPreparationPending;
            PlayButton.Enabled = !isClosing && !importBusy && !audioCalibrationPreparing39 && !IsAnythingPlaying() && !editorHasError && !editorPreparationPending;
            if (studioPrepareGameButton3175 != null)
                studioPrepareGameButton3175.Enabled = !busy && !preparingStableGameInput3161 && !editorHasError && !editorPreparationPending;
            StopButton.Enabled = !isClosing;
            LoopCheckBox.Enabled = !busy;
            foreach (Control input in new Control[] {
                StartKeyTextBox, StopKeyTextBox, NormalDelayBox, FastDelayBox, SingleKeyHoldBox,
                ChordDelayBox, MaxNotesBox, BurstGapBox, LowerTempoButton, RaiseTempoButton,
                ApplyTempoToCustomizationCheckBox, CustomDelayCharacterBox, CustomDelayTimeBox,
                AddDelayButton, RemoveDelayButton, RemoveAllDelayButton, CustomDelayLowerTempoButton,
                CustomDelayRaiseTempoButton, CustomNoteCharacterBox, CustomNoteNewCharacterBox,
                AddNoteButton, RemoveNoteButton, RemoveAllNotesButton, CustomNoteListBox, DelayListBox,
                VPSearchTextBox, VPSearchButton, VPLoadSelectedButton, VPResultsListBox, VPUrlTextBox,
                VPLoadUrlButton, VPPasteTextBox, VPPasteDifficultyBox, VPPasteLoadButton,
                GenreComboBox, LoadGenreButton, ArtistListBox, GenreSongListBox, GetSongBpmApiKeyBox,
                BpmLookupTitleBox, BpmLookupArtistBox, FindBpmButton, CheckApiKeyButton })
                input.Enabled = !busy;
            groupBox2.Enabled = groupBox3.Enabled = !busy;
            groupBox4.Enabled = groupBox5.Enabled = timingGroupBox.Enabled = bpmLookupGroup.Enabled = !busy;
            vpGroupSearch.Enabled = vpGroupUrl.Enabled = vpGroupPaste.Enabled = !busy;
            VPImportMidiButton.Enabled = !busy;
            VPAppendCheckBox.Enabled = !busy;
            SpeedMultiplierBox.Enabled = !busy;
            AutoMidiOctaveCheckBox.Enabled = !busy;
            MidiOctaveOffsetBox.Enabled = !busy && !AutoMidiOctaveCheckBox.Checked;
            genreSelectGroup.Enabled = genreArtistGroup.Enabled = genreSongGroup.Enabled = !busy;
            LoadGenreSongButton.Enabled = GenreAppendCheckBox.Enabled = !busy;
            FindBpmButton.Enabled = !busy && !bpmLookupBusy;
            CheckApiKeyButton.Enabled = !busy && !apiKeyCheckBusy;
            SetPlaybackOptionAvailability(busy);
            SetOnlineBusy(busy);
            SetPreviewControlAvailability();
            RefreshKeyboardTargetControls();
            SetPlaylistControlAvailability();
            RefreshStudioReadiness();
            RefreshStudioIssueActions3130();
            RefreshGamePauseControls31710();
            RefreshManualPianoControls31710();
            PublishStudioShortcutSnapshot();
        }

        private bool FlushEditor()
        {
            editorParseTimer.Stop();
            if (editorDirty || editorHasError) MakeSong();
            if (!editorHasError) return true;
            SetPlaylistStatus("Исправьте ноты перед воспроизведением или сохранением: " + editorErrorMessage, true);
            return false;
        }

        private bool TryReadCharacter(TextBox field, string message, out char character)
        {
            character = '\0';
            if (IsDocumentBusy()) return false;
            if (field.Text.Length == 1) { character = field.Text[0]; return true; }
            SetPlaylistStatus(message, true);
            if (tabControl1.SelectedTab == CustomizeTabButton) SetCustomizationStatus(message, true);
            field.Focus();
            return false;
        }

        private void RefreshNotationRules()
        {
            if (IsDocumentBusy()) return;
            if (!Autoplayer.IsTimedSong) MakeSong();
            UpdateCustomNoteListBox();
            UpdateDelayListBox();
        }

        private bool IsPlaylistEntryPath(string path)
        {
            if (string.IsNullOrWhiteSpace(path) || !EnsurePlaylistLibrary()) return false;
            try { return playlistLibrary.FindPath(path) != null; }
            catch (Exception) { return false; }
        }

        private void RestoreHotkeys()
        {
            var settings = Properties.Settings.Default;
            StudioHotkeyDefaults31710.Resolve(settings.StartHotkey, settings.StopHotkey, settings.PauseHotkey,
                settings.PauseHotkeyMigrationVersion31710, out startKey, out stopKey, out pauseKey);
            UpdateHotkeyCaptions();
        }

        private static bool IsValidHotkey(Keys key)
        {
            return StudioHotkeyDefaults31710.IsValid(key);
        }

        private void CaptureHotkey(KeyEventArgs args, bool starting)
        {
            args.SuppressKeyPress = true;
            if (IsDocumentBusy() || args.Modifiers != Keys.None || !IsValidHotkey(args.KeyCode)) return;
            if (args.KeyCode == (starting ? stopKey : startKey) || args.KeyCode == pauseKey)
            {
                SetPlaylistStatus("Для запуска, паузы и остановки нужны разные клавиши.", true);
                return;
            }
            if (starting) startKey = args.KeyCode; else stopKey = args.KeyCode;
            UpdateHotkeyCaptions();
            SetPlaylistStatus("Горячие клавиши: " + startKey + " — играть, " + pauseKey + " — пауза / продолжение, " + stopKey + " — остановить.", false);
        }

        private void UpdateHotkeyCaptions()
        {
            if (updatingHotkeys || startKey == Keys.None || stopKey == Keys.None) return;
            updatingHotkeys = true;
            try
            {
                StartKeyTextBox.Text = startKey.ToString();
                StopKeyTextBox.Text = stopKey.ToString();
                PlayButton.Text = "Играть в игре";
                StopButton.Text = "Стоп";
                toolTip1.SetToolTip(PlayButton, "Играть в выбранном окне · " + startKey + ". Кнопка переводит фокус в игру после отсчёта.");
                toolTip1.SetToolTip(StopButton, "Остановить исполнение или прослушивание · " + stopKey + " останавливает клавиши в игре.");
                PianoOnlineStartButton.Text = "Прослушать";
                PianoOnlineStopButton.Text = "Стоп";
                RefreshStudioShortcutScope();
                RefreshOutputSummary();
                UpdateShortcutHelp();
                RefreshPreviewIdleState();
                RefreshGamePauseControls31710();
            }
            finally { updatingHotkeys = false; }
        }

        private void SaveUserSettings()
        {
            var settings = Properties.Settings.Default;
            settings.GetSongBpmApiKey = GetSongBpmApiKeyBox.Text.Trim();
            settings.SpeedMultiplier = 1;
            settings.SingleKeyHoldMs = manualHoldMs;
            settings.ChordInternalDelayMs = manualModifierLeadMs;
            settings.MaxNotesPerBurst = manualBurstSize;
            settings.BurstGapMs = manualBurstGapMs;
            settings.StartHotkey = startKey.ToString();
            settings.StopHotkey = stopKey.ToString();
            settings.PauseHotkey = pauseKey.ToString();
            settings.PauseHotkeyMigrationVersion31710 = 1;
            settings.LoopEnabled = LoopCheckBox.Checked;
            settings.AutoMidiOctave = AutoMidiOctaveCheckBox.Checked;
            settings.MidiOctaveOffset = (int)MidiOctaveOffsetBox.Value;
            settings.ApplyTempoToCustomization = ApplyTempoToCustomizationCheckBox.Checked;
            settings.CustomizedPauseCharacters = new string(manuallyCustomizedPauseChars.OrderBy(c => c).ToArray());
            settings.LastSongTitle = lastLoadedSongTitle ?? "";
            settings.LastSongSource = currentPlaylistSource ?? "";
            settings.LastSongSourceKind = currentPlaylistKind ?? "";
            settings.CurrentPlaylistEntryPath = currentPlaylistEntryPath ?? "";
            settings.DraftNotation = editorHasError || editorDirty ? GetNotationViewSource(NoteTextBox) : "";
            NormalizeKeyboardOutputPreferences(settings);
            settings.AutoTuneKeyboard = AutoTuneKeyboardCheckBox.Checked;
            settings.TempoChangesExplicitlyAllowed = explicitTempoChangesSelected3162
                && Autoplayer.KeyboardMode == KeyboardPlaybackMode.ReliableInput;
            settings.KeyboardMode = settings.TempoChangesExplicitlyAllowed ? "ReliableInput" : "PreserveTempo";
            settings.HasRunBefore = true;
            settings.Save();
        }

        private Task RunImportActionAsync(Func<CancellationToken, Task> action, Action<string, bool> status)
        {
            return RunUiOperationAsync(action, status, true);
        }

        private Task RunReadOnlyOperationAsync(Func<CancellationToken, Task> action, Action<string, bool> status)
        {
            return RunUiOperationAsync(action, status, false);
        }

        private async Task RunUiOperationAsync(Func<CancellationToken, Task> action, Action<string, bool> status, bool requireValidEditor)
        {
            if (IsDocumentBusy()) { if (!isClosing) status("Дождитесь завершения операции или нажмите «Стоп».", true); return; }
            if (requireValidEditor && !await FlushEditorAsync())
            {
                status("В студии есть ошибка в нотах: " + editorErrorMessage + ". Исправьте или очистите текст перед заменой композиции.", true);
                return;
            }
            if (IsDocumentBusy()) return;
            importBusy = true;
            importCancellation = new CancellationTokenSource();
            SetDocumentBusyControls();
            importTask = ExecuteImportActionAsync(action, status, importCancellation);
            await importTask;
        }

        private async Task ExecuteImportActionAsync(Func<CancellationToken, Task> action, Action<string, bool> status, CancellationTokenSource cancellation)
        {
            try { await action(cancellation.Token); }
            catch (OperationCanceledException) { if (!isClosing) status("Загрузка отменена. Текущая композиция сохранена.", false); }
            catch (Exception error) { if (!isClosing) status("Не удалось загрузить: " + error.Message, true); }
            finally
            {
                isLoading = false;
                importBusy = false;
                importCancellation = null;
                cancellation.Dispose();
                if (!isClosing) SetDocumentBusyControls();
            }
        }

        private Task StartManagedPlaybackAsync(bool playlist, string selectedText, int selectionStart, IntPtr requestedTarget = default(IntPtr))
        { return StartManagedPlaybackWithOrder3123Async(playlist, selectedText, selectionStart, requestedTarget, studioShortcutOrder3123.CaptureStart()); }

        private async Task StartManagedPlaybackWithOrder3123Async(bool playlist, string selectedText, int selectionStart,
            IntPtr requestedTarget, long acceptedStartEpoch)
        {
            if (!studioShortcutOrder3123.IsCurrent(acceptedStartEpoch)
                || !Enabled || tabControl1.SelectedTab != MainTabPage || IsDocumentBusy() || !await FlushEditorAsync()) return;
            if (!studioShortcutOrder3123.IsCurrent(acceptedStartEpoch)
                || IsDocumentBusy() || isClosing || tabControl1.SelectedTab != MainTabPage) return;
            if (!playlist && !Autoplayer.HasPlayableSong)
            {
                SetPlaylistStatus(Autoplayer.HasNativeMidiEvents
                    ? "В этой MIDI-партии нет доступных клавиш. Откройте MIDI заново и выберите другие дорожки или октаву."
                    : "Загрузите композицию или введите ноты.", true);
                return;
            }
            if (playlist) CapturePlaylistPlaybackSnapshot();
            playbackCancellation = new CancellationTokenSource();
            NeonSessionStarted3180(playbackCancellation, 0, lastLoadedSongTitle ?? MainSongMetaLabel.Text, false, false);
            managedPlaybackStop3175 = new PlaybackStopSignal3175();
            songRecognitionQueue3170?.SetPlaybackBusy(true);
            PublishStudioShortcutSnapshot();
            if (!studioShortcutOrder3123.IsCurrent(acceptedStartEpoch)) playbackCancellation.Cancel();
            lastPlaybackFocusLost3183 = false;
            lastPlaybackError = null;
            isPlaylistPlaying = playlist;
            isSelectionPlaying = selectedText != null;
            SetDocumentBusyControls();
            playbackTask = RunManagedPlaybackAsync(playlist, selectedText, selectionStart, playbackCancellation, requestedTarget, managedPlaybackStop3175);
            await playbackTask;
        }

        private async Task RunManagedPlaybackAsync(bool playlist, string selectedText, int selectionStart, CancellationTokenSource cancellation, IntPtr requestedTarget,
            PlaybackStopSignal3175 stopSignal)
        {
            var fullDocument = Autoplayer.CaptureDocument();
            StudioDraft previousPlaylistDraft = playlist ? CaptureStudioDraft(fullDocument) : null;
            string completion = "Воспроизведение завершено.";
            bool failed = false, completedPlayback = false;
            double maximumLateness = 0;
            try
            {
                CancellationToken token = cancellation.Token;
                if (selectedText != null)
                {
                    int selectionOffset = selectionStart;
                    if (Autoplayer.IsTimedSong)
                    {
                        int end = selectionStart + selectedText.Length;
                        for (int i = 0; i < Autoplayer.SongEntryStart.Count; i++)
                            if (Autoplayer.SongEntryStart[i] < end && Autoplayer.SongEntryStart[i] + Autoplayer.SongEntryLength[i] > selectionStart)
                            { selectionOffset = Autoplayer.SongEntryStart[i]; break; }
                    }
                    SongDocument selection = Autoplayer.CaptureSelection(selectionStart, selectedText.Length);
                    Autoplayer.RestoreDocument(selection);
                    for (int i = 0; i < Autoplayer.SongEntryStart.Count; i++) Autoplayer.SongEntryStart[i] += selectionOffset;
                }
                token.ThrowIfCancellationRequested();
                await PreparePlaybackOutputAsync(!playlist, token);
                IntPtr capturedTarget = await CapturePlaybackTargetAsync(requestedTarget, token);
                uint capturedProcess = PlaybackWindows.GetProcessId(capturedTarget);
                gamePauseTarget31710 = capturedTarget; gamePauseTargetProcess31710 = capturedProcess;
                Autoplayer.FocusValidator = () => IsCapturedTargetCurrent(capturedTarget, capturedProcess);
                // Foreground and target identity are different conditions. The
                // former gates every new attack; the latter allows a safe pause.
                Autoplayer.PauseForOwnerFocus31710 = () => CanKeepGamePause3183(capturedTarget, capturedProcess);
                SetPlaylistStatus("Играет в выбранном окне. " + pauseKey + " — пауза / продолжение; при переключении окон — пауза.", false);
                pianoModeLabel.Text = "Автоматическая игра на клавиатуре в выбранном окне.";
                token.ThrowIfCancellationRequested();
                using (token.Register(() => Autoplayer.StopSong(stopSignal.CancellationCause)))
                {
                    if (playlist)
                    {
                        using (var draft = await StageStudioDraftAsync(previousPlaylistDraft, token))
                        {
                            playlistInitialDraft = draft;
                            try { maximumLateness = await RunPlaylistAsync(GetPlaylistFiles(), token); }
                            finally { playlistInitialDraft = null; }
                        }
                        completedPlayback = true;
                    }
                    else
                    {
                        var previousReport = Autoplayer.LastPlaybackReport;
                        long playbackRevision = Autoplayer.CurrentDocumentRevision;
                        try { await Autoplayer.StartPlaybackAsync(true); }
                        finally { completedPlayback = NeonCaptureKeyboardResult3180(cancellation, previousReport, playbackRevision); }
                        maximumLateness = Autoplayer.LastPlaybackLatenessMs;
                    }
                }
                token.ThrowIfCancellationRequested();
                if (!string.IsNullOrEmpty(lastPlaybackError))
                {
                    completedPlayback = false; completion = lastPlaybackError;
                    failed = !lastPlaybackFocusLost3183;
                }
                else if (!completedPlayback && Autoplayer.FocusValidator != null && !Autoplayer.FocusValidator())
                { completion = "Остановлено: выбранное окно потеряло фокус."; }
                if (completedPlayback && !failed && completion == "Воспроизведение завершено.")
                    completion += " Макс. отставание от плана: " + maximumLateness.ToString("0.0") + " мс.";
            }
            catch (OperationCanceledException error) { completedPlayback = false; completion = cancellation.IsCancellationRequested ? "Воспроизведение остановлено." : error.Message; }
            catch (AutoplayerTargetNotFoundException error) { completedPlayback = false; completion = error.Message; }
            catch (Exception error) { completion = "Не удалось проиграть: " + error.Message; failed = true; }
            finally
            {
                try { await Autoplayer.StopPlaybackAsync(); }
                catch (Exception error) { failed = true; completion = "Ошибка завершения воспроизведения: " + error.Message; }
                if (completedPlayback && !failed && Autoplayer.LastPlaybackReport != null && Autoplayer.LastPlaybackReport.SentAttacks > 0)
                    await CompleteStudioGuideAsync();
                if (selectedText != null) Autoplayer.RestoreDocument(fullDocument);
                Autoplayer.Loop = LoopCheckBox.Checked;
                Autoplayer.FocusValidator = null;
                Autoplayer.PauseForOwnerFocus31710 = null;
                gamePauseTarget31710 = IntPtr.Zero; gamePauseTargetProcess31710 = 0;
                isPlaylistPlaying = false;
                if (playlist) ClearPlaylistPlaybackSnapshot();
                isSelectionPlaying = false;
                NeonSessionEnded3180(cancellation, completedPlayback && !cancellation.IsCancellationRequested, failed, completion);
                playbackCancellation = null;
                managedPlaybackStop3175 = null;
                PublishStudioShortcutSnapshot();
                cancellation.Dispose();
                ResetPianoMonitor();
                if (!isClosing)
                {
                    if (selectedText != null) RefreshDocumentModeControls();
                    ClearNoteHighlightOnUiThread();
                    if (selectedText != null && selectionStart >= 0 && selectionStart + selectedText.Length <= GetNotationViewSource(NoteTextBox).Length)
                        SelectNotationSourceRange(NoteTextBox, selectionStart, selectedText.Length);
                    SetDocumentBusyControls();
                    if (failed && !string.IsNullOrEmpty(lastPlaybackError))
                    { ErrorLabel.Text = completion; ErrorLabel.Show(); }
                    SetPlaylistStatus(completion, failed);
                }
            }
        }

        private Task StopManagedPlaybackAsync()
        { return StopManagedPlaybackWithCause3175Async(PlaybackStopCause3175.StopButton); }

        private async Task StopManagedPlaybackWithCause3175Async(PlaybackStopCause3175 cause)
        {
            studioShortcutOrder3123.RecordStop();
            bool wasPreview = IsLocalPreviewActive;
            importCancellation?.Cancel();
            // Both operations capture their current owners before either cleanup
            // yields. An older preview Stop cannot acquire a later Studio session.
            Task previewStop = StopLocalPreviewAsync();
            Task recognitionPreviewStop = StopSongRecognitionPreview3170Async();
            Task studioStop = StopStudioPlaybackWithCause3175Async(cause);
            await Task.WhenAll(previewStop, recognitionPreviewStop, studioStop);
            if (!wasPreview) ResetPianoMonitor();
        }

        #endregion
    }
}
