using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Runtime.CompilerServices;
using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    internal sealed class StudioContextMenu3150 : DarkUI.Controls.DarkContextMenu
    {
        internal StudioContextMenu3150()
        {
            Renderer = new StudioMenuRenderer3150();
            Opening += (s, e) => StudioMenuRenderer3150.Prepare3180(this);
        }
    }

    // Native command objects, tags, handlers, checks, shortcuts and lazy children
    // are preserved. The renderer changes typography, metrics and painting only.
    internal sealed class StudioMenuRenderer3150 : DarkUI.Renderers.DarkMenuRenderer
    {
        private sealed class ItemAppearance
        {
            internal bool Destructive;
            internal StudioIcon3150 Glyph;
        }
        private static readonly ConditionalWeakTable<ToolStripItem, ItemAppearance> appearances =
            new ConditionalWeakTable<ToolStripItem, ItemAppearance>();

        internal static void SetDestructive3180(ToolStripItem item, bool destructive = true)
        {
            if (item == null) return;
            appearances.GetValue(item, ignored => new ItemAppearance()).Destructive = destructive;
            item.ForeColor = !item.Enabled ? StudioTheme.Muted : destructive ? StudioTheme.Error : StudioTheme.Text;
            item.Invalidate();
        }

        internal static void SetGlyph3180(ToolStripItem item, StudioIcon3150 glyph)
        {
            if (item == null) return;
            appearances.GetValue(item, ignored => new ItemAppearance()).Glyph = glyph;
            item.Invalidate();
        }

        internal static void Prepare3180(ToolStrip strip)
        {
            if (strip == null) return;
            float scale = StudioTheme.DpiScale(strip);
            if (!Equals(strip.Font, StudioTheme.MenuFont)) strip.Font = StudioTheme.MenuFont;
            strip.BackColor = StudioTheme.Panel;
            strip.ForeColor = StudioTheme.Text;
            strip.Padding = new Padding(StudioVisuals312.Scale(8, scale));
            int size = StudioVisuals312.Scale(20, scale);
            strip.ImageScalingSize = new Size(size, size);
            var dropdown = strip as ToolStripDropDownMenu;
            if (dropdown != null) { dropdown.ShowImageMargin = true; dropdown.ShowCheckMargin = false; }
        }

        protected override void Initialize(ToolStrip toolStrip)
        {
            base.Initialize(toolStrip);
            Prepare3180(toolStrip);
        }

        protected override void InitializeItem(ToolStripItem item)
        {
            // The upstream routine registers a singular DropDownOpening hook
            // for lazy children. Remember semantic colour before it resets it.
            ItemAppearance appearance = appearances.GetValue(item, ignored => new ItemAppearance());
            if (item.ForeColor.ToArgb() == StudioTheme.Error.ToArgb()) appearance.Destructive = true;
            base.InitializeItem(item);
            item.BackColor = StudioTheme.Panel;
            item.ForeColor = !item.Enabled ? StudioTheme.Muted : appearance.Destructive ? StudioTheme.Error : StudioTheme.Text;
            if (!Equals(item.Font, StudioTheme.MenuFont)) item.Font = StudioTheme.MenuFont;
            var menu = item as ToolStripMenuItem;
            if (menu != null)
            {
                float scale = StudioTheme.DpiScale(item.Owner);
                string shortcut = Shortcut3180(menu);
                int titleWidth = Measure3180(menu.Text, menu.Font, false);
                int shortcutWidth = string.IsNullOrEmpty(shortcut) ? 0
                    : Measure3180(shortcut, menu.Font, true) + StudioVisuals312.Scale(20, scale);
                int width = Math.Max(StudioVisuals312.Scale(248, scale),
                    titleWidth + shortcutWidth + StudioVisuals312.Scale(76, scale));
                int height = Math.Max(StudioVisuals312.Scale(42, scale), menu.Font.Height + StudioVisuals312.Scale(16, scale));
                menu.AutoSize = false;
                menu.Padding = Padding.Empty;
                menu.Margin = Padding.Empty;
                menu.Size = new Size(width, height);
                if (menu.HasDropDownItems) Prepare3180(menu.DropDown);
            }
        }

        private static int Measure3180(string text, Font font, bool noPrefix)
        {
            return TextRenderer.MeasureText(text ?? "", font, Size.Empty,
                TextFormatFlags.NoPadding | TextFormatFlags.SingleLine | (noPrefix ? TextFormatFlags.NoPrefix : 0)).Width;
        }

        private static string Shortcut3180(ToolStripMenuItem item)
        {
            if (!item.ShowShortcutKeys) return "";
            if (!string.IsNullOrEmpty(item.ShortcutKeyDisplayString)) return item.ShortcutKeyDisplayString;
            return item.ShortcutKeys == Keys.None ? "" : new KeysConverter().ConvertToString(item.ShortcutKeys);
        }

        protected override void OnRenderToolStripBackground(ToolStripRenderEventArgs e)
        {
            Rectangle bounds = e.ToolStrip.ClientRectangle;
            if (bounds.Width < 2 || bounds.Height < 2) return;
            using (var fill = new LinearGradientBrush(bounds, Color.FromArgb(21, 31, 53), Color.FromArgb(10, 17, 32), 90))
                e.Graphics.FillRectangle(fill, bounds);
        }

        protected override void OnRenderToolStripBorder(ToolStripRenderEventArgs e)
        {
            float scale = StudioTheme.DpiScale(e.ToolStrip);
            StudioNeonVisuals3180.Outline(e.Graphics, new RectangleF(.6f * scale, .6f * scale,
                Math.Max(0, e.ToolStrip.Width - 1.3f * scale), Math.Max(0, e.ToolStrip.Height - 1.3f * scale)),
                2 * scale, Color.FromArgb(120, StudioTheme.Accent), Color.FromArgb(120, StudioTheme.AccentSecondary), false, scale);
        }

        protected override void OnRenderImageMargin(ToolStripRenderEventArgs e) { }

        protected override void OnRenderMenuItemBackground(ToolStripItemRenderEventArgs e)
        {
            if (!e.Item.Selected || !e.Item.Enabled) return;
            float scale = StudioTheme.DpiScale(e.ToolStrip);
            var bounds = new RectangleF(scale, scale, Math.Max(0, e.Item.Width - 2 * scale), Math.Max(0, e.Item.Height - 2 * scale));
            StudioNeonVisuals3180.Gradient(e.Graphics, bounds, Color.FromArgb(22, 58, 77), Color.FromArgb(37, 34, 72), 8 * scale, 0);
            StudioNeonVisuals3180.Outline(e.Graphics, bounds, 8 * scale,
                Color.FromArgb(130, StudioTheme.Accent), Color.FromArgb(100, StudioTheme.AccentSecondary), false, scale);
            using (var stripe = new SolidBrush(StudioTheme.Accent))
                e.Graphics.FillRectangle(stripe, 2 * scale, 10 * scale, Math.Max(1, 2 * scale), Math.Max(1, e.Item.Height - 20 * scale));
        }

        protected override void OnRenderItemText(ToolStripItemTextRenderEventArgs e)
        {
            var menu = e.Item as ToolStripMenuItem;
            if (menu == null) { base.OnRenderItemText(e); return; }
            float scale = StudioTheme.DpiScale(e.ToolStrip);
            ItemAppearance appearance = appearances.GetValue(e.Item, ignored => new ItemAppearance());
            Color foreground = !menu.Enabled ? StudioTheme.Muted : appearance.Destructive ? StudioTheme.Error : StudioTheme.Text;
            string shortcut = Shortcut3180(menu);
            bool isShortcut = !string.IsNullOrEmpty(shortcut) && e.Text != menu.Text;
            int right = StudioVisuals312.Scale(28, scale), left = StudioVisuals312.Scale(40, scale);
            int shortcutWidth = string.IsNullOrEmpty(shortcut) ? 0 : Measure3180(shortcut, e.TextFont, true);
            Rectangle bounds = isShortcut
                ? new Rectangle(Math.Max(left, menu.Width - right - shortcutWidth), 0, shortcutWidth, menu.Height)
                : new Rectangle(left, 0, Math.Max(1, menu.Width - left - right
                    - (shortcutWidth > 0 ? shortcutWidth + StudioVisuals312.Scale(20, scale) : 0)), menu.Height);
            TextFormatFlags flags = TextFormatFlags.VerticalCenter | TextFormatFlags.NoPadding | TextFormatFlags.SingleLine
                | TextFormatFlags.EndEllipsis | (isShortcut ? TextFormatFlags.Right | TextFormatFlags.NoPrefix : TextFormatFlags.Left);
            if ((e.TextFormat & TextFormatFlags.HidePrefix) != 0) flags |= TextFormatFlags.HidePrefix;
            TextRenderer.DrawText(e.Graphics, e.Text, e.TextFont, bounds, foreground, flags);
            if (isShortcut || menu.Checked || menu.Image != null || menu.ImageIndex >= 0 || !string.IsNullOrEmpty(menu.ImageKey)) return;
            StudioIcon3150 glyph = appearance.Glyph == StudioIcon3150.None ? StudioIcon3150.More : appearance.Glyph;
            int side = StudioVisuals312.Scale(20, scale);
            StudioIcons3150.Draw(e.Graphics, new Rectangle(StudioVisuals312.Scale(11, scale), (menu.Height - side) / 2, side, side),
                glyph, !menu.Enabled ? StudioTheme.Border : appearance.Destructive ? StudioTheme.Error : StudioTheme.Accent);
        }

        protected override void OnRenderItemCheck(ToolStripItemImageRenderEventArgs e)
        {
            float scale = StudioTheme.DpiScale(e.ToolStrip);
            int side = StudioVisuals312.Scale(20, scale);
            var bounds = new Rectangle(StudioVisuals312.Scale(11, scale), (e.Item.Height - side) / 2, side, side);
            StudioVisuals312.Surface(e.Graphics, Rectangle.Inflate(bounds, 2, 2), StudioTheme.Selection, 4 * scale);
            StudioIcons3150.Draw(e.Graphics, bounds, StudioIcon3150.Check, e.Item.Enabled ? StudioTheme.Accent : StudioTheme.Muted);
        }

        protected override void OnRenderArrow(ToolStripArrowRenderEventArgs e)
        {
            float scale = StudioTheme.DpiScale(e.Item.Owner);
            int size = StudioVisuals312.Scale(18, scale);
            var bounds = new Rectangle(e.Item.Width - StudioVisuals312.Scale(24, scale), (e.Item.Height - size) / 2, size, size);
            StudioIcons3150.Draw(e.Graphics, bounds,
                e.Direction == ArrowDirection.Down ? StudioIcon3150.ChevronDown : StudioIcon3150.ChevronRight,
                e.Item.Enabled ? StudioTheme.AccentSecondary : StudioTheme.Border);
        }

        protected override void OnRenderSeparator(ToolStripSeparatorRenderEventArgs e)
        {
            int inset = StudioVisuals312.Scale(12, StudioTheme.DpiScale(e.ToolStrip));
            using (var pen = new Pen(StudioTheme.Border))
                e.Graphics.DrawLine(pen, inset, e.Item.Height / 2, Math.Max(inset, e.Item.Width - inset), e.Item.Height / 2);
        }
    }
}
