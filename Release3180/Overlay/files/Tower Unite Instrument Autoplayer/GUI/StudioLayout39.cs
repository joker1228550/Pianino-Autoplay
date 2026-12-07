using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    internal sealed class SquareCoverHost : StudioBufferedPanel3163
    {
        private readonly PictureBox picture;
        internal SquareCoverHost(PictureBox picture)
        {
            this.picture = picture ?? throw new ArgumentNullException(nameof(picture));
            Dock = DockStyle.Fill; Margin = new Padding(4); Padding = Padding.Empty;
            picture.Dock = DockStyle.None; picture.Margin = Padding.Empty;
            picture.SizeMode = PictureBoxSizeMode.Zoom; picture.BorderStyle = BorderStyle.None;
            Controls.Add(picture);
        }
        protected override void OnLayout(LayoutEventArgs levent)
        {
            base.OnLayout(levent);
            if (picture == null || picture.Parent != this) return;
            int side = Math.Max(1, Math.Min(ClientSize.Width, ClientSize.Height));
            picture.Bounds = new Rectangle((ClientSize.Width - side) / 2, (ClientSize.Height - side) / 2, side, side);
        }
        internal static void DrawPlaceholder(PictureBox picture, Graphics graphics)
        {
            graphics.Clear(StudioTheme.Input);
            int size = Math.Max(12, Math.Min(StudioVisuals312.Scale(40, StudioTheme.DpiScale(picture)), Math.Min(picture.Width, picture.Height) / 2));
            StudioIcons3150.Draw(graphics, new Rectangle((picture.Width - size) / 2, (picture.Height - size) / 2, size, size),
                StudioIcon3150.Notes, StudioTheme.Muted);
            using (var pen = new Pen(StudioTheme.Border))
                graphics.DrawRectangle(pen, 0, 0, Math.Max(0, picture.Width - 1), Math.Max(0, picture.Height - 1));
        }
    }

    internal sealed class StudioLayoutPreference
    {
        public bool Compact { get; set; }
        public int TextScalePercent { get; set; } = 100;
        public bool MusicalOverview { get; set; } = true;
        public bool GuideDismissed { get; set; }
        public bool FirstPlaybackCompleted { get; set; }
    }

    public partial class GraphicalUserInterface
    {
        private StudioLayoutPreference studioLayoutPreference = new StudioLayoutPreference();
        private readonly List<Tuple<TableLayoutPanel, int, int, int>> studioDensityRows = new List<Tuple<TableLayoutPanel, int, int, int>>();
        private Task layoutPreferenceWrite = Task.CompletedTask;
        private string StudioLayoutPreferencePath { get { return Path.Combine(WorkbenchFolder, "interface.json"); } }
        internal float StudioDpiScale39 { get { return StudioTheme.DpiScale(this); } }

        private void ReadStudioLayoutPreference()
        {
            try
            {
                string path = StudioLayoutPreferencePath;
                if (File.Exists(path) && new FileInfo(path).Length <= 8192)
                    studioLayoutPreference = new JavaScriptSerializer().Deserialize<StudioLayoutPreference>(File.ReadAllText(path)) ?? new StudioLayoutPreference();
            }
            catch (Exception error) when (error is IOException || error is ArgumentException || error is InvalidOperationException || error is UnauthorizedAccessException)
            { studioLayoutPreference = new StudioLayoutPreference(); }
            StudioTheme.Compact = studioLayoutPreference.Compact;
            StudioTheme.SetTextScale(studioLayoutPreference.TextScalePercent);
        }

        private void DensityRow(TableLayoutPanel grid, int row, int compact, int comfortable)
        {
            studioDensityRows.Add(Tuple.Create(grid, row, compact, comfortable));
            grid.RowStyles[row].Height = StudioTheme.Compact ? compact : comfortable;
        }

        private void AddStudioDesignMenu39(ContextMenuStrip menu)
        {
            menu.Items.Add("Как начать", null, (s, e) => ShowStudioGuide39());
            menu.Items.Add("О программе…", null, (s, e) => ShowStudioAbout39());
        }

        private async Task ChangeStudioDensity39Async(bool compact)
        {
            if (isClosing || IsDisposed) return;
            StudioTheme.Compact = compact; studioLayoutPreference.Compact = compact;
            ApplyStudioDensity39();
            await SaveStudioLayoutPreferenceAsync();
        }

        // Persist a choice independently of geometry. A notation toggle or guide
        // step must not resize the catalog, playlist or control under the pointer.
        private async Task SaveStudioLayoutPreferenceAsync()
        {
            string json = new JavaScriptSerializer().Serialize(studioLayoutPreference), path = StudioLayoutPreferencePath;
            Task previous = layoutPreferenceWrite;
            layoutPreferenceWrite = Task.Run(async () =>
            {
                try { await previous.ConfigureAwait(false); } catch { /* A later preference write can recover. */ }
                Directory.CreateDirectory(Path.GetDirectoryName(path));
                string temporary = path + "." + Guid.NewGuid().ToString("N") + ".tmp";
                try
                {
                    File.WriteAllText(temporary, json);
                    if (File.Exists(path)) File.Replace(temporary, path, null); else File.Move(temporary, path);
                }
                finally { if (File.Exists(temporary)) File.Delete(temporary); }
            });
            try { await layoutPreferenceWrite; }
            catch (Exception error) { if (!isClosing) SetPlaylistStatus("Вид применён, но не сохранён: " + error.Message, true); }
        }

        private void ApplyStudioDensity39()
        {
            if (applyingStudioDensity || studioFrame == null) return;
            applyingStudioDensity = true; SuspendLayout();
            try
            {
                float scale = StudioDpiScale39;
                foreach (var item in studioDensityRows)
                    if (!item.Item1.IsDisposed && item.Item2 < item.Item1.RowStyles.Count)
                        item.Item1.RowStyles[item.Item2].Height = (item.Item1 == studioHomeGrid && item.Item2 == 0
                            ? StudioGuideRowHeight39 : StudioTheme.Compact ? item.Item3 : item.Item4) * scale;
                foreach (var button in studioNavigation)
                    button.Height = (int)Math.Round((StudioTheme.Compact ? 40 : 48) * scale);
                ArrangeStudioShell312();
                if (studioCompositionGrid != null) studioCompositionGrid.ColumnStyles[0].Width = (StudioTheme.Compact ? 72 : 88) * scale;
                ApplyOnlineCatalogDensity(StudioTheme.Compact);
                ApplyPlaylistDensity(StudioTheme.Compact);
                ApplyStudioGuideLayout39();
                RefreshBoundedPages3122();
            }
            finally { ResumeLayout(true); applyingStudioDensity = false; }
        }

        private void ShowStudioAbout39()
        {
            using (var form = new DarkUI.Forms.DarkForm { Text = "О Pianino Studio", StartPosition = FormStartPosition.CenterParent,
                ClientSize = new Size(620, 360), MinimumSize = new Size(560, 340), AutoScaleMode = AutoScaleMode.Dpi })
            {
                var body = Grid(1, 3); body.Padding = new Padding(24);
                body.RowStyles.Add(new RowStyle(SizeType.AutoSize)); body.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
                body.RowStyles.Add(new RowStyle(SizeType.AutoSize));
                var title = new Label { Text = "PIANINO STUDIO " + GetType().Assembly.GetName().Version.ToString(3), AutoSize = true, Margin = new Padding(0, 0, 0, 16) };
                StudioTheme.Heading(title, true);
                var text = new Label { Dock = DockStyle.Fill, Margin = Padding.Empty, Text =
                    "Автоматическое исполнение на клавиатуре.\nMIDI используется как музыкальный файл, выход в игру — клавиши.\n\nИнтерфейс: WinForms и DarkUI 2.0.2, MIT.\nСведения о проверках и лицензиях находятся в комплекте приложения.", AutoSize = false };
                StudioTheme.Secondary(text);
                var close = new StudioButton { AutoSize = true, Text = "Закрыть", DialogResult = DialogResult.OK,
                    MinimumSize = new Size(120, 40), Margin = Padding.Empty };
                var actions = new FlowLayoutPanel { AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink,
                    Dock = DockStyle.Fill, FlowDirection = FlowDirection.RightToLeft, WrapContents = false, Margin = new Padding(0, 16, 0, 0) };
                actions.Controls.Add(close); body.Controls.Add(title, 0, 0); body.Controls.Add(text, 0, 1); body.Controls.Add(actions, 0, 2);
                form.Controls.Add(body); form.AcceptButton = close; form.CancelButton = close;
                StudioTheme.Apply(form); form.ShowDialog(this);
            }
        }
    }
}
