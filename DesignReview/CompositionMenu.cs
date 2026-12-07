using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;

namespace Pianino.DesignReview
{
    public static class CompositionMenu
    {
        public static ContextMenuStrip Create(Action<string> onCommand)
        {
            var menu = NewMenu("CompositionMenu");
            menu.Items.Add(Item("Открыть в студии", "composition.open", onCommand));
            menu.Items.Add(Item("Прослушать", "composition.listen", onCommand));
            menu.Items.Add(Group("Играть в игре", "composition.game",
                Item("Автоматически", "composition.game.auto", onCommand),
                Item("Самостоятельно", "composition.game.manual", onCommand)));
            menu.Items.Add(new ToolStripSeparator());
            menu.Items.Add(Group("Очередь", "composition.queue",
                Item("Поставить следующей", "queue.next", onCommand),
                Item("Добавить в конец", "queue.append", onCommand),
                Item("Убрать из очереди", "queue.remove", onCommand),
                new ToolStripSeparator(),
                Item("Открыть очередь…", "queue.show", onCommand)));
            menu.Items.Add(Item("В избранное", "composition.favourite", onCommand));
            menu.Items.Add(Group("Изменить", "composition.edit",
                Item("Переименовать…", "composition.rename", onCommand),
                Item("Теги…", "composition.tags", onCommand),
                Item("Перенести в подборку…", "composition.transfer", onCommand),
                Item("Отметить проверенной в игре", "composition.verified", onCommand),
                Item("Обновить сведения", "composition.refresh", onCommand),
                new ToolStripSeparator(),
                Item("Переместить выше в списке", "composition.move.up", onCommand),
                Item("Переместить ниже в списке", "composition.move.down", onCommand)));
            menu.Items.Add(Item("Найти исходный файл…", "composition.relocate", onCommand));
            menu.Items.Add(new ToolStripSeparator());
            var remove = Item("Удалить из коллекции", "composition.remove", onCommand);
            remove.ForeColor = DesignTheme.Danger;
            menu.Items.Add(remove);
            return menu;
        }

        public static ContextMenuStrip CreateCollection(Action<string> onCommand)
        {
            var menu = NewMenu("CollectionMenu");
            menu.Items.Add(Group("Добавить", "library.add",
                Item("Файлы…", "library.add.files", onCommand),
                Item("Папка…", "library.add.folder", onCommand)));
            menu.Items.Add(Group("Подборки", "library.collections",
                Item("Создать пустую подборку…", "collection.create", onCommand),
                Item("Сохранить показанные как подборку…", "collection.from.visible", onCommand),
                Item("Переименовать подборку…", "collection.rename", onCommand),
                Item("Удалить подборку…", "collection.delete", onCommand),
                new ToolStripSeparator(),
                Item("Добавить выбранные в подборку…", "collection.add.selected", onCommand),
                Item("Добавить показанные в подборку…", "collection.add.visible", onCommand),
                Item("Убрать выбранные из этой подборки", "collection.remove.selected", onCommand)));
            menu.Items.Add(Group("Экспорт и резервная копия", "library.export",
                Item("Экспортировать показанные…", "library.export.visible", onCommand),
                Item("Резервная копия всей библиотеки…", "library.backup", onCommand)));
            menu.Items.Add(Group("Импорт библиотеки", "library.import",
                Item("Импортировать библиотеку из ZIP…", "library.import.zip", onCommand),
                Item("Последний отчёт импорта…", "library.import.report", onCommand)));
            menu.Items.Add(new ToolStripSeparator());
            menu.Items.Add(Group("Выделение и поиск", "library.selection",
                Item("Выбрать все показанные", "library.select.visible", onCommand),
                Item("Сбросить поиск и фильтр", "library.filter.reset", onCommand)));
            menu.Items.Add(Item("Найти одинаковые партии…", "library.duplicates", onCommand));
            menu.Items.Add(Item("Отменить удаление", "library.undo.remove", onCommand));
            menu.Items.Add(new ToolStripSeparator());
            var clear = Item("Очистить всю коллекцию…", "library.clear", onCommand);
            clear.ForeColor = DesignTheme.Danger;
            menu.Items.Add(clear);
            return menu;
        }

        public static ContextMenuStrip CreatePartActions(Action<string> onCommand)
        {
            var menu = NewMenu("PartActionsMenu");
            menu.Items.Add(Item("Сохранить в мою музыку", "part.save.library", onCommand));
            menu.Items.Add(Item("Сохранить в файл…", "part.save.file", onCommand));
            menu.Items.Add(Item("Открыть как текст…", "part.show.text", onCommand));
            menu.Items.Add(new ToolStripSeparator());
            menu.Items.Add(Item("Вернуть черновик", "part.restore.draft", onCommand));
            menu.Items.Add(Item("Восстановить композицию и позицию", "part.restore.session", onCommand));
            menu.Items.Add(new ToolStripSeparator());
            var clear = Item("Очистить открытую партию…", "part.clear", onCommand);
            clear.ForeColor = DesignTheme.Danger;
            menu.Items.Add(clear);
            return menu;
        }

        public static ContextMenuStrip CreateMultiple(Action<string> onCommand)
        {
            var menu = NewMenu("MultipleCompositionMenu");
            menu.Items.Add(Group("Очередь", "selection.queue",
                Item("Поставить следующими", "queue.next", onCommand),
                Item("Добавить в конец", "queue.append", onCommand),
                Item("Убрать из очереди", "queue.remove", onCommand)));
            menu.Items.Add(Item("В избранное", "composition.favourite", onCommand));
            menu.Items.Add(Group("Изменить выбранные", "selection.edit",
                Item("Переименовать выбранные…", "composition.rename.batch", onCommand),
                Item("Теги выбранных…", "composition.tags", onCommand),
                Item("Перенести в подборку…", "composition.transfer", onCommand),
                Item("Отметить проверенными в игре", "composition.verified", onCommand),
                Item("Обновить сведения", "composition.refresh", onCommand)));
            menu.Items.Add(new ToolStripSeparator());
            var remove = Item("Удалить выбранные из коллекции", "composition.remove", onCommand);
            remove.ForeColor = DesignTheme.Danger;
            menu.Items.Add(remove);
            return menu;
        }

        private static ContextMenuStrip NewMenu(string name)
        { return NewStyledMenu(name); }

        public static ContextMenuStrip NewStyledMenu(string name = "ActionsMenu")
        {
            return new ContextMenuStrip
            {
                Name = name,
                Font = DesignTheme.Medium(14),
                ForeColor = DesignTheme.Text,
                BackColor = DesignTheme.Panel,
                ShowImageMargin = true,
                ShowCheckMargin = false,
                Padding = new Padding(8),
                Renderer = new ReviewMenuRenderer()
            };
        }

        private static ToolStripMenuItem Item(string title, string id, Action<string> onCommand)
        {
            int width;
            using (var font = DesignTheme.Medium(14))
                width = Math.Max(248, TextRenderer.MeasureText(title, font, Size.Empty, TextFormatFlags.NoPadding | TextFormatFlags.SingleLine).Width + 76);
            var item = new ToolStripMenuItem(title)
            {
                Name = id,
                Tag = id,
                AutoSize = false,
                Size = new Size(width, 42),
                Padding = new Padding(0),
                ForeColor = DesignTheme.Text,
                AccessibleName = title
            };
            item.Click += delegate { if (onCommand != null) onCommand(id); };
            return item;
        }

        private static ToolStripMenuItem Group(string title, string id, params ToolStripItem[] children)
        {
            var item = Item(title, id, null);
            item.DropDownItems.AddRange(children);
            item.DropDown.BackColor = DesignTheme.Panel;
            item.DropDown.ForeColor = DesignTheme.Text;
            item.DropDown.Font = DesignTheme.Medium(14);
            item.DropDown.Padding = new Padding(8);
            item.DropDown.Renderer = new ReviewMenuRenderer();
            var dropdown = item.DropDown as ToolStripDropDownMenu;
            if (dropdown != null) { dropdown.ShowImageMargin = true; dropdown.ShowCheckMargin = false; }
            return item;
        }

        private sealed class ReviewMenuRenderer : ToolStripProfessionalRenderer
        {
            public ReviewMenuRenderer() : base(new ReviewMenuColors()) { RoundedEdges = false; }
            protected override void OnRenderToolStripBackground(ToolStripRenderEventArgs e)
            { if(e.ToolStrip.Width<2||e.ToolStrip.Height<2)return;using(var b=new LinearGradientBrush(e.ToolStrip.ClientRectangle,Color.FromArgb(21,31,53),Color.FromArgb(10,17,32),90))e.Graphics.FillRectangle(b,e.ToolStrip.ClientRectangle); }
            protected override void OnRenderToolStripBorder(ToolStripRenderEventArgs e)
            { e.Graphics.SmoothingMode=SmoothingMode.AntiAlias;DesignTheme.NeonOutline(e.Graphics,new RectangleF(.6f,.6f,e.ToolStrip.Width-1.3f,e.ToolStrip.Height-1.3f),2,Color.FromArgb(120,DesignTheme.Accent),Color.FromArgb(120,DesignTheme.AccentSecondary),false); }
            protected override void OnRenderImageMargin(ToolStripRenderEventArgs e) { }
            protected override void OnRenderMenuItemBackground(ToolStripItemRenderEventArgs e)
            {
                if (!e.Item.Selected || !e.Item.Enabled) return;
                e.Graphics.SmoothingMode=SmoothingMode.AntiAlias;
                RectangleF r=new RectangleF(1,1,e.Item.Width-2,e.Item.Height-2);
                DesignTheme.FillGradient(e.Graphics,r,Color.FromArgb(22,58,77),Color.FromArgb(37,34,72),8,0);
                DesignTheme.NeonOutline(e.Graphics,r,8,Color.FromArgb(130,DesignTheme.Accent),Color.FromArgb(100,DesignTheme.AccentSecondary),false);
                using (var stripe = new SolidBrush(DesignTheme.Accent)) e.Graphics.FillRectangle(stripe, new Rectangle(2, 10, 2, Math.Max(1, e.Item.Height - 20)));
            }
            protected override void OnRenderItemText(ToolStripItemTextRenderEventArgs e)
            {
                e.TextColor = e.Item.Enabled ? e.Item.ForeColor : DesignTheme.Muted;
                DesignTheme.TextAt(e.Graphics,e.Text,e.TextFont,e.TextColor,new Rectangle(40,0,Math.Max(1,e.Item.Width-68),e.Item.Height),TextFormatFlags.Left|TextFormatFlags.VerticalCenter|TextFormatFlags.NoPadding|TextFormatFlags.SingleLine|TextFormatFlags.NoPrefix|TextFormatFlags.EndEllipsis);
                string id=e.Item.Name??"";string glyph=id.Contains("remove")||id.Contains("clear")?"\uE74D":id.Contains("favourite")?"\uE734":id.Contains("queue")?"\uE8FD":id.Contains("play")||id.Contains("listen")?"\uE768":id.Contains("edit")||id.Contains("rename")?"\uE70F":id.Contains("relocate")?"\uE8B7":id.Contains("open")?"\uE8E5":"\uE10C";
                using(var icon=new Font("Segoe MDL2 Assets",14,GraphicsUnit.Pixel))
                    DesignTheme.TextAt(e.Graphics,glyph,icon,e.Item.Enabled?(e.Item.ForeColor==DesignTheme.Danger?DesignTheme.Danger:DesignTheme.Accent):DesignTheme.Border,new Rectangle(11,0,20,e.Item.Height),TextFormatFlags.VerticalCenter|TextFormatFlags.HorizontalCenter|TextFormatFlags.NoPadding);
            }
            protected override void OnRenderArrow(ToolStripArrowRenderEventArgs e) { e.ArrowColor = e.Item.Enabled ? DesignTheme.AccentSecondary : DesignTheme.Border; base.OnRenderArrow(e); }
            protected override void OnRenderSeparator(ToolStripSeparatorRenderEventArgs e)
            {
                using (var pen = new Pen(DesignTheme.Border)) e.Graphics.DrawLine(pen, 12, e.Item.Height / 2, e.Item.Width - 12, e.Item.Height / 2);
            }
        }

        private sealed class ReviewMenuColors : ProfessionalColorTable
        {
            public override Color ToolStripDropDownBackground { get { return DesignTheme.Panel; } }
            public override Color MenuBorder { get { return DesignTheme.Border; } }
            public override Color MenuItemSelected { get { return DesignTheme.Elevated; } }
            public override Color MenuItemBorder { get { return DesignTheme.Elevated; } }
            public override Color ImageMarginGradientBegin { get { return DesignTheme.Panel; } }
            public override Color ImageMarginGradientMiddle { get { return DesignTheme.Panel; } }
            public override Color ImageMarginGradientEnd { get { return DesignTheme.Panel; } }
        }
    }
}
