using System;
using System.Drawing;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private MusicPianoRoll studioMusicRoll;
        private StudioButton studioOverviewButton, studioKeysButton;
        private Label studioEmptyScore;
        private Panel studioOverviewState;
        private Label studioOverviewStatus;
        private Button studioOverviewRetry;
        private CancellationTokenSource studioOverviewCancellation;
        private Task studioOverviewTask = Task.CompletedTask;
        private long studioOverviewRevision = -1;
        private long studioOverviewRequestedRevision = -1, studioOverviewFailedRevision = -1;
        private volatile bool studioNotationHighlightEnabled = true;
        private bool? studioEmptyVisible3163, studioMusicVisible3163, studioTextVisible3163,
            studioOverviewStateVisible3163, studioOverviewRetryVisible3163, studioContinueVisible3163;
        private Func<SongDocument, CancellationToken, Task<PianoRollViewData>> studioOverviewPreparer = (snapshot, token) => Task.Run(() =>
        {
            token.ThrowIfCancellationRequested();
            var prepared = SongDocumentCodec.Prepare(snapshot);
            token.ThrowIfCancellationRequested();
            var timeline = PlaybackTimeline.Create(prepared, false, token);
            return PianoRollViewData.Prepare(timeline, 0, timeline.DurationMs, token);
        }, token);

        private Control CreateStudioScoreHost39()
        {
            var host = new Panel { Dock = DockStyle.Fill, Margin = new Padding(3), Name = "StudioScoreHost" };
            NoteTextBox.Dock = DockStyle.Fill; NoteTextBox.Margin = Padding.Empty;
            studioMusicRoll = new MusicPianoRoll { Name = "StudioMusicOverview", Dock = DockStyle.Fill, Visible = false };
            studioEmptyScore = new Label { Name = "StudioEmptyScore", Dock = DockStyle.Fill, TextAlign = ContentAlignment.MiddleCenter,
                Text = "Откройте MIDI или ноты\nНажмите здесь, чтобы ввести ноты вручную.", Cursor = Cursors.Hand };
            studioEmptyScore.Click += (s, e) =>
            {
                BeginStudioManualEntry39();
            };
            host.Controls.Add(NoteTextBox); host.Controls.Add(studioMusicRoll); host.Controls.Add(studioEmptyScore);
            host.Controls.Add(CreateStudioContinueCard3130());
            studioOverviewState = new Panel { Name = "StudioOverviewState", Dock = DockStyle.Fill, Visible = false };
            studioOverviewStatus = new Label { Name = "StudioOverviewStatus", Dock = DockStyle.Fill,
                TextAlign = ContentAlignment.MiddleCenter, Padding = new Padding(18) };
            studioOverviewRetry = new StudioButton { Name = "StudioOverviewRetry", Text = "Повторить подготовку обзора",
                Dock = DockStyle.Bottom, Height = 38, Visible = false };
            studioOverviewRetry.Click += (s, e) =>
            {
                studioOverviewFailedRevision = -1;
                RefreshStudioOverview39();
            };
            studioOverviewState.Controls.Add(studioOverviewStatus); studioOverviewState.Controls.Add(studioOverviewRetry);
            host.Controls.Add(studioOverviewState);
            Disposed += (s, e) => { studioOverviewCancellation?.Cancel(); };
            return host;
        }

        private Control CreateStudioNotationFooter39()
        {
            var footer = Grid(2, 1); footer.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            footer.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 192));
            AddFill(footer, studioNotationHint, 0, 0);
            var choices = Grid(2, 1);
            choices.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50));
            choices.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50));
            studioOverviewButton = new StudioButton { Name = "StudioOverviewButton", Text = "Обзор", AccessibleName = "Музыкальный обзор" };
            studioKeysButton = new StudioButton { Name = "StudioKeysButton", Text = "Клавиши", AccessibleName = "Текстовые клавиши" };
            studioOverviewButton.Click += async (s, e) => await SelectStudioNotationViewAsync(true);
            studioKeysButton.Click += async (s, e) => await SelectStudioNotationViewAsync(false);
            AddFill(choices, studioOverviewButton, 0, 0); AddFill(choices, studioKeysButton, 1, 0);
            toolTip1.SetToolTip(studioOverviewButton, "Показать музыкальную партию. Ноты, позиция и звук не меняются.");
            toolTip1.SetToolTip(studioKeysButton, "Показать клавиши. Для изменения MIDI используйте «Редактировать как текст…».");
            AddFill(footer, choices, 1, 0); return footer;
        }

        private int StudioNotationChoicesWidth3151()
        {
            // Both segments have equal width. Reserve the wider complete
            // caption, including the real GDI padding and both nested margins.
            // A fixed 200 px footer left "Клавиши" only 64 px of text space.
            int segment = Math.Max(studioOverviewButton.GetPreferredSize(Size.Empty).Width + studioOverviewButton.Margin.Horizontal,
                studioKeysButton.GetPreferredSize(Size.Empty).Width + studioKeysButton.Margin.Horizontal);
            Control choices = studioKeysButton.Parent;
            return segment * 2 + (choices == null ? 0 : choices.Margin.Horizontal + choices.Padding.Horizontal);
        }

        private async Task SelectStudioNotationViewAsync(bool overview)
        {
            if (isClosing || IsDisposed || (overview && !Autoplayer.IsTimedSong)) return;
            if (studioLayoutPreference.MusicalOverview == overview) return;
            studioLayoutPreference.MusicalOverview = overview;
            RefreshStudioOverview39();
            await SaveStudioLayoutPreferenceAsync();
        }

        private static void SetStudioViewButton(StudioButton button, bool selected)
        {
            if (button == null) return;
            var role = selected ? StudioButtonRole.Primary : StudioButtonRole.Normal;
            if (button.Role == role) return;
            button.Role = role;
            button.AccessibleDescription = selected ? "Выбранный вид нот" : "Переключить вид нот";
            button.Invalidate();
        }

        private static bool SetStudioSurfaceVisible3163(Control surface, bool visible, ref bool? applied)
        {
            // These surfaces have one visibility owner. Keep the requested state
            // separately from Visible, whose getter includes hidden ancestors.
            // The first assignment records hide even before Show; subsequent
            // identical requests do not trigger hidden-parent layout repeatedly.
            if (applied == visible) return false;
            applied = visible;
            surface.Visible = visible;
            return true;
        }

        private void RefreshStudioOverview39()
        {
            if (studioMusicRoll == null || isClosing || IsDisposed) return;
            long revision = Autoplayer.CurrentDocumentRevision;
            ReleaseStaleStudioOverview39(revision);
            if (tabControl1.SelectedTab != MainTabPage) return;
            bool timed = Autoplayer.IsTimedSong, hasMusic = Autoplayer.HasPlayableSong;
            RefreshStudioGuide39();
            RefreshStudioFlow3130();
            bool empty = !hasMusic && NoteTextBox.TextLength == 0;
            // Visible includes every ancestor's visibility. During Load (or a
            // hidden page transition) it cannot tell us which surface has been
            // requested. Publish the model's state even while the host is hidden.
            bool continueCard = empty && !NoteTextBox.ContainsFocus && studioContinueCard3130 != null;
            bool emptyHint = empty && !NoteTextBox.ContainsFocus && !continueCard;
            SetStudioSurfaceVisible3163(studioEmptyScore, emptyHint, ref studioEmptyVisible3163);
            bool overview = !empty && timed && studioLayoutPreference.MusicalOverview;
            studioOverviewButton.Enabled = timed;
            SetStudioViewButton(studioOverviewButton, timed && studioLayoutPreference.MusicalOverview);
            SetStudioViewButton(studioKeysButton, !timed || !studioLayoutPreference.MusicalOverview);
            SetStudioSurfaceVisible3163(studioMusicRoll, overview, ref studioMusicVisible3163);
            bool textVisible = (!empty || NoteTextBox.ContainsFocus) && !overview;
            SetStudioSurfaceVisible3163(NoteTextBox, textVisible, ref studioTextVisible3163);
            studioNotationHighlightEnabled = !overview && !empty;
            if (!overview) { SetStudioSurfaceVisible3163(studioOverviewState, false, ref studioOverviewStateVisible3163); return; }
            if (revision == studioOverviewRevision)
            {
                SetStudioSurfaceVisible3163(studioOverviewState, false, ref studioOverviewStateVisible3163);
                studioMusicRoll.PositionMs = GetMusicPositionForCurrentDocument39();
                return;
            }
            if (SetStudioSurfaceVisible3163(studioOverviewState, true, ref studioOverviewStateVisible3163))
                studioOverviewState.BringToFront();
            bool failed = revision == studioOverviewFailedRevision;
            SetStudioSurfaceVisible3163(studioOverviewRetry, failed, ref studioOverviewRetryVisible3163);
            studioOverviewStatus.Text = failed
                ? "Обзор не подготовлен. Ноты сохранены.\nПовторите подготовку или откройте «Клавиши»."
                : "Подготавливаю обзор…\nМожно переключиться на «Клавиши».";
            if (failed || (studioOverviewCancellation != null && studioOverviewRequestedRevision == revision)) return;
            studioOverviewCancellation?.Cancel();
            var cancellation = CancellationTokenSource.CreateLinkedTokenSource(lifetimeCancellation.Token);
            studioOverviewCancellation = cancellation;
            long capturedRevision; SongDocument snapshot = Autoplayer.CaptureViewSnapshot(out capturedRevision);
            studioOverviewRequestedRevision = capturedRevision;
            studioMusicRoll.SetPreparedTimeline(null);
            studioOverviewTask = PrepareStudioOverview39Async(snapshot, capturedRevision, cancellation);
        }

        private void ReleaseStaleStudioOverview39(long revision)
        {
            // Loading ordinary text or another document must also release the
            // previous MIDI's hidden voices/index. Toggling views of the same
            // revision deliberately keeps the prepared overview for fast reuse.
            if (studioOverviewRevision >= 0 && studioOverviewRevision != revision)
            {
                studioMusicRoll?.SetPreparedTimeline(null);
                studioOverviewRevision = -1;
            }
            if (studioOverviewCancellation != null && studioOverviewRequestedRevision != revision)
            {
                var previous = studioOverviewCancellation;
                studioOverviewCancellation = null; studioOverviewRequestedRevision = -1;
                previous.Cancel();
            }
            if (studioOverviewFailedRevision != revision) studioOverviewFailedRevision = -1;
        }

        private double GetMusicPositionForCurrentDocument39()
        {
            if (ManualPianoSessionIdentity31710 != null && ManualPianoPlaybackSnapshot31710 != null)
                return Math.Max(0, ManualPianoPlaybackSnapshot31710.GuidePositionMs);
            if (localPreviewStartedInStudio3130 && IsLocalPreviewActive && !localPreviewFromCatalog
                && previewDisplayGeneration == documentGeneration && localPreviewSession != null)
                return Math.Max(0, Math.Min(PreviewDuration(localPreviewSession), localPreviewSession.PositionMs));
            // The source document remains authoritative; drawing a view never
            // changes playback or selects a fragment.
            return Math.Max(0, Autoplayer.IsPlaying ? Autoplayer.CurrentPlaybackPositionMs
                : CapturePlaylistMusicPosition() * CurrentMusicTempoScale());
        }

        private async Task PrepareStudioOverview39Async(SongDocument snapshot, long revision, CancellationTokenSource owner)
        {
            CancellationToken token = owner.Token;
            try
            {
                var data = await studioOverviewPreparer(snapshot, token);
                token.ThrowIfCancellationRequested();
                if (!isClosing && !IsDisposed && revision == Autoplayer.CurrentDocumentRevision && ReferenceEquals(owner, studioOverviewCancellation))
                {
                    studioMusicRoll.SetPreparedTimeline(data);
                    studioMusicRoll.PositionMs = GetMusicPositionForCurrentDocument39();
                    studioOverviewRevision = revision;
                    neonPreparedDuration3180 = data == null ? 0 : Math.Max(0, data.Duration);
                    neonPreparedDurationRevision3180 = revision;
                    studioOverviewFailedRevision = -1;
                    SetStudioSurfaceVisible3163(studioOverviewState, false, ref studioOverviewStateVisible3163);
                }
            }
            catch (OperationCanceledException) { }
            catch (Exception error)
            {
                if (!isClosing && !IsDisposed && ReferenceEquals(owner, studioOverviewCancellation)
                    && revision == Autoplayer.CurrentDocumentRevision)
                {
                    studioOverviewFailedRevision = revision;
                    SetPlaylistStatus("Обзор пока недоступен: " + error.Message + ". Ноты сохранены; можно повторить подготовку.", true);
                }
            }
            finally
            {
                if (ReferenceEquals(owner, studioOverviewCancellation))
                {
                    studioOverviewCancellation = null;
                    studioOverviewRequestedRevision = -1;
                }
                owner.Dispose();
            }
        }
    }
}
