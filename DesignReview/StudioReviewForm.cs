using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Linq;
using System.Windows.Forms;

namespace Pianino.DesignReview
{
    // Review-only native Windows UI. It has no audio, game-input or update endpoint.
    // Its controls, menu hierarchy and renderer are source components for the proposed redesign.
    public sealed class StudioReviewForm : Form
    {
        private readonly Panel navigation = new Panel();
        private readonly Panel header = new Panel();
        private readonly SurfacePanel score = new SurfacePanel();
        private readonly SurfacePanel library = new SurfacePanel();
        private readonly SurfacePanel transport = new SurfacePanel();
        private readonly Label title = DesignTheme.Label("Interstellar", 28);
        private readonly Label detail = DesignTheme.Label("MIDI   ·   4:21   ·   Готова к игре", 14, true);
        private readonly Label section = DesignTheme.Label("Студия", 22);
        private readonly Label scoreLabel = DesignTheme.Label("Партитура", 16);
        private readonly Label targetLabel = DesignTheme.Label("Окно игры", 12, true);
        private readonly Label gameTarget = DesignTheme.Label("Majestic — пианино", 14);
        private readonly Label instruction = DesignTheme.Label("Играйте подсвеченные ноты. Композиция подождёт вас.", 13, true);
        private readonly Label locationLabel = DesignTheme.Label("Где играть", 12, true);
        private readonly Label methodLabel = DesignTheme.Label("Как играть", 12, true);
        private readonly Label volumeLabel = DesignTheme.Label("Прослушивание  70%", 12, true);
        private readonly Label timer = DesignTheme.Label("0:00 / 4:21", 13, true);
        private readonly Button selectTarget = DesignTheme.Button("Выбрать окно", 132);
        private readonly Button overlayButton = DesignTheme.Button("Оверлей нот", 158);
        private readonly Button parameters = DesignTheme.Button("Параметры", 126);
        private readonly Button start = DesignTheme.Button("Начать · F2", 146, true);
        private readonly Button previous = DesignTheme.Button("‹", 36);
        private readonly Button next = DesignTheme.Button("›", 36);
        private readonly Button pause = DesignTheme.Button("Пауза · F3", 126);
        private readonly Button stop = DesignTheme.Button("Стоп · F4", 118);
        private readonly Button tracks = DesignTheme.Button("Дорожки", 100);
        private readonly Button notationMenu = DesignTheme.Button("···", 40);
        private readonly SegmentControl place = new SegmentControl("В игре", "На компьютере");
        private readonly SegmentControl method = new SegmentControl("Автоматически", "Самостоятельно");
        private readonly SegmentControl scoreView = new SegmentControl("Ноты", "Клавиши");
        private readonly ReviewSlider volume = new ReviewSlider(0, 100, 70);
        private readonly ReviewSeekBar seek = new ReviewSeekBar();
        private readonly PianoRollCanvas piano = new PianoRollCanvas();
        private readonly SongListControl songs = new SongListControl();
        private readonly TextBox search = new TextBox();
        private readonly Panel searchBox = new Panel();
        private readonly SegmentControl libraryTabs = new SegmentControl("Все", "Избранное", "Очередь");
        private readonly Button add = DesignTheme.Button("Добавить", 100);
        private readonly Button collectionMenu = DesignTheme.Button("···", 38);
        private readonly Label collectionTitle = DesignTheme.Label("Композиции", 17);
        private readonly Label count = DesignTheme.Label("128", 13, true);
        private readonly Label footer = DesignTheme.Label("Выберите композицию, затем нажмите «Начать».", 12, true);
        private readonly Label emptyTitle = DesignTheme.Label("Добавьте первую композицию", 25);
        private readonly Label emptyHelp = DesignTheme.Label("Откройте MIDI или найдите музыку в каталоге.", 15, true);
        private readonly Button emptyImport = DesignTheme.Button("Открыть MIDI", 160, true);
        private readonly List<NavItem> navItems = new List<NavItem>();
        private bool empty, active, isPaused;
        public event EventHandler OverlayRequested;
        public Button OverlayButton { get { return overlayButton; } }
        public SongListControl SongList { get { return songs; } }
        public string LastAction { get; private set; }

        public StudioReviewForm()
        {
            FormBorderStyle = FormBorderStyle.None; StartPosition = FormStartPosition.Manual; Location = Point.Empty;
            ClientSize = new Size(1920, 1080); BackColor = DesignTheme.Background; ForeColor = DesignTheme.Text;
            Font = DesignTheme.Regular(14); AutoScaleMode = AutoScaleMode.None; Text = "Pianino Studio — дизайн для согласования";
            MinimumSize = new Size(1100, 700); DoubleBuffered = true; KeyPreview = true;
            navigation.BackColor = DesignTheme.Background; header.BackColor = DesignTheme.Background;
            Controls.AddRange(new Control[] { navigation, header, title, detail, targetLabel, gameTarget, selectTarget, overlayButton, parameters, score, library, transport, footer });
            section.Font = DesignTheme.Bold(22); header.Controls.Add(section);
            var status = DesignTheme.Label("Готово", 13, true); status.Location = new Point(14, 14); status.Anchor = AnchorStyles.Top | AnchorStyles.Right; status.Name = "ReadyStatus"; header.Controls.Add(status);
            var tools = DesignTheme.Button("Инструменты", 132); tools.Name = "ToolsButton"; header.Controls.Add(tools);
            tools.Click += (s,e) => { var m = new ContextMenuStrip(); m.Items.Add("Импорт MIDI", null, (ss,ee) => SetAction("Импорт MIDI")); m.Items.Add("YouTube → MIDI", null,(ss,ee)=>SetAction("YouTube → MIDI")); m.Items.Add("Хранение и диагностика",null,(ss,ee)=>SetAction("Хранение и диагностика")); m.Show(tools,new Point(0,tools.Height)); };
            BuildNavigation();
            title.Font = DesignTheme.Bold(28);
            overlayButton.Click += (s,e) => { if (OverlayRequested != null) OverlayRequested(this, EventArgs.Empty); };
            selectTarget.Click += (s,e) => { gameTarget.Text = "Выберите окно игры…"; SetAction("Выбор окна игры"); };
            parameters.Click += (s,e) => SetAction("Параметры открытой партии");
            score.Controls.AddRange(new Control[] { scoreLabel, scoreView, tracks, notationMenu, piano, emptyTitle, emptyHelp, emptyImport });
            emptyTitle.Font = DesignTheme.Bold(25); emptyTitle.Visible = emptyHelp.Visible = emptyImport.Visible = false;
            scoreView.SelectionChanged += (s,e)=> { piano.KeyboardMode = scoreView.SelectedIndex == 1; piano.Invalidate(); };
            tracks.Click += (s,e)=>SetAction("Дорожки композиции");
            notationMenu.Click += (s,e) => CompositionMenu.CreatePartActions(SetAction).Show(notationMenu,new Point(0,notationMenu.Height));
            library.Controls.AddRange(new Control[] { collectionTitle,count,add,collectionMenu,libraryTabs,searchBox,songs });
            searchBox.BackColor = DesignTheme.Background;
            var searchIcon=DesignTheme.Label("Поиск",13,true); searchIcon.Location=new Point(12,9); searchBox.Controls.Add(searchIcon);
            search.BorderStyle = BorderStyle.None; search.BackColor = DesignTheme.Background; search.ForeColor = DesignTheme.Text; search.Font = DesignTheme.Regular(14); searchBox.Controls.Add(search);
            search.TextChanged += (s,e) => { songs.Filter = search.Text; songs.Invalidate(); };
            songs.Selected += (s,e) => { title.Text=songs.SelectedTitle; detail.Text="MIDI   ·   "+songs.SelectedDuration+"   ·   Готова к игре"; timer.Text="0:00 / "+songs.SelectedDuration; };
            songs.MenuRequested += (s,e) => CompositionMenu.Create(SetAction).Show(songs,e.Location);
            add.Click += (s,e)=> {var m=new ContextMenuStrip();m.Items.Add("Открыть MIDI…",null,(ss,ee)=>SetAction("Открыть MIDI"));m.Items.Add("Добавить ноты…",null,(ss,ee)=>SetAction("Добавить ноты"));m.Show(add,new Point(0,add.Height));};
            collectionMenu.Click += (s,e)=>CompositionMenu.CreateCollection(SetAction).Show(collectionMenu,new Point(0,collectionMenu.Height));
            libraryTabs.SelectionChanged += (s,e)=> { songs.Tab=libraryTabs.SelectedIndex; songs.Invalidate(); };
            transport.Controls.AddRange(new Control[] { locationLabel,methodLabel,place,method,instruction,previous,start,pause,stop,next,volumeLabel,volume,seek,timer });
            previous.Font=DesignTheme.Regular(24);next.Font=DesignTheme.Regular(24);
            previous.AccessibleName="Предыдущая композиция";next.AccessibleName="Следующая композиция";
            var tips=new ToolTip();tips.SetToolTip(previous,"Предыдущая композиция");tips.SetToolTip(next,"Следующая композиция");
            previous.Click+=(s,e)=>songs.MoveSelection(-1);next.Click+=(s,e)=>songs.MoveSelection(1);
            method.SelectItem(1);
            place.SelectionChanged += (s,e)=>UpdateTransport(); method.SelectionChanged += (s,e)=>UpdateTransport();
            volume.Height=26;volume.BackColor=DesignTheme.Panel;
            volume.ValueChanged+=(s,e)=>volumeLabel.Text="Прослушивание  "+volume.Value+"%";
            start.Click+=(s,e)=> {active=true;isPaused=false;UpdateTransport();};
            pause.Click+=(s,e)=> {if(active){isPaused=!isPaused;UpdateTransport();}};
            stop.Click+=(s,e)=> {active=false;isPaused=false;UpdateTransport();};
            KeyDown+=(s,e)=> {if(e.KeyCode==Keys.F2)start.PerformClick();if(e.KeyCode==Keys.F3)pause.PerformClick();if(e.KeyCode==Keys.F4)stop.PerformClick();};
            Resize+=(s,e)=>ApplyLayout(); ApplyLayout(); UpdateTransport();
        }
        private void BuildNavigation()
        {
            var brand=DesignTheme.Label("PIANINO",23);brand.Font=DesignTheme.Bold(23);brand.Location=new Point(28,27);navigation.Controls.Add(brand);
            var music=DesignTheme.Label("МУЗЫКА",11,true);music.Location=new Point(28,114);navigation.Controls.Add(music);
            AddNav("Студия", "\uE8F1", 143, true);AddNav("Каталог MIDI", "\uE8D6",194,false);AddNav("Каталог нот","\uE8A5",245,false);
            var tools=DesignTheme.Label("ИНСТРУМЕНТЫ",11,true);tools.Location=new Point(28,327);navigation.Controls.Add(tools);
            AddNav("Импорт", "\uE896",356,false);AddNav("YouTube → MIDI","\uE714",407,false);AddNav("Предпросмотр","\uE7F6",458,false);
            AddNav("Настройки","\uE713",547,false);AddNav("Помощь","\uE897",598,false);
            var hint=DesignTheme.Label("Pianino Studio",12,true);hint.Name="NavigationFooter";navigation.Controls.Add(hint);
        }
        private void AddNav(string text,string glyph,int y,bool selected)
        {var n=new NavItem(text,glyph,selected){Location=new Point(12,y),Size=new Size(184,42)};navigation.Controls.Add(n);navItems.Add(n);n.Click+=(s,e)=>{if(text=="Предпросмотр"){SetLocalManual();}else if(text=="Студия"){SetGameManual();}else SetAction(text);};}
        public void SetAction(string text) { LastAction=text;footer.Text=text+" — пример расположения команды в дизайн-сборке"; }
        public void SetLocalManual() { place.SelectItem(1);method.SelectItem(1);section.Text="Предпросмотр";UpdateTransport(); }
        public void SetGameManual() { place.SelectItem(0);method.SelectItem(1);section.Text="Студия";UpdateTransport(); }
        public void SetEmpty(bool value) {empty=value;if(value){active=false;isPaused=false;}title.Text=value?"Ваша музыка начинается здесь":"Interstellar";detail.Text=value?"Добавьте MIDI или композицию из каталога":"MIDI   ·   4:21   ·   Готова к игре";count.Text=value?"0":"128";timer.Text=value?"0:00 / 0:00":"0:00 / 4:21";parameters.Enabled=!value;piano.Visible=!value;scoreLabel.Visible=scoreView.Visible=tracks.Visible=notationMenu.Visible=!value;emptyTitle.Visible=emptyHelp.Visible=emptyImport.Visible=value;songs.Empty=value;songs.Invalidate();UpdateTransport();}
        private void UpdateTransport()
        {
            bool local=place.SelectedIndex==1, manual=method.SelectedIndex==1;
            section.Text=local?"Предпросмотр":"Студия";
            foreach(var item in navItems)item.SetSelected(item.Text==section.Text);
            gameTarget.Visible=targetLabel.Visible=selectTarget.Visible=!local;
            pause.Enabled=stop.Enabled=active;start.Enabled=!empty;previous.Enabled=next.Enabled=!empty&&!active;place.Enabled=method.Enabled=!active;start.Text=active?(isPaused?"Продолжить · F3":"Играем"):(manual?"Начать · F2":"Играть · F2");
            pause.Text=isPaused?"Продолжить · F3":"Пауза · F3";
            instruction.Text=empty?"Добавьте композицию, чтобы начать.":isPaused?"Пауза. Продолжим с той же ноты.":active&&manual?"Ждём E + O. Уже сыгранная часть аккорда сохранена.":manual?"Играйте подсвеченные ноты. Композиция подождёт вас.":local?"Прослушайте композицию на компьютере.":"Приложение исполнит композицию в выбранном окне игры.";
            footer.Text=local?"Звук воспроизводится в Pianino Studio.":"Громкость прослушивания меняет звук приложения. Звук игры настраивается в игре.";
            piano.ManualMode=manual;piano.Invalidate();
        }
        public void ApplyLayout()
        {
            if(header==null||header.Controls.Count<3)return;
            bool compact=ClientSize.Width<1500;int nav=compact?186:208,pad=compact?20:28;
            int x=nav+pad,w=ClientSize.Width-x-pad,top=86,listW=compact?292:344,gap=20;
            navigation.Bounds=new Rectangle(0,0,nav,ClientSize.Height);header.Bounds=new Rectangle(nav,0,ClientSize.Width-nav,76);
            section.Location=new Point(pad,24);header.Controls["ToolsButton"].Bounds=new Rectangle(header.Width-pad-132,20,132,36);
            header.Controls["ReadyStatus"].Location=new Point(header.Width-pad-216,31);
            foreach(var item in navItems)item.Width=nav-24;
            navigation.Controls["NavigationFooter"].Location=new Point(28,ClientSize.Height-36);
            title.Location=new Point(x,top+7);title.MaximumSize=new Size(Math.Max(200,w-340),0);detail.Location=new Point(x,top+49);
            overlayButton.Bounds=new Rectangle(x+w-158,top+14,158,40);parameters.Bounds=new Rectangle(x+w-296,top+14,126,40);
            targetLabel.Location=new Point(x,top+86);gameTarget.Location=new Point(x+88,top+84);selectTarget.Bounds=new Rectangle(x+310,top+75,132,36);
            int y=top+130,transportH=compact?190:174,footerH=34,bottom=ClientSize.Height-footerH;
            int centerW=w-listW-gap,scoreH=bottom-y-transportH-16;
            score.Bounds=new Rectangle(x,y,centerW,scoreH);library.Bounds=new Rectangle(x+centerW+gap,y,listW,bottom-y);
            transport.Bounds=new Rectangle(x,y+scoreH+16,centerW,transportH);footer.Location=new Point(x,ClientSize.Height-25);footer.MaximumSize=new Size(w,20);
            scoreLabel.Location=new Point(20,19);scoreView.Bounds=new Rectangle(137,11,190,36);tracks.Bounds=new Rectangle(centerW-158,11,100,36);notationMenu.Bounds=new Rectangle(centerW-50,11,36,36);
            piano.Bounds=new Rectangle(16,63,centerW-32,Math.Max(120,scoreH-78));
            emptyTitle.Location=new Point(30,Math.Max(50,scoreH/2-55));emptyHelp.Location=new Point(30,Math.Max(87,scoreH/2-14));emptyImport.Location=new Point(30,Math.Max(123,scoreH/2+30));
            collectionTitle.Location=new Point(18,19);count.Location=new Point(listW-45,24);add.Bounds=new Rectangle(18,56,listW-76,36);collectionMenu.Bounds=new Rectangle(listW-50,56,34,36);
            libraryTabs.Bounds=new Rectangle(15,105,listW-30,36);searchBox.Bounds=new Rectangle(16,155,listW-32,37);search.Bounds=new Rectangle(67,9,listW-110,24);
            songs.Bounds=new Rectangle(8,207,listW-16,library.Height-217);
            int modesY=32;locationLabel.Location=new Point(16,12);methodLabel.Location=new Point(compact?262:298,12);
            place.Bounds=new Rectangle(14,modesY,compact?232:266,38);method.Bounds=new Rectangle(compact?258:294,modesY,compact?286:304,38);
            instruction.Location=new Point(17,80);instruction.MaximumSize=new Size(centerW-34,20);
            previous.Bounds=new Rectangle(16,108,36,40);start.Bounds=new Rectangle(60,108,146,40);pause.Bounds=new Rectangle(214,108,126,40);stop.Bounds=new Rectangle(348,108,118,40);next.Bounds=new Rectangle(474,108,36,40);
            volumeLabel.Location=new Point(Math.Max(440,centerW-202),108);volume.Bounds=new Rectangle(Math.Max(433,centerW-211),127,192,24);
            seek.Bounds=new Rectangle(18,transportH-17,Math.Max(130,centerW-150),10);timer.Location=new Point(centerW-112,transportH-26);
            if(compact){seek.Top=transportH-20;timer.Top=transportH-29;}
            Invalidate(true);
        }
        protected override void OnPaint(PaintEventArgs e)
        {base.OnPaint(e);using(var p=new Pen(DesignTheme.Border)){e.Graphics.DrawLine(p,navigation.Right,0,navigation.Right,Height);e.Graphics.DrawLine(p,navigation.Right,75,Width,75);}}
    }

    public sealed class NavItem : Control
    {
        private readonly string glyph;private bool selected;
        public NavItem(string text,string glyph,bool selected){Text=text;this.glyph=glyph;this.selected=selected;Font=DesignTheme.Regular(14);Cursor=Cursors.Hand;DoubleBuffered=true;}
        public void SetSelected(bool value){if(selected==value)return;selected=value;Invalidate();}
        protected override void OnPaint(PaintEventArgs e)
        {e.Graphics.SmoothingMode=SmoothingMode.AntiAlias;e.Graphics.Clear(DesignTheme.Background);if(selected)DesignTheme.FillRound(e.Graphics,Color.FromArgb(31,60,67),ClientRectangle,8);Color c=selected?DesignTheme.Accent:DesignTheme.Text;using(var f=new Font("Segoe MDL2 Assets",16,GraphicsUnit.Pixel))DesignTheme.TextAt(e.Graphics,glyph,f,c,new Rectangle(13,0,24,Height));using(var f=selected?DesignTheme.Bold(14):DesignTheme.Regular(14))DesignTheme.TextAt(e.Graphics,Text,f,c,new Rectangle(46,0,Width-49,Height));if(selected)using(var b=new SolidBrush(DesignTheme.Accent))e.Graphics.FillRectangle(b,1,11,3,Height-22);}
    }

    public sealed class ReviewSeekBar : Control
    {
        private float fraction;
        public ReviewSeekBar(){DoubleBuffered=true;Cursor=Cursors.Hand;}
        protected override void OnMouseDown(MouseEventArgs e){fraction=Math.Max(0,Math.Min(1,(float)e.X/Math.Max(1,Width)));Invalidate();base.OnMouseDown(e);}
        protected override void OnPaint(PaintEventArgs e){e.Graphics.SmoothingMode=SmoothingMode.AntiAlias;e.Graphics.Clear(DesignTheme.Panel);DesignTheme.FillRound(e.Graphics,Color.FromArgb(55,76,91),new RectangleF(0,Height/2f-2,Width,4),2);if(fraction>0)DesignTheme.FillRound(e.Graphics,DesignTheme.Accent,new RectangleF(0,Height/2f-2,Width*fraction,4),2);using(var b=new SolidBrush(DesignTheme.Accent))e.Graphics.FillEllipse(b,Math.Max(0,Width*fraction-4),Height/2f-4,8,8);}
    }

    public sealed class SongListControl : Control
    {
        private readonly string[] names={"Interstellar","Experience","River Flows in You","Comptine d’un autre été","Time","Blinding Lights","Fallout 4 Theme","Rush E","GTA: San Andreas — Intro","Harry Potter — Main Theme"};
        private readonly string[] durations={"4:21","5:16","3:08","2:21","4:35","3:20","2:49","2:25","0:29","1:03"};
        private int selected;
        public string Filter {get;set;}public bool Empty{get;set;}public int Tab{get;set;}
        public event EventHandler Selected;public event MouseEventHandler MenuRequested;
        public string SelectedTitle{get{return names[selected];}}public string SelectedDuration{get{return durations[selected];}}
        public SongListControl(){DoubleBuffered=true;Cursor=Cursors.Hand;Font=DesignTheme.Regular(14);}
        public void MoveSelection(int delta){if(Empty)return;selected=Math.Max(0,Math.Min(names.Length-1,selected+delta));Invalidate();if(Selected!=null)Selected(this,EventArgs.Empty);}
        private int[] VisibleItems(){return Enumerable.Range(0,names.Length).Where(i=>(string.IsNullOrEmpty(Filter)||names[i].IndexOf(Filter,StringComparison.OrdinalIgnoreCase)>=0)&&(Tab==0||Tab==1&&i<3||Tab==2&&i<3)).ToArray();}
        protected override void OnMouseDown(MouseEventArgs e){base.OnMouseDown(e);if(Empty)return;int row=e.Y/62;var items=VisibleItems();if(row>=items.Length)return;selected=items[row];Invalidate();if(Selected!=null)Selected(this,EventArgs.Empty);if(e.Button==MouseButtons.Right&&MenuRequested!=null)MenuRequested(this,e);}
        protected override void OnPaint(PaintEventArgs e)
        {
            e.Graphics.SmoothingMode=SmoothingMode.AntiAlias;e.Graphics.Clear(DesignTheme.Panel);
            if(Empty){using(var f=DesignTheme.Regular(14))DesignTheme.TextAt(e.Graphics,"Пока нет композиций",f,DesignTheme.Muted,new Rectangle(14,22,Width-28,30));return;}
            var items=VisibleItems();using(var f=DesignTheme.Regular(14))using(var b=DesignTheme.Bold(14))using(var sub=DesignTheme.Regular(12))
            for(int row=0;row<items.Length;row++)
            {
                int i=items[row],y=row*62;if(y>=Height)break;bool current=i==selected;
                if(current)DesignTheme.FillRound(e.Graphics,Color.FromArgb(31,60,67),new RectangleF(2,y+2,Width-4,58),7);
                DesignTheme.TextAt(e.Graphics,names[i],current?b:f,DesignTheme.Text,new Rectangle(13,y+8,Width-68,24));
                DesignTheme.TextAt(e.Graphics,durations[i],sub,DesignTheme.Muted,new Rectangle(Width-51,y+10,42,22),TextFormatFlags.Right|TextFormatFlags.VerticalCenter|TextFormatFlags.NoPadding);
                DesignTheme.TextAt(e.Graphics,(current?"Выбрана  ·  ":"")+"MIDI",sub,current?DesignTheme.Accent:DesignTheme.Muted,new Rectangle(13,y+33,Width-26,20));
            }
        }
    }

    public sealed class PianoRollCanvas : Control
    {
        public bool KeyboardMode{get;set;}public bool ManualMode{get;set;}
        public PianoRollCanvas(){DoubleBuffered=true;BackColor=DesignTheme.Panel;}
        protected override void OnPaint(PaintEventArgs e)
        {
            var g=e.Graphics;g.Clear(DesignTheme.Panel);g.SmoothingMode=SmoothingMode.AntiAlias;
            int left=44,top=31,right=Width-12,bottom=Height-29;float h=bottom-top,w=right-left;
            using(var f=DesignTheme.Regular(12))using(var pen=new Pen(Color.FromArgb(47,65,79)))
            {
                for(int i=0;i<8;i++){float x=left+w*i/7;g.DrawLine(pen,x,top,x,bottom);DesignTheme.TextAt(g,(i*2)+"с",f,DesignTheme.Muted,new Rectangle((int)x-10,0,42,22));}
                for(int i=0;i<5;i++){float y=top+h*i/4;g.DrawLine(pen,left,y,right,y);DesignTheme.TextAt(g,"C"+(6-i),f,DesignTheme.Muted,new Rectangle(0,(int)y-11,34,22));}
            }
            float[][] notes={new float[]{.04f,.47f,.96f,.017f},new float[]{.34f,.37f,.17f,.017f},new float[]{.51f,.33f,.17f,.017f},new float[]{.68f,.37f,.04f,.017f},new float[]{.72f,.33f,.04f,.017f},new float[]{.76f,.31f,.17f,.017f},new float[]{.93f,.33f,.07f,.017f},new float[]{.34f,.61f,.17f,.017f},new float[]{.51f,.57f,.17f,.017f},new float[]{.68f,.61f,.04f,.017f},new float[]{.72f,.57f,.04f,.017f},new float[]{.76f,.55f,.17f,.017f},new float[]{.93f,.57f,.07f,.017f},new float[]{.34f,.83f,.17f,.017f},new float[]{.51f,.79f,.17f,.017f},new float[]{.68f,.83f,.04f,.017f},new float[]{.72f,.79f,.04f,.017f},new float[]{.76f,.77f,.17f,.017f},new float[]{.93f,.79f,.07f,.017f}};
            foreach(var n in notes)DesignTheme.FillRound(g,DesignTheme.Accent,new RectangleF(left+n[0]*w,top+n[1]*h,n[2]*w,Math.Max(5,n[3]*h)),2);
            using(var p=new Pen(Color.FromArgb(220,232,239,245),2))g.DrawLine(p,left,top,left,bottom);
            if(KeyboardMode)
            {using(var f=DesignTheme.Regular(12))DesignTheme.TextAt(g,"1  2  3  4  5  6  7  8  9  0   Q W E R T Y U I O P   A S D F G H J K L   Z X C V B N M",f,DesignTheme.Muted,new Rectangle(left,bottom+4,(int)w,22));}
        }
    }
}
