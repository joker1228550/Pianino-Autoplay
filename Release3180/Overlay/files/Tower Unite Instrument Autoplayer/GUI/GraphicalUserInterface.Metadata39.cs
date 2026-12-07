using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private SongMetadataService metadataService;
        private ContextMenuStrip studioMetadataMenu;
        private string studioMetadataIdentity;
        private long studioMetadataRevision = -1;
        private bool metadata39Initialized;
        internal event Action<string> MetadataChanged39;
        internal SongMetadataService MetadataService
        {
            get
            {
                if (metadataService == null)
                {
                    bool offline = Environment.GetEnvironmentVariable("PIANINO_OFFLINE_METADATA") == "1";
                    metadataService = offline
                        ? new SongMetadataService(Path.Combine(WorkbenchFolder, "metadata"), (t, a, c) => Task.FromResult<SongMetadata>(null), (r, c) => Task.FromResult<SongMetadata>(null),
                            automaticCoverDirectory: WorkspaceStorage.Current.AutomaticCovers)
                        : new SongMetadataService(Path.Combine(WorkbenchFolder, "metadata"), automaticCoverDirectory: WorkspaceStorage.Current.AutomaticCovers);
                    metadataService.MetadataChanged += MetadataUserChanged;
                }
                return metadataService;
            }
        }

        private void InitializeMetadata39()
        {
            if (metadata39Initialized) return; metadata39Initialized = true;
            studioMetadataMenu = new StudioContextMenu3150();
            studioMetadataMenu.Items.Add("Изменить название…", null, async (s, e) => await ChangeStudioTitleAsync());
            studioMetadataMenu.Items.Add("Обновить сведения", null, async (s, e) => await UpdateStudioMetadataAsync(lastLoadedSongTitle, "", true));
            studioMetadataMenu.Items.Add(new ToolStripSeparator());
            studioMetadataMenu.Items.Add("Выбрать обложку из файла…", null, async (s, e) => await ChooseStudioCoverAsync());
            studioMetadataMenu.Items.Add("Обновить обложку", null, async (s, e) => await UpdateStudioMetadataAsync(lastLoadedSongTitle, "", true));
            studioMetadataMenu.Items.Add("Убрать обложку", null, async (s, e) => await SetStudioCoverModeAsync(true));
            studioMetadataMenu.Items.Add("Вернуть автоматическую обложку", null, async (s, e) => await SetStudioCoverModeAsync(false));
            studioMetadataMenu.Opening += (s, e) =>
            { foreach (ToolStripItem item in studioMetadataMenu.Items) item.Enabled = Autoplayer.HasPlayableSong && !isClosing && !IsDocumentBusy(); };
            MainSongCoverPictureBox.ContextMenuStrip = MainSongMetaLabel.ContextMenuStrip = studioMetadataMenu;
            toolTip1.SetToolTip(MainSongCoverPictureBox, "Обложка композиции. Правый щелчок — название, обновление и выбор картинки.");
            Disposed += (s, e) =>
            {
                if (metadataService != null) metadataService.MetadataChanged -= MetadataUserChanged;
                studioMetadataMenu?.Dispose();
            };
        }

        private void ShowStudioMetadataMenu(Control anchor)
        { InitializeMetadata39(); studioMetadataMenu.Show(anchor, new Point(0, anchor.Height)); }

        private SongMetadataRequest StudioMetadataRequest(string title = null, string artist = null)
        {
            PlaylistEntry entry = CurrentPlaylistAssociation39();
            if (entry != null)
            {
                var owned = PlaylistMetadataRequest(entry);
                owned.Title = title ?? lastLoadedSongTitle; owned.Artist = artist;
                if (string.IsNullOrEmpty(owned.ContentHash) && string.IsNullOrEmpty(owned.Source)) owned.ContentHash = Autoplayer.OriginalMidiSha256;
                return owned;
            }
            string source = !string.IsNullOrWhiteSpace(currentPlaylistSource) ? currentPlaylistSource : entry?.Source;
            Uri uri; bool web = Uri.TryCreate(source, UriKind.Absolute, out uri) && (uri.Scheme == "https" || uri.Scheme == "http");
            string file = web ? null : !string.IsNullOrWhiteSpace(source) ? source : currentPlaylistEntryPath;
            string id = entry?.Id;
            if (string.IsNullOrWhiteSpace(source) && string.IsNullOrWhiteSpace(file) && string.IsNullOrWhiteSpace(id))
                id = "manual-" + SongMetadataStore.Hash(GetNotationViewSource(NoteTextBox));
            return new SongMetadataRequest { Source = source, EntryId = id, Title = title ?? lastLoadedSongTitle,
                Artist = artist, FilePath = file, ContentHash = web ? null : entry?.OriginalMidiSha256 ?? Autoplayer.OriginalMidiSha256, TitleIsFileName = !web && !string.IsNullOrWhiteSpace(file)
                    && !(entry?.TitleIsCustom ?? false) && (entry == null || string.Equals(entry.Title, SongTitleResolver.CleanFileName(file), StringComparison.OrdinalIgnoreCase)) };
        }

        private PlaylistEntry CurrentPlaylistAssociation39()
        {
            var entry = !string.IsNullOrEmpty(currentPlaylistEntryPath) && playlistLibrary != null
                ? playlistLibrary.FindPath(currentPlaylistEntryPath) : null;
            // A restored draft may retain an association from the preceding
            // song. Its explicit source remains authoritative for display/save.
            if (entry != null && !string.IsNullOrWhiteSpace(currentPlaylistSource))
            {
                string entrySource = string.IsNullOrWhiteSpace(entry.Source) ? playlistLibrary.ResolvePath(entry) : entry.Source;
                // Imported/manual documents can retain a descriptive source rather
                // than a URL or Windows path. An identical stored source preserves
                // the association without forcing it through the strict metadata
                // identity parser; an unresolvable mismatch is not this entry.
                if (!string.Equals(currentPlaylistSource, entrySource, StringComparison.Ordinal))
                {
                    try
                    {
                        if (SongTitleResolver.Identity(currentPlaylistSource) != SongTitleResolver.Identity(entrySource)) return null;
                    }
                    catch (ArgumentException) { return null; }
                }
            }
            return entry;
        }

        private SongMetadataRequest PlaylistMetadataRequest(PlaylistEntry entry)
        { return SongMetadataRequest.ForLibraryEntry(entry, playlistLibrary.DirectoryPath); }

        private async Task UpdateStudioMetadataAsync(string title, string artist, bool refresh = false)
        {
            if (isClosing || IsDisposed) return;
            int generation = ++mainCoverArtRequestGeneration;
            mainCoverCancellation?.Cancel(); mainCoverCancellation = null;
            if (string.IsNullOrWhiteSpace(title) && !Autoplayer.HasPlayableSong)
            {
                studioMetadataIdentity = null; studioMetadataRevision = -1; ReplaceCoverImage(MainSongCoverPictureBox, null); MainSongMetaLabel.Text = "Композиция пока не выбрана"; return;
            }
            SongMetadataRequest request = StudioMetadataRequest(title, artist);
            if (studioMetadataIdentity != request.Identity) { studioMetadataRevision = -1; ReplaceCoverImage(MainSongCoverPictureBox, null); }
            studioMetadataIdentity = request.Identity;
            if (studioMetadataRevision < 0)
            { string origin; MainSongMetaLabel.Text = SongTitleResolver.Resolve(request, out origin); }
            var cancellation = CancellationTokenSource.CreateLinkedTokenSource(lifetimeCancellation.Token);
            mainCoverCancellation = cancellation;
            try
            {
                var cached = await MetadataService.ReadAsync(request, cancellation.Token);
                if (!CurrentMetadataRequest(generation, request.Identity, cancellation.Token)) return;
                ApplyStudioMetadataRecord(cached);
                var result = await MetadataService.GetAsync(request, cancellation.Token, refresh);
                if (!CurrentMetadataRequest(generation, request.Identity, cancellation.Token)) return;
                ApplyStudioMetadataRecord(result);
                await SynchronizeMetadata39Async(request, result, cancellation.Token);
            }
            catch (OperationCanceledException) { }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException || error is ArgumentException || error is InvalidOperationException)
            { Trace.TraceWarning("Сведения о композиции: " + error.Message); }
            finally
            { if (ReferenceEquals(mainCoverCancellation, cancellation)) mainCoverCancellation = null; cancellation.Dispose(); }
        }

        private bool CurrentMetadataRequest(int generation, string identity, CancellationToken token)
        { return !isClosing && !IsDisposed && !token.IsCancellationRequested && generation == mainCoverArtRequestGeneration && studioMetadataIdentity == identity; }

        private void ApplyStudioMetadataRecord(SongMetadataRecord record)
        {
            if (record == null || record.Identity != studioMetadataIdentity || record.Revision < studioMetadataRevision || isClosing || IsDisposed) return;
            studioMetadataRevision = record.Revision;
            lastLoadedSongTitle = record.Title;
            ReplaceCoverImage(MainSongCoverPictureBox, record.CoverBytes);
            var detail = new[] { record.Artist, record.Album, record.Year }.Where(s => !string.IsNullOrWhiteSpace(s));
            MainSongMetaLabel.Text = record.Title + (detail.Any() ? "\n" + string.Join(" · ", detail) : "");
            if (!string.IsNullOrEmpty(record.CacheWarning)) MainSongMetaLabel.Text += "\nКэш обложек недоступен";
            MainSongMetaLabel.AccessibleName = record.Title;
            toolTip1.SetToolTip(MainSongMetaLabel, MainSongMetaLabel.Text + "\nНазвание: " + record.TitleOrigin + "\nПравый щелчок — изменить сведения."
                + (string.IsNullOrEmpty(record.CacheWarning) ? "" : "\n" + record.CacheWarning));
            if (!IsOnlinePreviewActive) previewSongLabel.Text = record.Title;
        }

        internal async Task SynchronizeMetadata39Async(SongMetadataRequest request, SongMetadataRecord record, CancellationToken token)
        {
            if (record == null) return;
            var current = await MetadataService.ReadAsync(request, token);
            if (current.Revision > record.Revision) record = current;
            var matches = playlistLibrary?.Entries.Where(e => PlaylistMetadataRequest(e).Identity == request.Identity).Select(e => e.Id).ToArray() ?? new string[0];
            if (matches.Length > 0)
                await Task.Run(() => { foreach (string id in matches) { token.ThrowIfCancellationRequested(); playlistLibrary.UpdateDisplayMetadata(id, record); } }, token);
            if (isClosing || IsDisposed || token.IsCancellationRequested) return;
            if (matches.Length > 0) RefreshPlaylistSongsList();
            MetadataChanged39?.Invoke(record.Identity);
        }

        private void MetadataUserChanged(string identity)
        {
            PostToUi(async () =>
            {
                if (isClosing || IsDisposed) return;
                try
                {
                    SongMetadataRequest request = studioMetadataIdentity == identity ? StudioMetadataRequest() : null;
                    if (request == null)
                    {
                        var entry = playlistLibrary?.Entries.FirstOrDefault(e => PlaylistMetadataRequest(e).Identity == identity);
                        if (entry != null) request = PlaylistMetadataRequest(entry);
                    }
                    if (request != null)
                    {
                        var record = await MetadataService.ReadAsync(request, lifetimeCancellation.Token);
                        if (request.Identity == studioMetadataIdentity) ApplyStudioMetadataRecord(record);
                        await SynchronizeMetadata39Async(request, record, lifetimeCancellation.Token);
                    }
                    else MetadataChanged39?.Invoke(identity);
                }
                catch (OperationCanceledException) { }
                catch (Exception error) { Trace.TraceWarning("Обновление сведений: " + error.Message); }
            });
        }

        private static void ReplaceCoverImage(PictureBox picture, byte[] bytes)
        {
            Image image = null;
            if (bytes != null)
            {
                try
                {
                    using (var stream = new MemoryStream(bytes)) using (var decoded = Image.FromStream(stream, true, true))
                    {
                        if ((long)decoded.Width * decoded.Height <= 40000000)
                        {
                            double scale = Math.Min(1, 768.0 / Math.Max(decoded.Width, decoded.Height));
                            image = new Bitmap(Math.Max(1, (int)(decoded.Width * scale)), Math.Max(1, (int)(decoded.Height * scale)));
                            using (var graphics = Graphics.FromImage(image))
                            { graphics.InterpolationMode = InterpolationMode.HighQualityBicubic; graphics.DrawImage(decoded, new Rectangle(Point.Empty, image.Size)); }
                        }
                    }
                }
                catch (Exception error) when (error is ArgumentException || error is IOException || error is OutOfMemoryException) { image?.Dispose(); image = null; }
            }
            Image previous = picture.Image; picture.Image = image; previous?.Dispose(); picture.Invalidate();
        }

        private async Task ChangeStudioTitleAsync()
        {
            if (IsDocumentBusy() || !Autoplayer.HasPlayableSong) return;
            string title = RequestMetadataText("Название композиции", lastLoadedSongTitle, 512, "Название");
            if (title == null) return;
            var request = StudioMetadataRequest();
            try
            {
                var value = await MetadataService.SetTitleAsync(request, title, lifetimeCancellation.Token);
                if (request.Identity == studioMetadataIdentity) ApplyStudioMetadataRecord(value);
                await SynchronizeMetadata39Async(request, value, lifetimeCancellation.Token);
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { SetPlaylistStatus("Название: " + error.Message, true); }
        }

        private async Task ChooseStudioCoverAsync()
        {
            if (IsDocumentBusy() || !Autoplayer.HasPlayableSong) return;
            using (var file = new OpenFileDialog { Title = "Обложка композиции", Filter = "Изображения|*.png;*.jpg;*.jpeg;*.gif;*.bmp" })
            {
                if (file.ShowDialog(this) != DialogResult.OK) return;
                var request = StudioMetadataRequest();
                try
                {
                    byte[] cover = await Task.Run(() => LoadUserCover(file.FileName), lifetimeCancellation.Token);
                    var result = await MetadataService.SetCoverAsync(request, cover, lifetimeCancellation.Token);
                    if (request.Identity == studioMetadataIdentity) ApplyStudioMetadataRecord(result);
                    await SynchronizeMetadata39Async(request, result, lifetimeCancellation.Token);
                }
                catch (OperationCanceledException) { }
                catch (Exception error) { SetPlaylistStatus("Обложка: " + error.Message, true); }
            }
        }

        private async Task SetStudioCoverModeAsync(bool hidden)
        {
            if (IsDocumentBusy() || !Autoplayer.HasPlayableSong) return;
            var request = StudioMetadataRequest();
            try
            {
                var result = await MetadataService.HideCoverAsync(request, hidden, lifetimeCancellation.Token);
                if (request.Identity == studioMetadataIdentity) ApplyStudioMetadataRecord(result);
                await SynchronizeMetadata39Async(request, result, lifetimeCancellation.Token);
                if (!hidden && request.Identity == studioMetadataIdentity) await UpdateStudioMetadataAsync(lastLoadedSongTitle, "", true);
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { SetPlaylistStatus("Обложка: " + error.Message, true); }
        }

        private static byte[] LoadUserCover(string path)
        {
            if (new FileInfo(path).Length > 16 * 1024 * 1024) throw new InvalidDataException("Исходная картинка больше 16 МБ.");
            using (var stream = File.OpenRead(path)) using (var image = Image.FromStream(stream, true, true))
            {
                if ((long)image.Width * image.Height > 40000000) throw new InvalidDataException("Слишком большое разрешение изображения.");
                double scale = Math.Min(1, 512.0 / Math.Max(image.Width, image.Height));
                using (var bitmap = new Bitmap(Math.Max(1, (int)(image.Width * scale)), Math.Max(1, (int)(image.Height * scale))))
                {
                    using (var graphics = Graphics.FromImage(bitmap))
                    { graphics.InterpolationMode = InterpolationMode.HighQualityBicubic; graphics.DrawImage(image, new Rectangle(Point.Empty, bitmap.Size)); }
                    using (var output = new MemoryStream())
                    { bitmap.Save(output, ImageFormat.Png); byte[] bytes = output.ToArray(); if (!SongMetadataStore.ValidCover(bytes)) throw new InvalidDataException("Не удалось подготовить обложку."); return bytes; }
                }
            }
        }

        private string RequestMetadataText(string caption, string value, int maxLength, string label)
        {
            using (var form = new Form { Text = caption, StartPosition = FormStartPosition.CenterParent, MinimumSize = new Size(460, 220), Size = new Size(520, 230), MaximizeBox = false, MinimizeBox = false })
            {
                var grid = new TableLayoutPanel { Dock = DockStyle.Fill, Padding = new Padding(16), ColumnCount = 2, RowCount = 3 };
                grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50)); grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50));
                grid.RowStyles.Add(new RowStyle(SizeType.AutoSize)); grid.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); grid.RowStyles.Add(new RowStyle(SizeType.Absolute, 44));
                var heading = new Label { Text = label, AutoSize = true, Dock = DockStyle.Fill, Margin = new Padding(3, 0, 3, 8) };
                var text = new DarkUI.Controls.DarkTextBox { Text = value ?? "", MaxLength = maxLength, Dock = DockStyle.Top, AccessibleName = label };
                var ok = new StudioButton { Text = "Сохранить", DialogResult = DialogResult.OK, Dock = DockStyle.Fill };
                var cancel = new StudioButton { Text = "Отмена", DialogResult = DialogResult.Cancel, Dock = DockStyle.Fill };
                grid.Controls.Add(heading, 0, 0); grid.SetColumnSpan(heading, 2); grid.Controls.Add(text, 0, 1); grid.SetColumnSpan(text, 2);
                grid.Controls.Add(ok, 0, 2); grid.Controls.Add(cancel, 1, 2); form.Controls.Add(grid); form.AcceptButton = ok; form.CancelButton = cancel;
                StudioTheme.Apply(form); StudioTheme.Primary(ok);
                return form.ShowDialog(this) == DialogResult.OK ? text.Text.Trim() : null;
            }
        }

        internal IReadOnlyList<PlaylistCollection> AvailablePlaylistCollections
        { get { return playlistWorkspace?.Snapshot.Collections ?? new List<PlaylistCollection>(); } }
        internal Task AddToCollectionAsync(string entryId, string collectionId, CancellationToken token)
        {
            if (string.IsNullOrEmpty(collectionId)) return Task.CompletedTask;
            if (playlistWorkspace == null) throw new InvalidOperationException("Подборки недоступны.");
            return Task.Run(() => { token.ThrowIfCancellationRequested(); playlistWorkspace.Add(collectionId, new[] { entryId }); }, token);
        }

        private async Task AdoptStudioMetadataForPlaylist39Async(SongMetadataRequest original, PlaylistEntry entry, CancellationToken token)
        {
            // Saving music must still succeed when optional display storage is
            // unavailable. A metadata problem is logged without undoing the song.
            try
            {
                var appearance = await MetadataService.ReadAsync(original, token);
                var target = PlaylistMetadataRequest(entry);
                var result = target.Identity == original.Identity ? appearance : await MetadataService.AdoptAsync(target, appearance, token);
                await Task.Run(() => { token.ThrowIfCancellationRequested(); playlistLibrary.UpdateDisplayMetadata(entry.Id, result); }, token);
            }
            catch (OperationCanceledException) { throw; }
            catch (Exception error) { Trace.TraceWarning("Сохранение сведений в подборке: " + error.Message); }
        }
    }
}
