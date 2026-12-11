using System;
using System.Globalization;
using System.Linq;
using System.Windows.Forms;
using System.Drawing;
using System.IO;
using System.Text;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    internal sealed class PerformanceHistoryForm3187 : Form
    {
        private readonly PerformanceHistoryData3187 data;
        private readonly StudioSegment3180 tabs;
        internal PerformanceHistoryForm3187(PerformanceHistoryData3187 value,Font font)
        {
            data=value??throw new ArgumentNullException(nameof(value));
            Name="PerformanceHistory3187";Text="Neon Assist · результаты и рекорды";
            Font=font;StartPosition=FormStartPosition.CenterParent;AutoScaleMode=AutoScaleMode.Font;
            ShowInTaskbar=false;MinimizeBox=false;MaximizeBox=true;
            ClientSize=new Size(1100,600);MinimumSize=new Size(490,320);
            var root=new TableLayoutPanel{Dock=DockStyle.Fill,AutoSize=false,GrowStyle=TableLayoutPanelGrowStyle.FixedSize,ColumnCount=1,RowCount=4,Padding=new Padding(16)};
            root.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
            root.RowStyles.Add(new RowStyle(SizeType.AutoSize));root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            root.RowStyles.Add(new RowStyle(SizeType.Percent,100));root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            var info=new Label{AutoSize=true,MaximumSize=new Size(730,0),Text=
                "Фиксированная партия на ПК · Результаты — "+data.Recent.Length+" · Рекорды — "+data.Records.Length+"\r\n"+
                "Рекорды сравниваются только для одной карты нот, сложности и калибровки."+
                (data.Recovered?" Восстановлена резервная копия.":"")};
            tabs=new StudioSegment3180("Последние результаты","Личные рекорды")
            {Dock=DockStyle.Fill,Name="PerformanceHistoryTabs3187",Height=44,AccessibleName="Раздел результатов"};
            var surface=new StudioNeonSurface3180{Dock=DockStyle.Fill,Padding=new Padding(6)};
            var recent=Grid(data.Recent,"PerformanceRecent3187");
            var best=Grid(data.Records.OrderByDescending(e=>e.CompletedUtc,StringComparer.Ordinal).ToArray(),"PerformanceRecords3187");
            surface.Controls.Add(recent);surface.Controls.Add(best);best.Visible=false;
            tabs.SelectionChanged+=(s,e)=>{recent.Visible=tabs.SelectedIndex==0;best.Visible=tabs.SelectedIndex==1;
                if(best.Visible)best.BringToFront();else recent.BringToFront();};
            var actions=new FlowLayoutPanel{Dock=DockStyle.Fill,AutoSize=true,AutoSizeMode=AutoSizeMode.GrowAndShrink,FlowDirection=FlowDirection.LeftToRight,WrapContents=true};
            var close=new StudioButton{Name="PerformanceHistoryClose3187",Text="Закрыть",AutoSize=true,DialogResult=DialogResult.Cancel};
            close.Click+=(s,e)=>Close();
            var export=new StudioButton{Name="PerformanceExport3187",Text="Экспорт CSV…",AutoSize=true};
            export.Click+=(s,e)=>Export();
            actions.Controls.AddRange(new Control[]{export,close});root.Controls.Add(info,0,0);root.Controls.Add(tabs,0,1);root.Controls.Add(surface,0,2);root.Controls.Add(actions,0,3);
            Controls.Add(root);CancelButton=close;
            Action fit=()=>info.MaximumSize=new Size(Math.Max(120,root.ClientSize.Width-root.Padding.Horizontal-12),0);
            root.ClientSizeChanged+=(s,e)=>fit();fit();
            StudioTheme.Secondary(info);StudioTheme.Apply(this);StudioTheme.Primary(export);
            PerformanceDialog3187.FitToScreen(this,null);
            foreach(var grid in new[]{recent,best})
            {
                grid.BackgroundColor=StudioTheme.Background;grid.GridColor=StudioTheme.Panel;
                grid.EnableHeadersVisualStyles=false;
                grid.ColumnHeadersDefaultCellStyle.BackColor=StudioTheme.Panel;
                grid.ColumnHeadersDefaultCellStyle.ForeColor=StudioTheme.Text;
                grid.ColumnHeadersDefaultCellStyle.SelectionBackColor=StudioTheme.Panel;
                grid.ColumnHeadersDefaultCellStyle.SelectionForeColor=StudioTheme.Accent;
                grid.BorderStyle=BorderStyle.None;
                grid.DefaultCellStyle.BackColor=StudioTheme.Input;grid.DefaultCellStyle.ForeColor=StudioTheme.Text;
                grid.DefaultCellStyle.SelectionBackColor=StudioTheme.Selection;grid.DefaultCellStyle.SelectionForeColor=StudioTheme.Text;
                grid.ColumnHeadersHeightSizeMode=DataGridViewColumnHeadersHeightSizeMode.DisableResizing;
                grid.ColumnHeadersHeight=Math.Max(26,grid.Font.Height+12);
                FitColumns(grid);
            }
        }
        private static void FitColumns(DataGridView grid)
        {
            // Measure once after the theme has selected the actual fonts. Keep dates and
            // numbers intact even when the viewport requires horizontal scrolling.
            Font headerFont=grid.ColumnHeadersDefaultCellStyle.Font??grid.Font;
            Font bodyFont=grid.DefaultCellStyle.Font??grid.Font;
            grid.RowTemplate.Height=2*bodyFont.Height+10;
            grid.Columns[0].DefaultCellStyle.WrapMode=DataGridViewTriState.True;
            grid.Columns[1].DefaultCellStyle.WrapMode=DataGridViewTriState.True;
            int[] widths=new int[grid.Columns.Count];
            foreach(DataGridViewColumn col in grid.Columns)
            {
                widths[col.Index]=TextRenderer.MeasureText(col.HeaderText,headerFont).Width+10;
                if(col.Index<3)continue;
                col.DefaultCellStyle.Alignment=DataGridViewContentAlignment.MiddleCenter;
                col.HeaderCell.Style.Alignment=DataGridViewContentAlignment.MiddleCenter;
            }
            foreach(DataGridViewRow row in grid.Rows)
            {
                row.Height=grid.RowTemplate.Height;
                foreach(DataGridViewCell cell in row.Cells)
                {
                    if(cell.ColumnIndex==1)continue;
                    string value=Convert.ToString(cell.Value,CultureInfo.CurrentCulture);
                    widths[cell.ColumnIndex]=Math.Max(widths[cell.ColumnIndex],TextRenderer.MeasureText(value,bodyFont).Width+10);
                    cell.ToolTipText=value.Replace("\r\n"," ");
                }
            }
            widths[1]=Math.Max(widths[1],9*bodyFont.Height);
            foreach(DataGridViewColumn col in grid.Columns)
            {
                col.MinimumWidth=widths[col.Index];
                col.Width=col.MinimumWidth;
            }
            grid.Columns[1].AutoSizeMode=DataGridViewAutoSizeColumnMode.Fill;
        }
        private static string Date(PerformanceHistoryEntry3187 e)
        {return DateTime.ParseExact(e.CompletedUtc,"o",CultureInfo.InvariantCulture,DateTimeStyles.RoundtripKind).ToLocalTime().ToString("dd.MM.yyyy HH:mm");}
        private static DataGridView Grid(PerformanceHistoryEntry3187[] entries,string name)
        {
            var grid=new DataGridView{Name=name,Dock=DockStyle.Fill,ReadOnly=true,AllowUserToAddRows=false,AllowUserToDeleteRows=false,
                AllowUserToResizeRows=false,RowHeadersVisible=false,AutoSizeColumnsMode=DataGridViewAutoSizeColumnsMode.None,
                SelectionMode=DataGridViewSelectionMode.FullRowSelect,MultiSelect=false,ScrollBars=ScrollBars.Both,
                AutoSizeRowsMode=DataGridViewAutoSizeRowsMode.None,Margin=Padding.Empty,MinimumSize=Size.Empty};
            string[] columns={"Дата","Композиция","Уровень","Ранг","Очки","Точность","Комбо","Свои / все"};
            foreach(string title in columns)grid.Columns.Add(new DataGridViewTextBoxColumn{HeaderText=title,SortMode=DataGridViewColumnSortMode.NotSortable});
            grid.Columns[7].ToolTipText="Ноты вашей партии / все ноты";
            foreach(var e in entries)
            {
                int row=grid.Rows.Add(Date(e).Replace(" ","\r\n"),e.Song,e.LevelName(),e.Rank(),e.Score,
                    (e.Accuracy()*100).ToString("0.#")+"%",e.BestCombo,e.UserNotes+" / "+(e.UserNotes+e.ProgramNotes));
                grid.Rows[row].Cells[1].ToolTipText=e.Song+"\r\nPerfect "+e.Perfect+" · Great "+e.Great+" · Good "+e.Good+
                    " · Miss "+e.Miss+" · лишних "+e.Wrong;
            }
            return grid;
        }
        private static string Csv(string value)
        {
            string v=value??"";
            // Spreadsheet clients must not execute a song title as a formula.
            if(v.TrimStart().Length>0&&"=+-@".IndexOf(v.TrimStart()[0])>=0)v="'"+v;
            return "\""+v.Replace("\"","\"\"")+"\"";
        }
        private void Export()
        {
            using(var file=new SaveFileDialog{Filter="CSV (*.csv)|*.csv",FileName=tabs.SelectedIndex==0?"neon-results.csv":"neon-records.csv",AddExtension=true,OverwritePrompt=true})
            {
                if(file.ShowDialog(this)!=DialogResult.OK)return;
                try
                {
                    var rows=tabs.SelectedIndex==0?data.Recent:data.Records;
                    var output=new StringBuilder("Дата;Композиция;Уровень;Ранг;Очки;Точность (%);Комбо;Perfect;Great;Good;Miss;Ошибки;Ноты пользователя;Ноты программы;Карта\r\n");
                    foreach(var e in rows)
                        output.AppendLine(string.Join(";",new[]{Csv(Date(e)),Csv(e.Song),Csv(e.LevelName()),e.Rank(),
                            e.Score.ToString(CultureInfo.InvariantCulture),(100*e.Accuracy()).ToString("0.00",CultureInfo.InvariantCulture),
                            e.BestCombo.ToString(CultureInfo.InvariantCulture),e.Perfect.ToString(),e.Great.ToString(),e.Good.ToString(),e.Miss.ToString(),e.Wrong.ToString(),e.UserNotes.ToString(),e.ProgramNotes.ToString(),e.Chart}));
                    File.WriteAllText(file.FileName,output.ToString(),new UTF8Encoding(true));
                }
                catch(Exception e)when(e is IOException||e is UnauthorizedAccessException)
                {MessageBox.Show(this,"Не удалось экспортировать результаты.\r\n"+e.Message,Text,MessageBoxButtons.OK,MessageBoxIcon.Warning);}
            }
        }
    }
}
