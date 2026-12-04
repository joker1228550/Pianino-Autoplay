namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    partial class GraphicalUserInterface
    {
        /// <summary>
        /// Required designer variable.
        /// </summary>
        private System.ComponentModel.IContainer components = null;

        /// <summary>
        /// Clean up any resources being used.
        /// </summary>
        /// <param name="disposing">true if managed resources should be disposed; otherwise, false.</param>
        protected override void Dispose(bool disposing)
        {
            if (disposing && (components != null))
            {
                components.Dispose();
            }
            base.Dispose(disposing);
        }

        #region Windows Form Designer generated code

        /// <summary>
        /// Required method for Designer support - do not modify
        /// the contents of this method with the code editor.
        /// </summary>
        private void InitializeComponent()
        {
            this.components = new System.ComponentModel.Container();
            this.tabControl1 = new StudioTabHost();
            this.MainTabPage = new System.Windows.Forms.TabPage();
            this.groupBox1 = new DarkUI.Controls.DarkGroupBox();
            this.MainSongCoverPictureBox = new System.Windows.Forms.PictureBox();
            this.MainSongMetaLabel = new System.Windows.Forms.Label();
            this.ErrorLabel = new System.Windows.Forms.Label();
            this.LoopCheckBox = new DarkUI.Controls.DarkCheckBox();
            this.ClearNotesButton = new StudioButton();
            this.VersionLabel = new System.Windows.Forms.Label();
            this.SaveButton = new StudioButton();
            this.LoadButton = new StudioButton();
            this.StopButton = new StudioButton();
            this.PlayButton = new StudioButton();
            this.NoteTextBox = new NotationEditor();
            this.SettingsTabPage = new System.Windows.Forms.TabPage();
            this.groupBox5 = new DarkUI.Controls.DarkGroupBox();
            this.getSongBpmLabel = new System.Windows.Forms.Label();
            this.ApiKeyStatusLabel = new System.Windows.Forms.Label();
            this.CheckApiKeyButton = new StudioButton();
            this.LowerTempoButton = new StudioButton();
            this.RaiseTempoButton = new StudioButton();
            this.ApplyTempoToCustomizationCheckBox = new DarkUI.Controls.DarkCheckBox();
            this.CustomDelayLowerTempoButton = new StudioButton();
            this.CustomDelayRaiseTempoButton = new StudioButton();
            this.getSongBpmRegGroup = new DarkUI.Controls.DarkGroupBox();
            this.timingGroupBox = new DarkUI.Controls.DarkGroupBox();
            this.singleKeyHoldLabel = new System.Windows.Forms.Label();
            this.SingleKeyHoldBox = new DarkUI.Controls.DarkNumericUpDown();
            this.chordDelayLabel = new System.Windows.Forms.Label();
            this.ChordDelayBox = new DarkUI.Controls.DarkNumericUpDown();
            this.maxNotesLabel = new System.Windows.Forms.Label();
            this.MaxNotesBox = new DarkUI.Controls.DarkNumericUpDown();
            this.burstGapLabel = new System.Windows.Forms.Label();
            this.BurstGapBox = new DarkUI.Controls.DarkNumericUpDown();
            this.OpenGetSongBpmSiteButton = new StudioButton();
            this.websiteUrlHintLabel = new System.Windows.Forms.Label();
            this.WebsiteUrlBox = new DarkUI.Controls.DarkTextBox();
            this.CopyWebsiteUrlButton = new StudioButton();
            this.backlinkUrlHintLabel = new System.Windows.Forms.Label();
            this.BacklinkUrlBox = new DarkUI.Controls.DarkTextBox();
            this.CopyBacklinkUrlButton = new StudioButton();
            this.GetSongBpmApiKeyBox = new DarkUI.Controls.DarkTextBox();
            this.label3 = new System.Windows.Forms.Label();
            this.label4 = new System.Windows.Forms.Label();
            this.label5 = new System.Windows.Forms.Label();
            this.FastDelayBox = new DarkUI.Controls.DarkNumericUpDown();
            this.label6 = new System.Windows.Forms.Label();
            this.NormalDelayBox = new DarkUI.Controls.DarkNumericUpDown();
            this.bpmLookupGroup = new DarkUI.Controls.DarkGroupBox();
            this.bpmSongLabel = new System.Windows.Forms.Label();
            this.BpmLookupTitleBox = new DarkUI.Controls.DarkTextBox();
            this.bpmArtistLabel = new System.Windows.Forms.Label();
            this.BpmLookupArtistBox = new DarkUI.Controls.DarkTextBox();
            this.FindBpmButton = new StudioButton();
            this.BpmLookupStatusLabel = new System.Windows.Forms.Label();
            this.bpmLookupHintLabel = new System.Windows.Forms.Label();
            this.groupBox4 = new DarkUI.Controls.DarkGroupBox();
            this.StopKeyTextBox = new DarkUI.Controls.DarkTextBox();
            this.StartKeyTextBox = new DarkUI.Controls.DarkTextBox();
            this.StopKeyLabel = new System.Windows.Forms.Label();
            this.StartKeyLabel = new System.Windows.Forms.Label();
            this.CustomizeTabButton = new System.Windows.Forms.TabPage();
            this.groupBox3 = new DarkUI.Controls.DarkGroupBox();
            this.CustomNoteNewCharacterBox = new DarkUI.Controls.DarkTextBox();
            this.RemoveAllNotesButton = new StudioButton();
            this.CustomNoteListBox = new System.Windows.Forms.ListBox();
            this.RemoveNoteButton = new StudioButton();
            this.AddNoteButton = new StudioButton();
            this.label7 = new System.Windows.Forms.Label();
            this.CustomNoteCharacterBox = new DarkUI.Controls.DarkTextBox();
            this.label8 = new System.Windows.Forms.Label();
            this.groupBox2 = new DarkUI.Controls.DarkGroupBox();
            this.RemoveAllDelayButton = new StudioButton();
            this.RemoveDelayButton = new StudioButton();
            this.label2 = new System.Windows.Forms.Label();
            this.CustomDelayTimeBox = new DarkUI.Controls.DarkNumericUpDown();
            this.label1 = new System.Windows.Forms.Label();
            this.CustomDelayCharacterBox = new DarkUI.Controls.DarkTextBox();
            this.AddDelayButton = new StudioButton();
            this.DelayListBox = new System.Windows.Forms.ListBox();
            this.VirtualPianoTabPage = new System.Windows.Forms.TabPage();
            this.VPStatusLabel = new System.Windows.Forms.Label();
            this.VPAppendCheckBox = new DarkUI.Controls.DarkCheckBox();
            this.VPImportMidiButton = new StudioButton();
            this.MidiOctaveOffsetBox = new DarkUI.Controls.DarkNumericUpDown();
            this.toolTip1 = new System.Windows.Forms.ToolTip(this.components);
            this.vpGroupUrl = new DarkUI.Controls.DarkGroupBox();
            this.VPLoadUrlButton = new StudioButton();
            this.VPUrlTextBox = new DarkUI.Controls.DarkTextBox();
            this.vpUrlLabel = new System.Windows.Forms.Label();
            this.vpGroupSearch = new DarkUI.Controls.DarkGroupBox();
            this.VPLoadSelectedButton = new StudioButton();
            this.VPResultsListBox = new System.Windows.Forms.ListBox();
            this.VPSearchButton = new StudioButton();
            this.VPSearchTextBox = new DarkUI.Controls.DarkTextBox();
            this.vpSearchLabel = new System.Windows.Forms.Label();
            this.AuthorSiteButton = new StudioButton();
            this.SpeedMultiplierLabel = new System.Windows.Forms.Label();
            this.SpeedMultiplierBox = new DarkUI.Controls.DarkNumericUpDown();
            this.vpGroupPaste = new DarkUI.Controls.DarkGroupBox();
            this.VPPasteTextBox = new DarkUI.Controls.DarkTextBox();
            this.pasteDifficultyLabel = new System.Windows.Forms.Label();
            this.VPPasteDifficultyBox = new StudioComboBox();
            this.VPPasteLoadButton = new StudioButton();
            this.GenreTabPage = new System.Windows.Forms.TabPage();
            this.NotesTabPage = new System.Windows.Forms.TabPage();
            this.notesTitleLabel = new System.Windows.Forms.Label();
            this.site1NameLabel = new System.Windows.Forms.Label();
            this.site1DescLabel = new System.Windows.Forms.Label();
            this.OpenVpSiteButton = new StudioButton();
            this.site2NameLabel = new System.Windows.Forms.Label();
            this.site2DescLabel = new System.Windows.Forms.Label();
            this.OpenForumSiteButton = new StudioButton();
            this.site3NameLabel = new System.Windows.Forms.Label();
            this.site3DescLabel = new System.Windows.Forms.Label();
            this.OpenTrelloSiteButton = new StudioButton();
            this.MidiFilesTabPage = new System.Windows.Forms.TabPage();
            this.midiFilesTitleLabel = new System.Windows.Forms.Label();
            this.midiSite1NameLabel = new System.Windows.Forms.Label();
            this.midiSite1DescLabel = new System.Windows.Forms.Label();
            this.OpenMidiFindSiteButton = new StudioButton();
            this.midiSite2NameLabel = new System.Windows.Forms.Label();
            this.midiSite2DescLabel = new System.Windows.Forms.Label();
            this.OpenBitMidiSiteButton = new StudioButton();
            this.midiSite3NameLabel = new System.Windows.Forms.Label();
            this.midiSite3DescLabel = new System.Windows.Forms.Label();
            this.OpenOnlineSequencerSiteButton = new StudioButton();
            this.PianoOnlineTabPage = new System.Windows.Forms.TabPage();
            this.pianoOnlineTitleLabel = new System.Windows.Forms.Label();
            this.PianoOnlineNoteTextBox = new NotationEditor();
            this.PianoOnlineStartButton = new StudioButton();
            this.PianoOnlineStopButton = new StudioButton();
            this.pianoOnlineHotkeyLabel = new System.Windows.Forms.Label();
            this.PianoKeyboardPreview = new Tower_Unite_Instrument_Autoplayer.GUI.PianoKeyboardControl();
            this.pianoModeLabel = new System.Windows.Forms.Label();
            this.pianoNotationLegendLabel = new System.Windows.Forms.Label();
            this.genreSelectGroup = new DarkUI.Controls.DarkGroupBox();
            this.genreLabel = new System.Windows.Forms.Label();
            this.GenreComboBox = new StudioComboBox();
            this.LoadGenreButton = new StudioButton();
            this.genreArtistGroup = new DarkUI.Controls.DarkGroupBox();
            this.ArtistListBox = new System.Windows.Forms.ListBox();
            this.genreSongGroup = new DarkUI.Controls.DarkGroupBox();
            this.GenreSongListBox = new System.Windows.Forms.ListBox();
            this.GenreAppendCheckBox = new DarkUI.Controls.DarkCheckBox();
            this.LoadGenreSongButton = new StudioButton();
            this.GenreStatusLabel = new System.Windows.Forms.Label();
            this.SongCoverPictureBox = new System.Windows.Forms.PictureBox();
            this.SongMetaLabel = new System.Windows.Forms.Label();
            this.PlaySelectionButton = new StudioButton();
            this.SaveToPlaylistButton = new StudioButton();
            this.PlayPlaylistButton = new StudioButton();
            this.PlaylistStatusLabel = new StudioStatusLabel3176();
            this.PlaylistSongsLabel = new System.Windows.Forms.Label();
            this.PlaylistSongsListBox = new System.Windows.Forms.ListBox();
            this.tabControl1.SuspendLayout();
            this.MainTabPage.SuspendLayout();
            this.groupBox1.SuspendLayout();
            this.SettingsTabPage.SuspendLayout();
            this.groupBox5.SuspendLayout();
            ((System.ComponentModel.ISupportInitialize)(this.FastDelayBox)).BeginInit();
            ((System.ComponentModel.ISupportInitialize)(this.NormalDelayBox)).BeginInit();
            this.groupBox4.SuspendLayout();
            this.CustomizeTabButton.SuspendLayout();
            this.groupBox3.SuspendLayout();
            this.groupBox2.SuspendLayout();
            ((System.ComponentModel.ISupportInitialize)(this.CustomDelayTimeBox)).BeginInit();
            this.VirtualPianoTabPage.SuspendLayout();
            this.vpGroupUrl.SuspendLayout();
            this.vpGroupPaste.SuspendLayout();
            ((System.ComponentModel.ISupportInitialize)(this.SpeedMultiplierBox)).BeginInit();
            ((System.ComponentModel.ISupportInitialize)(this.SingleKeyHoldBox)).BeginInit();
            ((System.ComponentModel.ISupportInitialize)(this.ChordDelayBox)).BeginInit();
            ((System.ComponentModel.ISupportInitialize)(this.MaxNotesBox)).BeginInit();
            ((System.ComponentModel.ISupportInitialize)(this.BurstGapBox)).BeginInit();
            ((System.ComponentModel.ISupportInitialize)(this.MidiOctaveOffsetBox)).BeginInit();
            this.GenreTabPage.SuspendLayout();
            ((System.ComponentModel.ISupportInitialize)(this.SongCoverPictureBox)).BeginInit();
            ((System.ComponentModel.ISupportInitialize)(this.MainSongCoverPictureBox)).BeginInit();
            this.genreSelectGroup.SuspendLayout();
            this.genreArtistGroup.SuspendLayout();
            this.genreSongGroup.SuspendLayout();
            this.vpGroupSearch.SuspendLayout();
            this.SuspendLayout();
            // 
            // tabControl1
            // 
            this.tabControl1.Controls.Add(this.MainTabPage);
            this.tabControl1.Controls.Add(this.SettingsTabPage);
            this.tabControl1.Controls.Add(this.CustomizeTabButton);
            this.tabControl1.Controls.Add(this.VirtualPianoTabPage);
            this.tabControl1.Controls.Add(this.GenreTabPage);
            this.tabControl1.Controls.Add(this.NotesTabPage);
            this.tabControl1.Controls.Add(this.MidiFilesTabPage);
            this.tabControl1.Controls.Add(this.PianoOnlineTabPage);
            this.tabControl1.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Bottom | System.Windows.Forms.AnchorStyles.Left | System.Windows.Forms.AnchorStyles.Right;
            this.tabControl1.Location = new System.Drawing.Point(0, 0);
            this.tabControl1.Name = "tabControl1";
            this.tabControl1.SelectedIndex = 0;
            this.tabControl1.Size = new System.Drawing.Size(700, 620);
            this.tabControl1.TabIndex = 0;
            // 
            // MainTabPage
            // 
            this.MainTabPage.Controls.Add(this.groupBox1);
            this.MainTabPage.Controls.Add(this.MainSongCoverPictureBox);
            this.MainTabPage.Controls.Add(this.MainSongMetaLabel);
            this.MainTabPage.Location = new System.Drawing.Point(4, 22);
            this.MainTabPage.Name = "MainTabPage";
            this.MainTabPage.Padding = new System.Windows.Forms.Padding(3);
            this.MainTabPage.Size = new System.Drawing.Size(700, 620);
            this.MainTabPage.TabIndex = 0;
            this.MainTabPage.Text = "Главная";
            this.MainTabPage.UseVisualStyleBackColor = true;
            // 
            // groupBox1
            // 
            this.groupBox1.Controls.Add(this.ErrorLabel);
            this.groupBox1.Controls.Add(this.LoopCheckBox);
            this.groupBox1.Controls.Add(this.ClearNotesButton);
            this.groupBox1.Controls.Add(this.VersionLabel);
            this.groupBox1.Controls.Add(this.SaveButton);
            this.groupBox1.Controls.Add(this.LoadButton);
            this.groupBox1.Controls.Add(this.StopButton);
            this.groupBox1.Controls.Add(this.PlayButton);
            this.groupBox1.Controls.Add(this.PlaylistSongsListBox);
            this.groupBox1.Controls.Add(this.PlaylistSongsLabel);
            this.groupBox1.Controls.Add(this.PlaylistStatusLabel);
            this.groupBox1.Controls.Add(this.PlayPlaylistButton);
            this.groupBox1.Controls.Add(this.SaveToPlaylistButton);
            this.groupBox1.Controls.Add(this.PlaySelectionButton);
            this.groupBox1.Controls.Add(this.NoteTextBox);
            this.groupBox1.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Bottom | System.Windows.Forms.AnchorStyles.Left | System.Windows.Forms.AnchorStyles.Right;
            this.groupBox1.Location = new System.Drawing.Point(0, 0);
            this.groupBox1.Name = "groupBox1";
            this.groupBox1.Size = new System.Drawing.Size(635, 374);
            this.groupBox1.TabIndex = 1;
            this.groupBox1.TabStop = false;
            this.groupBox1.Text = "Ноты";
            // 
            // ErrorLabel
            // 
            this.ErrorLabel.AutoSize = true;
            this.ErrorLabel.Anchor = System.Windows.Forms.AnchorStyles.Bottom | System.Windows.Forms.AnchorStyles.Left;
            this.ErrorLabel.ForeColor = System.Drawing.Color.Red;
            this.ErrorLabel.Location = new System.Drawing.Point(3, 350);
            this.ErrorLabel.Name = "ErrorLabel";
            this.ErrorLabel.Size = new System.Drawing.Size(163, 13);
            this.ErrorLabel.TabIndex = 8;
            this.ErrorLabel.Text = "ОШИБКА: Что-то пошло не так!";
            // 
            // LoopCheckBox
            // 
            this.LoopCheckBox.Location = new System.Drawing.Point(550, 270);
            this.LoopCheckBox.Name = "LoopCheckBox";
            this.LoopCheckBox.Size = new System.Drawing.Size(75, 17);
            this.LoopCheckBox.TabIndex = 7;
            this.LoopCheckBox.Text = "Повтор";
            this.LoopCheckBox.UseVisualStyleBackColor = true;
            this.LoopCheckBox.CheckedChanged += new System.EventHandler(this.LoopCheckBox_CheckedChanged);
            // 
            // ClearNotesButton
            // 
            this.ClearNotesButton.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Right;
            this.ClearNotesButton.Location = new System.Drawing.Point(547, 19);
            this.ClearNotesButton.Name = "ClearNotesButton";
            this.ClearNotesButton.Size = new System.Drawing.Size(75, 23);
            this.ClearNotesButton.TabIndex = 6;
            this.ClearNotesButton.Text = "Очистить ноты";
            this.ClearNotesButton.UseVisualStyleBackColor = true;
            this.ClearNotesButton.Click += new System.EventHandler(this.ClearNotesButton_Click);
            // 
            // VersionLabel
            // 
            this.VersionLabel.AutoSize = true;
            this.VersionLabel.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Right;
            this.VersionLabel.Location = new System.Drawing.Point(547, 274);
            this.VersionLabel.Name = "VersionLabel";
            this.VersionLabel.Size = new System.Drawing.Size(69, 13);
            this.VersionLabel.TabIndex = 5;
            this.VersionLabel.Text = "Версия: x.x.x";
            // 
            // SaveButton
            // 
            this.SaveButton.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Right;
            this.SaveButton.Location = new System.Drawing.Point(547, 219);
            this.SaveButton.Name = "SaveButton";
            this.SaveButton.Size = new System.Drawing.Size(75, 51);
            this.SaveButton.TabIndex = 4;
            this.SaveButton.Text = "Сохранить в файл…";
            this.SaveButton.UseVisualStyleBackColor = true;
            this.SaveButton.Click += new System.EventHandler(this.SaveButton_Click);
            // 
            // LoadButton
            // 
            this.LoadButton.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Right;
            this.LoadButton.Location = new System.Drawing.Point(547, 162);
            this.LoadButton.Name = "LoadButton";
            this.LoadButton.Size = new System.Drawing.Size(75, 51);
            this.LoadButton.TabIndex = 3;
            this.LoadButton.Text = "Загрузить ноты";
            this.LoadButton.UseVisualStyleBackColor = true;
            this.LoadButton.Click += new System.EventHandler(this.LoadButton_Click);
            // 
            // StopButton
            // 
            this.StopButton.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Right;
            this.StopButton.Location = new System.Drawing.Point(547, 105);
            this.StopButton.Name = "StopButton";
            this.StopButton.Size = new System.Drawing.Size(75, 51);
            this.StopButton.TabIndex = 2;
            this.StopButton.Text = "Стоп (F3)";
            this.StopButton.UseVisualStyleBackColor = true;
            this.StopButton.Click += new System.EventHandler(this.StopButton_Click);
            // 
            // PlayButton
            // 
            this.PlayButton.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Right;
            this.PlayButton.Location = new System.Drawing.Point(547, 48);
            this.PlayButton.Name = "PlayButton";
            this.PlayButton.Size = new System.Drawing.Size(75, 51);
            this.PlayButton.TabIndex = 1;
            this.PlayButton.Text = "Играть (F2)";
            this.PlayButton.UseVisualStyleBackColor = true;
            this.PlayButton.Click += new System.EventHandler(this.PlayButton_Click);
            // 
            // NoteTextBox
            // 
            this.NoteTextBox.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Bottom | System.Windows.Forms.AnchorStyles.Left | System.Windows.Forms.AnchorStyles.Right;
            this.NoteTextBox.DetectUrls = false;
            this.NoteTextBox.Location = new System.Drawing.Point(0, 19);
            this.NoteTextBox.Name = "NoteTextBox";
            this.NoteTextBox.ScrollBars = System.Windows.Forms.RichTextBoxScrollBars.Vertical;
            this.NoteTextBox.Size = new System.Drawing.Size(541, 205);
            this.NoteTextBox.TabIndex = 0;
            this.NoteTextBox.Text = "Загрузите песню или введите ноты сюда..";
            this.NoteTextBox.TextChanged += new System.EventHandler(this.NoteTextBox_TextChanged);
            // 
            // PlaySelectionButton
            // 
            this.PlaySelectionButton.Location = new System.Drawing.Point(0, 228);
            this.PlaySelectionButton.Name = "PlaySelectionButton";
            this.PlaySelectionButton.Size = new System.Drawing.Size(170, 23);
            this.PlaySelectionButton.TabIndex = 8;
            this.PlaySelectionButton.Text = "Играть выделенное";
            this.PlaySelectionButton.UseVisualStyleBackColor = true;
            this.PlaySelectionButton.Click += new System.EventHandler(this.PlaySelectionButton_Click);
            // 
            // SaveToPlaylistButton
            // 
            this.SaveToPlaylistButton.Location = new System.Drawing.Point(176, 228);
            this.SaveToPlaylistButton.Name = "SaveToPlaylistButton";
            this.SaveToPlaylistButton.Size = new System.Drawing.Size(115, 23);
            this.SaveToPlaylistButton.TabIndex = 9;
            this.SaveToPlaylistButton.Text = "Сохранить в плейлист";
            this.SaveToPlaylistButton.UseVisualStyleBackColor = true;
            this.SaveToPlaylistButton.Click += new System.EventHandler(this.SaveToPlaylistButton_Click);
            // 
            // PlayPlaylistButton
            // 
            this.PlayPlaylistButton.Location = new System.Drawing.Point(297, 228);
            this.PlayPlaylistButton.Name = "PlayPlaylistButton";
            this.PlayPlaylistButton.Size = new System.Drawing.Size(150, 23);
            this.PlayPlaylistButton.TabIndex = 10;
            this.PlayPlaylistButton.Text = "Играть плейлист";
            this.PlayPlaylistButton.UseVisualStyleBackColor = true;
            this.PlayPlaylistButton.Click += new System.EventHandler(this.PlayPlaylistButton_Click);
            // 
            // PlaylistStatusLabel
            // 
            this.PlaylistStatusLabel.AutoSize = false;
            this.PlaylistStatusLabel.Location = new System.Drawing.Point(280, 254);
            this.PlaylistStatusLabel.Name = "PlaylistStatusLabel";
            this.PlaylistStatusLabel.Size = new System.Drawing.Size(261, 76);
            this.PlaylistStatusLabel.TabIndex = 11;
            this.PlaylistStatusLabel.Text = "Выделите часть нот и нажмите «Играть выделенное», чтобы проиграть только этот " +
                "отрезок. «В плейлист» сохраняет текущую песню (с её текущими задержками) в пле" +
                "йлист - обновляет тот же файл, если песня и была оттуда загружена, иначе добавл" +
                "яет новую запись; «Играть плейлист» проигрывает все сохранённые песни по очереди.";
            // 
            // PlaylistSongsLabel
            // 
            this.PlaylistSongsLabel.AutoSize = true;
            this.PlaylistSongsLabel.Location = new System.Drawing.Point(0, 254);
            this.PlaylistSongsLabel.Name = "PlaylistSongsLabel";
            this.PlaylistSongsLabel.Size = new System.Drawing.Size(216, 13);
            this.PlaylistSongsLabel.TabIndex = 12;
            this.PlaylistSongsLabel.Text = "Плейлист (двойной клик — загрузить песню):";
            // 
            // PlaylistSongsListBox
            // 
            this.PlaylistSongsListBox.FormattingEnabled = true;
            this.PlaylistSongsListBox.Location = new System.Drawing.Point(0, 270);
            this.PlaylistSongsListBox.Name = "PlaylistSongsListBox";
            this.PlaylistSongsListBox.Size = new System.Drawing.Size(270, 56);
            this.PlaylistSongsListBox.TabIndex = 13;
            this.PlaylistSongsListBox.DoubleClick += new System.EventHandler(this.PlaylistSongsListBox_DoubleClick);
            // 
            // MainSongCoverPictureBox
            // 
            this.MainSongCoverPictureBox.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Left;
            this.MainSongCoverPictureBox.BorderStyle = System.Windows.Forms.BorderStyle.FixedSingle;
            this.MainSongCoverPictureBox.Location = new System.Drawing.Point(8, 382);
            this.MainSongCoverPictureBox.Name = "MainSongCoverPictureBox";
            this.MainSongCoverPictureBox.Size = new System.Drawing.Size(120, 120);
            this.MainSongCoverPictureBox.SizeMode = System.Windows.Forms.PictureBoxSizeMode.Zoom;
            this.MainSongCoverPictureBox.TabStop = false;
            this.toolTip1.SetToolTip(this.MainSongCoverPictureBox, "Обложка сейчас загруженной песни (когда её удаётся найти) - обновляется " +
                "при любой загрузке: с «Поиска и загрузки песен», «Выбора песен» или из MIDI-файла.");
            // 
            // MainSongMetaLabel
            // 
            this.MainSongMetaLabel.Anchor = ((System.Windows.Forms.AnchorStyles)(((System.Windows.Forms.AnchorStyles.Top
                        | System.Windows.Forms.AnchorStyles.Left)
                        | System.Windows.Forms.AnchorStyles.Right)));
            this.MainSongMetaLabel.AutoSize = false;
            this.MainSongMetaLabel.Location = new System.Drawing.Point(136, 382);
            this.MainSongMetaLabel.Name = "MainSongMetaLabel";
            this.MainSongMetaLabel.Size = new System.Drawing.Size(556, 120);
            this.MainSongMetaLabel.Text = "";
            this.toolTip1.SetToolTip(this.MainSongMetaLabel, "Исполнитель, альбом и год сейчас загруженной песни, включая песни, " +
                "загруженные из MIDI-файла - название файла используется как черновой поиск.");
            // 
            // SettingsTabPage
            // 
            this.SettingsTabPage.Controls.Add(this.groupBox5);
            this.SettingsTabPage.Controls.Add(this.getSongBpmRegGroup);
            this.SettingsTabPage.Controls.Add(this.timingGroupBox);
            this.SettingsTabPage.Controls.Add(this.bpmLookupGroup);
            this.SettingsTabPage.Controls.Add(this.groupBox4);
            this.SettingsTabPage.Controls.Add(this.AuthorSiteButton);
            this.SettingsTabPage.Location = new System.Drawing.Point(4, 22);
            this.SettingsTabPage.Name = "SettingsTabPage";
            this.SettingsTabPage.Padding = new System.Windows.Forms.Padding(3);
            this.SettingsTabPage.AutoScroll = true;
            this.SettingsTabPage.Size = new System.Drawing.Size(700, 620);
            this.SettingsTabPage.TabIndex = 1;
            this.SettingsTabPage.Text = "Настройки";
            this.SettingsTabPage.UseVisualStyleBackColor = true;
            // 
            // groupBox5
            // 
            this.groupBox5.Controls.Add(this.getSongBpmLabel);
            this.groupBox5.Controls.Add(this.GetSongBpmApiKeyBox);
            this.groupBox5.Controls.Add(this.CheckApiKeyButton);
            this.groupBox5.Controls.Add(this.ApiKeyStatusLabel);
            this.groupBox5.Controls.Add(this.label3);
            this.groupBox5.Controls.Add(this.label4);
            this.groupBox5.Controls.Add(this.label5);
            this.groupBox5.Controls.Add(this.FastDelayBox);
            this.groupBox5.Controls.Add(this.label6);
            this.groupBox5.Controls.Add(this.NormalDelayBox);
            this.groupBox5.Controls.Add(this.LowerTempoButton);
            this.groupBox5.Controls.Add(this.RaiseTempoButton);
            this.groupBox5.Controls.Add(this.ApplyTempoToCustomizationCheckBox);
            this.groupBox5.Location = new System.Drawing.Point(0, 108);
            this.groupBox5.Name = "groupBox5";
            this.groupBox5.Size = new System.Drawing.Size(560, 140);
            this.groupBox5.TabIndex = 1;
            this.groupBox5.TabStop = false;
            this.groupBox5.Text = "Задержки по умолчанию";
            this.toolTip1.SetToolTip(this.groupBox5, "Базовый темп воспроизведения - применяется, когда не подобран " +
                "автоматически при импорте или через «Подбор темпа» ниже.");
            // 
            // LowerTempoButton
            // 
            this.LowerTempoButton.Location = new System.Drawing.Point(6, 110);
            this.LowerTempoButton.Name = "LowerTempoButton";
            this.LowerTempoButton.Size = new System.Drawing.Size(140, 23);
            this.LowerTempoButton.TabIndex = 22;
            this.LowerTempoButton.Text = "Темп ниже (медленнее)";
            this.LowerTempoButton.UseVisualStyleBackColor = true;
            this.LowerTempoButton.Click += new System.EventHandler(this.LowerTempoButton_Click);
            this.toolTip1.SetToolTip(this.LowerTempoButton, "Увеличивает «Обычную» и «Быструю» задержку на 10% - клавиши держатся " +
                "дольше друг от друга, песня звучит медленнее.");
            // 
            // RaiseTempoButton
            // 
            this.RaiseTempoButton.Location = new System.Drawing.Point(152, 110);
            this.RaiseTempoButton.Name = "RaiseTempoButton";
            this.RaiseTempoButton.Size = new System.Drawing.Size(140, 23);
            this.RaiseTempoButton.TabIndex = 23;
            this.RaiseTempoButton.Text = "Темп выше (быстрее)";
            this.RaiseTempoButton.UseVisualStyleBackColor = true;
            this.RaiseTempoButton.Click += new System.EventHandler(this.RaiseTempoButton_Click);
            this.toolTip1.SetToolTip(this.RaiseTempoButton, "Уменьшает «Обычную» и «Быструю» задержку на ~10% - песня звучит быстрее.");
            // 
            // ApplyTempoToCustomizationCheckBox
            // 
            this.ApplyTempoToCustomizationCheckBox.AutoSize = false;
            this.ApplyTempoToCustomizationCheckBox.Location = new System.Drawing.Point(298, 108);
            this.ApplyTempoToCustomizationCheckBox.Name = "ApplyTempoToCustomizationCheckBox";
            this.ApplyTempoToCustomizationCheckBox.Size = new System.Drawing.Size(176, 30);
            this.ApplyTempoToCustomizationCheckBox.TabIndex = 24;
            this.ApplyTempoToCustomizationCheckBox.Text = "Применять к кастомизации";
            this.ApplyTempoToCustomizationCheckBox.UseVisualStyleBackColor = true;
            this.toolTip1.SetToolTip(this.ApplyTempoToCustomizationCheckBox, "Если включено, «Темп ниже»/«Темп выше» так же пропорционально " +
                "пересчитывают паузы ';' ':' ',' на вкладке «Кастомные задержки» (если они там заданы), а не только «Обычную»/«Быструю» задержку здесь.");
            // 
            // getSongBpmRegGroup
            // 
            this.getSongBpmRegGroup.Controls.Add(this.OpenGetSongBpmSiteButton);
            this.getSongBpmRegGroup.Controls.Add(this.websiteUrlHintLabel);
            this.getSongBpmRegGroup.Controls.Add(this.WebsiteUrlBox);
            this.getSongBpmRegGroup.Controls.Add(this.CopyWebsiteUrlButton);
            this.getSongBpmRegGroup.Controls.Add(this.backlinkUrlHintLabel);
            this.getSongBpmRegGroup.Controls.Add(this.BacklinkUrlBox);
            this.getSongBpmRegGroup.Controls.Add(this.CopyBacklinkUrlButton);
            this.getSongBpmRegGroup.Location = new System.Drawing.Point(0, 254);
            this.getSongBpmRegGroup.Name = "getSongBpmRegGroup";
            this.getSongBpmRegGroup.Size = new System.Drawing.Size(560, 130);
            this.getSongBpmRegGroup.TabStop = false;
            this.getSongBpmRegGroup.Text = "Получение ключа GetSongBPM.com для других пользователей";
            this.toolTip1.SetToolTip(this.getSongBpmRegGroup, "Ключ GetSongBPM.com у каждого пользователя свой - при регистрации " +
                "на сайте эти два поля нужно скопировать в форму регистрации.");
            // 
            // OpenGetSongBpmSiteButton
            // 
            this.OpenGetSongBpmSiteButton.Location = new System.Drawing.Point(6, 19);
            this.OpenGetSongBpmSiteButton.Name = "OpenGetSongBpmSiteButton";
            this.OpenGetSongBpmSiteButton.Size = new System.Drawing.Size(220, 23);
            this.OpenGetSongBpmSiteButton.Text = "Открыть страницу регистрации";
            this.OpenGetSongBpmSiteButton.UseVisualStyleBackColor = true;
            this.OpenGetSongBpmSiteButton.Click += new System.EventHandler(this.OpenGetSongBpmSiteButton_Click);
            // 
            // websiteUrlHintLabel
            // 
            this.websiteUrlHintLabel.AutoSize = true;
            this.websiteUrlHintLabel.Location = new System.Drawing.Point(6, 52);
            this.websiteUrlHintLabel.Name = "websiteUrlHintLabel";
            this.websiteUrlHintLabel.Size = new System.Drawing.Size(180, 13);
            this.websiteUrlHintLabel.Text = "Website URL or App ID/Package:";
            // 
            // WebsiteUrlBox
            // 
            this.WebsiteUrlBox.Location = new System.Drawing.Point(6, 68);
            this.WebsiteUrlBox.Name = "WebsiteUrlBox";
            this.WebsiteUrlBox.ReadOnly = true;
            this.WebsiteUrlBox.Size = new System.Drawing.Size(440, 20);
            this.WebsiteUrlBox.Text = "https://github.com/joker1228550/Pianino-Autoplay/tree/main/src";
            // 
            // CopyWebsiteUrlButton
            // 
            this.CopyWebsiteUrlButton.Location = new System.Drawing.Point(452, 66);
            this.CopyWebsiteUrlButton.Name = "CopyWebsiteUrlButton";
            this.CopyWebsiteUrlButton.Size = new System.Drawing.Size(100, 23);
            this.CopyWebsiteUrlButton.Text = "Копировать";
            this.CopyWebsiteUrlButton.UseVisualStyleBackColor = true;
            this.CopyWebsiteUrlButton.Click += new System.EventHandler(this.CopyWebsiteUrlButton_Click);
            // 
            // backlinkUrlHintLabel
            // 
            this.backlinkUrlHintLabel.AutoSize = true;
            this.backlinkUrlHintLabel.Location = new System.Drawing.Point(6, 94);
            this.backlinkUrlHintLabel.Name = "backlinkUrlHintLabel";
            this.backlinkUrlHintLabel.Size = new System.Drawing.Size(90, 13);
            this.backlinkUrlHintLabel.Text = "Backlink URL:";
            // 
            // BacklinkUrlBox
            // 
            this.BacklinkUrlBox.Location = new System.Drawing.Point(6, 110);
            this.BacklinkUrlBox.Name = "BacklinkUrlBox";
            this.BacklinkUrlBox.ReadOnly = true;
            this.BacklinkUrlBox.Size = new System.Drawing.Size(440, 20);
            this.BacklinkUrlBox.Text = "https://github.com/joker1228550/Pianino-Autoplay/blob/main/src/README.md";
            // 
            // CopyBacklinkUrlButton
            // 
            this.CopyBacklinkUrlButton.Location = new System.Drawing.Point(452, 108);
            this.CopyBacklinkUrlButton.Name = "CopyBacklinkUrlButton";
            this.CopyBacklinkUrlButton.Size = new System.Drawing.Size(100, 23);
            this.CopyBacklinkUrlButton.Text = "Копировать";
            this.CopyBacklinkUrlButton.UseVisualStyleBackColor = true;
            this.CopyBacklinkUrlButton.Click += new System.EventHandler(this.CopyBacklinkUrlButton_Click);
            // 
            // timingGroupBox
            // 
            this.timingGroupBox.Controls.Add(this.singleKeyHoldLabel);
            this.timingGroupBox.Controls.Add(this.SingleKeyHoldBox);
            this.timingGroupBox.Controls.Add(this.chordDelayLabel);
            this.timingGroupBox.Controls.Add(this.ChordDelayBox);
            this.timingGroupBox.Controls.Add(this.maxNotesLabel);
            this.timingGroupBox.Controls.Add(this.MaxNotesBox);
            this.timingGroupBox.Controls.Add(this.burstGapLabel);
            this.timingGroupBox.Controls.Add(this.BurstGapBox);
            this.timingGroupBox.Location = new System.Drawing.Point(0, 390);
            this.timingGroupBox.Name = "timingGroupBox";
            this.timingGroupBox.Size = new System.Drawing.Size(560, 90);
            this.timingGroupBox.TabStop = false;
            this.timingGroupBox.Text = "Тайминги нажатия клавиш";
            this.toolTip1.SetToolTip(this.timingGroupBox, "Как именно физически нажимаются клавиши - для одиночных нот и " +
                "для аккордов (в т.ч. крупных, разбитых на несколько групп). Наведите на каждое поле отдельно для примера.");
            // 
            // singleKeyHoldLabel
            // 
            this.singleKeyHoldLabel.AutoSize = true;
            this.singleKeyHoldLabel.Location = new System.Drawing.Point(6, 24);
            this.singleKeyHoldLabel.Name = "singleKeyHoldLabel";
            this.singleKeyHoldLabel.Size = new System.Drawing.Size(180, 13);
            this.singleKeyHoldLabel.Text = "Удержание одной клавиши (мс):";
            this.toolTip1.SetToolTip(this.singleKeyHoldLabel, "Сколько мс держится нажатой ОДНА клавиша при одиночной ноте (не аккорд).\n" +
                "Пример: A →(держим 25мс)→ отпущена");
            // 
            // SingleKeyHoldBox
            // 
            this.SingleKeyHoldBox.Location = new System.Drawing.Point(190, 21);
            this.SingleKeyHoldBox.Maximum = new decimal(new int[] { 500, 0, 0, 0 });
            this.SingleKeyHoldBox.Minimum = new decimal(new int[] { 1, 0, 0, 0 });
            this.SingleKeyHoldBox.Name = "SingleKeyHoldBox";
            this.SingleKeyHoldBox.Size = new System.Drawing.Size(60, 20);
            this.SingleKeyHoldBox.Value = new decimal(new int[] { 25, 0, 0, 0 });
            this.SingleKeyHoldBox.ValueChanged += new System.EventHandler(this.SingleKeyHoldBox_ValueChanged);
            this.toolTip1.SetToolTip(this.SingleKeyHoldBox, "Сколько мс держится нажатой ОДНА клавиша при одиночной ноте (не аккорд).\n" +
                "Пример: A →(держим 25мс)→ отпущена");
            // 
            // chordDelayLabel
            // 
            this.chordDelayLabel.AutoSize = true;
            this.chordDelayLabel.Location = new System.Drawing.Point(290, 24);
            this.chordDelayLabel.Name = "chordDelayLabel";
            this.chordDelayLabel.Size = new System.Drawing.Size(160, 13);
            this.chordDelayLabel.Text = "Задержка внутри аккорда (мс):";
            this.toolTip1.SetToolTip(this.chordDelayLabel, "Пауза между этапами внутри ОДНОЙ группы аккорда (нижние клавиши → Shift → " +
                "верхние → отпускание) и время удержания перед отпуском.\nПример: [C+E+G] →(держим 8мс)→ отпущены");
            // 
            // ChordDelayBox
            // 
            this.ChordDelayBox.Location = new System.Drawing.Point(460, 21);
            this.ChordDelayBox.Maximum = new decimal(new int[] { 200, 0, 0, 0 });
            this.ChordDelayBox.Minimum = new decimal(new int[] { 1, 0, 0, 0 });
            this.ChordDelayBox.Name = "ChordDelayBox";
            this.ChordDelayBox.Size = new System.Drawing.Size(60, 20);
            this.ChordDelayBox.Value = new decimal(new int[] { 8, 0, 0, 0 });
            this.ChordDelayBox.ValueChanged += new System.EventHandler(this.ChordDelayBox_ValueChanged);
            this.toolTip1.SetToolTip(this.ChordDelayBox, "Пауза между этапами внутри ОДНОЙ группы аккорда (нижние клавиши → Shift → " +
                "верхние → отпускание) и время удержания перед отпуском.\nПример: [C+E+G] →(держим 8мс)→ отпущены");
            // 
            // maxNotesLabel
            // 
            this.maxNotesLabel.AutoSize = true;
            this.maxNotesLabel.Location = new System.Drawing.Point(6, 54);
            this.maxNotesLabel.Name = "maxNotesLabel";
            this.maxNotesLabel.Size = new System.Drawing.Size(180, 13);
            this.maxNotesLabel.Text = "Макс. клавиш в одном аккорде:";
            this.toolTip1.SetToolTip(this.maxNotesLabel, "Сколько клавиш нажимается вместе, одной группой. Более крупный аккорд " +
                "делится на несколько таких групп подряд.\nПример при 5: аккорд из 7 нот → [A B C D E] + [F G]");
            // 
            // MaxNotesBox
            // 
            this.MaxNotesBox.Location = new System.Drawing.Point(190, 51);
            this.MaxNotesBox.Maximum = new decimal(new int[] { 128, 0, 0, 0 });
            this.MaxNotesBox.Minimum = new decimal(new int[] { 1, 0, 0, 0 });
            this.MaxNotesBox.Name = "MaxNotesBox";
            this.MaxNotesBox.Size = new System.Drawing.Size(60, 20);
            this.MaxNotesBox.Value = new decimal(new int[] { 5, 0, 0, 0 });
            this.MaxNotesBox.ValueChanged += new System.EventHandler(this.MaxNotesBox_ValueChanged);
            this.toolTip1.SetToolTip(this.MaxNotesBox, "Сколько клавиш нажимается вместе, одной группой. Более крупный аккорд " +
                "делится на несколько таких групп подряд.\nПример при 5: аккорд из 7 нот → [A B C D E] + [F G]");
            // 
            // burstGapLabel
            // 
            this.burstGapLabel.AutoSize = true;
            this.burstGapLabel.Location = new System.Drawing.Point(290, 54);
            this.burstGapLabel.Name = "burstGapLabel";
            this.burstGapLabel.Size = new System.Drawing.Size(190, 13);
            this.burstGapLabel.Text = "Задержка между группами (мс):";
            this.toolTip1.SetToolTip(this.burstGapLabel, "Пауза между группами - нужна, только если аккорд из-за «Макс. клавиш» " +
                "пришлось разбить на несколько.\nПример: [A B C D E] →(15мс)→ [F G]");
            // 
            // BurstGapBox
            // 
            this.BurstGapBox.Location = new System.Drawing.Point(490, 51);
            this.BurstGapBox.Maximum = new decimal(new int[] { 200, 0, 0, 0 });
            this.BurstGapBox.Minimum = new decimal(new int[] { 0, 0, 0, 0 });
            this.BurstGapBox.Name = "BurstGapBox";
            this.BurstGapBox.Size = new System.Drawing.Size(60, 20);
            this.BurstGapBox.Value = new decimal(new int[] { 15, 0, 0, 0 });
            this.BurstGapBox.ValueChanged += new System.EventHandler(this.BurstGapBox_ValueChanged);
            this.toolTip1.SetToolTip(this.BurstGapBox, "Пауза между группами - нужна, только если аккорд из-за «Макс. клавиш» " +
                "пришлось разбить на несколько.\nПример: [A B C D E] →(15мс)→ [F G]");
            // 
            // ApiKeyStatusLabel
            // 
            this.ApiKeyStatusLabel.AutoSize = true;
            this.ApiKeyStatusLabel.Location = new System.Drawing.Point(398, 25);
            this.ApiKeyStatusLabel.Name = "ApiKeyStatusLabel";
            this.ApiKeyStatusLabel.Size = new System.Drawing.Size(0, 13);
            // 
            // CheckApiKeyButton
            // 
            this.CheckApiKeyButton.Location = new System.Drawing.Point(398, 40);
            this.CheckApiKeyButton.Name = "CheckApiKeyButton";
            this.CheckApiKeyButton.Size = new System.Drawing.Size(75, 23);
            this.CheckApiKeyButton.Text = "Проверить";
            this.CheckApiKeyButton.UseVisualStyleBackColor = true;
            this.toolTip1.SetToolTip(this.CheckApiKeyButton, "Проверяет ключ тестовым запросом (Bohemian Rhapsody, Queen) - " +
                "только проверка самого ключа, а не подбор темпа для конкретной песни (для этого - группа ниже).");
            this.CheckApiKeyButton.Click += new System.EventHandler(this.CheckApiKeyButton_Click);
            // 
            // getSongBpmLabel
            // 
            this.getSongBpmLabel.AutoSize = true;
            this.getSongBpmLabel.Location = new System.Drawing.Point(6, 25);
            this.getSongBpmLabel.Name = "getSongBpmLabel";
            this.getSongBpmLabel.Size = new System.Drawing.Size(150, 13);
            this.getSongBpmLabel.TabIndex = 20;
            this.getSongBpmLabel.Text = "API-ключ GetSongBPM.com:";
            // 
            // GetSongBpmApiKeyBox
            // 
            this.GetSongBpmApiKeyBox.Location = new System.Drawing.Point(162, 22);
            this.GetSongBpmApiKeyBox.Name = "GetSongBpmApiKeyBox";
            this.GetSongBpmApiKeyBox.Size = new System.Drawing.Size(230, 20);
            this.GetSongBpmApiKeyBox.TabIndex = 21;
            this.GetSongBpmApiKeyBox.TextChanged += new System.EventHandler(this.GetSongBpmApiKeyBox_TextChanged);
            this.toolTip1.SetToolTip(this.GetSongBpmApiKeyBox, "Личный ключ с getsongbpm.com - нужен для автоподбора темпа по реальному " +
                "BPM песни при импорте и на вкладке «Поиск и загрузка песен» → «Подбор темпа по названию».");
            // 
            // label3
            // 
            this.label3.AutoSize = true;
            this.label3.Location = new System.Drawing.Point(325, 56);
            this.label3.Name = "label3";
            this.label3.Size = new System.Drawing.Size(64, 13);
            this.label3.TabIndex = 13;
            this.label3.Text = "Миллисекунд";
            // 
            // label4
            // 
            this.label4.AutoSize = true;
            this.label4.Location = new System.Drawing.Point(325, 84);
            this.label4.Name = "label4";
            this.label4.Size = new System.Drawing.Size(64, 13);
            this.label4.TabIndex = 14;
            this.label4.Text = "Миллисекунд";
            // 
            // label5
            // 
            this.label5.AutoSize = true;
            this.label5.Location = new System.Drawing.Point(6, 84);
            this.label5.Name = "label5";
            this.label5.Size = new System.Drawing.Size(104, 13);
            this.label5.TabIndex = 12;
            this.label5.Text = "Задержка на быстрой скорости:";
            // 
            // FastDelayBox
            // 
            this.FastDelayBox.Location = new System.Drawing.Point(270, 82);
            this.FastDelayBox.Maximum = new decimal(new int[] {
            100000,
            0,
            0,
            0});
            this.FastDelayBox.Minimum = new decimal(new int[] {
            1,
            0,
            0,
            0});
            this.FastDelayBox.Name = "FastDelayBox";
            this.FastDelayBox.Size = new System.Drawing.Size(49, 20);
            this.FastDelayBox.TabIndex = 16;
            this.FastDelayBox.Value = new decimal(new int[] {
            100,
            0,
            0,
            0});
            this.FastDelayBox.ValueChanged += new System.EventHandler(this.FastDelayBox_ValueChanged);
            this.toolTip1.SetToolTip(this.FastDelayBox, "Пауза (мс) между нотами, когда включена быстрая скорость (символы { }" +
                " в нотации переключают её). Обычно меньше «Обычной скорости».");
            // 
            // label6
            // 
            this.label6.AutoSize = true;
            this.label6.Location = new System.Drawing.Point(6, 58);
            this.label6.Name = "label6";
            this.label6.Size = new System.Drawing.Size(118, 13);
            this.label6.TabIndex = 11;
            this.label6.Text = "Задержка на обычной скорости:";
            // 
            // NormalDelayBox
            // 
            this.NormalDelayBox.Location = new System.Drawing.Point(270, 56);
            this.NormalDelayBox.Maximum = new decimal(new int[] {
            100000,
            0,
            0,
            0});
            this.NormalDelayBox.Minimum = new decimal(new int[] {
            1,
            0,
            0,
            0});
            this.NormalDelayBox.Name = "NormalDelayBox";
            this.NormalDelayBox.Size = new System.Drawing.Size(49, 20);
            this.NormalDelayBox.TabIndex = 15;
            this.NormalDelayBox.Value = new decimal(new int[] {
            200,
            0,
            0,
            0});
            this.NormalDelayBox.ValueChanged += new System.EventHandler(this.NormalDelayBox_ValueChanged);
            this.toolTip1.SetToolTip(this.NormalDelayBox, "Пауза (мс) между нотами на обычной скорости - основной темп " +
                "воспроизведения песни.");
            // 
            // groupBox4
            // 
            this.groupBox4.Controls.Add(this.StopKeyTextBox);
            this.groupBox4.Controls.Add(this.StartKeyTextBox);
            this.groupBox4.Controls.Add(this.StopKeyLabel);
            this.groupBox4.Controls.Add(this.StartKeyLabel);
            this.groupBox4.Location = new System.Drawing.Point(0, 0);
            this.groupBox4.Name = "groupBox4";
            this.groupBox4.Size = new System.Drawing.Size(187, 102);
            this.groupBox4.TabIndex = 0;
            this.groupBox4.TabStop = false;
            this.groupBox4.Text = "Горячие клавиши";
            this.toolTip1.SetToolTip(this.groupBox4, "Клавиши для запуска и остановки воспроизведения - работают из " +
                "любого места программы, не только с вкладки «Главная».");
            // 
            // StopKeyTextBox
            // 
            this.StopKeyTextBox.Location = new System.Drawing.Point(41, 58);
            this.StopKeyTextBox.Name = "StopKeyTextBox";
            this.StopKeyTextBox.Size = new System.Drawing.Size(100, 20);
            this.StopKeyTextBox.TabIndex = 7;
            this.StopKeyTextBox.Text = "F3";
            this.StopKeyTextBox.TextChanged += new System.EventHandler(this.StopKeyTextBox_TextChanged);
            this.toolTip1.SetToolTip(this.StopKeyTextBox, "Клавиша остановки воспроизведения - впишите название клавиши, " +
                "например F3, Escape, Space, A.");
            // 
            // StartKeyTextBox
            // 
            this.StartKeyTextBox.Location = new System.Drawing.Point(41, 32);
            this.StartKeyTextBox.Name = "StartKeyTextBox";
            this.StartKeyTextBox.Size = new System.Drawing.Size(100, 20);
            this.StartKeyTextBox.TabIndex = 6;
            this.StartKeyTextBox.Text = "F2";
            this.StartKeyTextBox.TextChanged += new System.EventHandler(this.StartKeyTextBox_TextChanged);
            this.toolTip1.SetToolTip(this.StartKeyTextBox, "Клавиша запуска воспроизведения - впишите название клавиши, " +
                "например F2, Enter, D1.");
            // 
            // StopKeyLabel
            // 
            this.StopKeyLabel.AutoSize = true;
            this.StopKeyLabel.Location = new System.Drawing.Point(6, 61);
            this.StopKeyLabel.Name = "StopKeyLabel";
            this.StopKeyLabel.Size = new System.Drawing.Size(29, 13);
            this.StopKeyLabel.TabIndex = 5;
            this.StopKeyLabel.Text = "Стоп";
            // 
            // StartKeyLabel
            // 
            this.StartKeyLabel.AutoSize = true;
            this.StartKeyLabel.Location = new System.Drawing.Point(6, 35);
            this.StartKeyLabel.Name = "StartKeyLabel";
            this.StartKeyLabel.Size = new System.Drawing.Size(29, 13);
            this.StartKeyLabel.TabIndex = 4;
            this.StartKeyLabel.Text = "Старт";
            // 
            // AuthorSiteButton
            // 
            this.AuthorSiteButton.Location = new System.Drawing.Point(200, 10);
            this.AuthorSiteButton.Name = "AuthorSiteButton";
            this.AuthorSiteButton.Size = new System.Drawing.Size(230, 30);
            this.AuthorSiteButton.TabIndex = 2;
            this.AuthorSiteButton.Text = "Сайт автора, который доработал";
            this.AuthorSiteButton.UseVisualStyleBackColor = true;
            this.AuthorSiteButton.Click += new System.EventHandler(this.AuthorSiteButton_Click);
            // 
            // CustomizeTabButton
            // 
            this.CustomizeTabButton.Controls.Add(this.groupBox3);
            this.CustomizeTabButton.Controls.Add(this.groupBox2);
            this.CustomizeTabButton.Location = new System.Drawing.Point(4, 22);
            this.CustomizeTabButton.Name = "CustomizeTabButton";
            this.CustomizeTabButton.Size = new System.Drawing.Size(700, 620);
            this.CustomizeTabButton.TabIndex = 2;
            this.CustomizeTabButton.Text = "Кастомные задержки";
            this.CustomizeTabButton.UseVisualStyleBackColor = true;
            // 
            // groupBox3
            // 
            this.groupBox3.Controls.Add(this.CustomNoteNewCharacterBox);
            this.groupBox3.Controls.Add(this.RemoveAllNotesButton);
            this.groupBox3.Controls.Add(this.CustomNoteListBox);
            this.groupBox3.Controls.Add(this.RemoveNoteButton);
            this.groupBox3.Controls.Add(this.AddNoteButton);
            this.groupBox3.Controls.Add(this.label7);
            this.groupBox3.Controls.Add(this.CustomNoteCharacterBox);
            this.groupBox3.Controls.Add(this.label8);
            this.groupBox3.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Bottom | System.Windows.Forms.AnchorStyles.Right;
            this.groupBox3.Location = new System.Drawing.Point(342, 6);
            this.groupBox3.Name = "groupBox3";
            this.groupBox3.Size = new System.Drawing.Size(318, 374);
            this.groupBox3.TabIndex = 1;
            this.groupBox3.TabStop = false;
            this.groupBox3.Text = "Ноты";
            // 
            // CustomNoteNewCharacterBox
            // 
            this.CustomNoteNewCharacterBox.Location = new System.Drawing.Point(190, 20);
            this.CustomNoteNewCharacterBox.MaxLength = 1;
            this.CustomNoteNewCharacterBox.Name = "CustomNoteNewCharacterBox";
            this.CustomNoteNewCharacterBox.Size = new System.Drawing.Size(25, 20);
            this.CustomNoteNewCharacterBox.TabIndex = 15;
            this.CustomNoteNewCharacterBox.Text = "B";
            // 
            // RemoveAllNotesButton
            // 
            this.RemoveAllNotesButton.Location = new System.Drawing.Point(184, 61);
            this.RemoveAllNotesButton.Name = "RemoveAllNotesButton";
            this.RemoveAllNotesButton.Size = new System.Drawing.Size(90, 23);
            this.RemoveAllNotesButton.TabIndex = 14;
            this.RemoveAllNotesButton.Text = "Удалить все";
            this.RemoveAllNotesButton.UseVisualStyleBackColor = true;
            this.RemoveAllNotesButton.Click += new System.EventHandler(this.RemoveAllNotesButton_Click);
            // 
            // CustomNoteListBox
            // 
            this.CustomNoteListBox.Location = new System.Drawing.Point(6, 90);
            this.CustomNoteListBox.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Bottom | System.Windows.Forms.AnchorStyles.Left | System.Windows.Forms.AnchorStyles.Right;
            this.CustomNoteListBox.FormattingEnabled = true;
            this.CustomNoteListBox.Name = "CustomNoteListBox";
            this.CustomNoteListBox.Size = new System.Drawing.Size(299, 278);
            this.CustomNoteListBox.TabIndex = 8;
            this.CustomNoteListBox.SelectedIndexChanged += new System.EventHandler(this.CustomNoteListBox_SelectedIndexChanged);
            // 
            // RemoveNoteButton
            // 
            this.RemoveNoteButton.Location = new System.Drawing.Point(90, 61);
            this.RemoveNoteButton.Name = "RemoveNoteButton";
            this.RemoveNoteButton.Size = new System.Drawing.Size(90, 23);
            this.RemoveNoteButton.TabIndex = 13;
            this.RemoveNoteButton.Text = "Удалить ноту";
            this.RemoveNoteButton.UseVisualStyleBackColor = true;
            this.RemoveNoteButton.Click += new System.EventHandler(this.RemoveNoteButton_Click);
            // 
            // AddNoteButton
            // 
            this.AddNoteButton.Location = new System.Drawing.Point(6, 61);
            this.AddNoteButton.Name = "AddNoteButton";
            this.AddNoteButton.Size = new System.Drawing.Size(80, 23);
            this.AddNoteButton.TabIndex = 8;
            this.AddNoteButton.Text = "Добавить";
            this.AddNoteButton.UseVisualStyleBackColor = true;
            this.AddNoteButton.Click += new System.EventHandler(this.AddNoteButton_Click);
            // 
            // label7
            // 
            this.label7.AutoSize = true;
            this.label7.Location = new System.Drawing.Point(100, 23);
            this.label7.Name = "label7";
            this.label7.Size = new System.Drawing.Size(80, 13);
            this.label7.TabIndex = 12;
            this.label7.Text = "Новый символ:";
            // 
            // CustomNoteCharacterBox
            // 
            this.CustomNoteCharacterBox.Location = new System.Drawing.Point(65, 20);
            this.CustomNoteCharacterBox.MaxLength = 1;
            this.CustomNoteCharacterBox.Name = "CustomNoteCharacterBox";
            this.CustomNoteCharacterBox.Size = new System.Drawing.Size(25, 20);
            this.CustomNoteCharacterBox.TabIndex = 9;
            this.CustomNoteCharacterBox.Text = "A";
            // 
            // label8
            // 
            this.label8.AutoSize = true;
            this.label8.Location = new System.Drawing.Point(6, 23);
            this.label8.Name = "label8";
            this.label8.Size = new System.Drawing.Size(56, 13);
            this.label8.TabIndex = 10;
            this.label8.Text = "Символ:";
            // 
            // groupBox2
            // 
            this.groupBox2.Controls.Add(this.RemoveAllDelayButton);
            this.groupBox2.Controls.Add(this.RemoveDelayButton);
            this.groupBox2.Controls.Add(this.label2);
            this.groupBox2.Controls.Add(this.CustomDelayTimeBox);
            this.groupBox2.Controls.Add(this.label1);
            this.groupBox2.Controls.Add(this.CustomDelayCharacterBox);
            this.groupBox2.Controls.Add(this.AddDelayButton);
            this.groupBox2.Controls.Add(this.DelayListBox);
            this.groupBox2.Controls.Add(this.CustomDelayLowerTempoButton);
            this.groupBox2.Controls.Add(this.CustomDelayRaiseTempoButton);
            this.groupBox2.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Bottom | System.Windows.Forms.AnchorStyles.Left;
            this.groupBox2.Location = new System.Drawing.Point(0, 6);
            this.groupBox2.Name = "groupBox2";
            this.groupBox2.Size = new System.Drawing.Size(336, 374);
            this.groupBox2.TabIndex = 0;
            this.groupBox2.TabStop = false;
            this.groupBox2.Text = "Задержки";
            // 
            // RemoveAllDelayButton
            // 
            this.RemoveAllDelayButton.Location = new System.Drawing.Point(174, 61);
            this.RemoveAllDelayButton.Name = "RemoveAllDelayButton";
            this.RemoveAllDelayButton.Size = new System.Drawing.Size(90, 23);
            this.RemoveAllDelayButton.TabIndex = 7;
            this.RemoveAllDelayButton.Text = "Удалить все";
            this.RemoveAllDelayButton.UseVisualStyleBackColor = true;
            this.RemoveAllDelayButton.Click += new System.EventHandler(this.RemoveAllDelayButton_Click);
            // 
            // RemoveDelayButton
            // 
            this.RemoveDelayButton.Location = new System.Drawing.Point(90, 61);
            this.RemoveDelayButton.Name = "RemoveDelayButton";
            this.RemoveDelayButton.Size = new System.Drawing.Size(80, 23);
            this.RemoveDelayButton.TabIndex = 6;
            this.RemoveDelayButton.Text = "Удалить";
            this.RemoveDelayButton.UseVisualStyleBackColor = true;
            this.RemoveDelayButton.Click += new System.EventHandler(this.RemoveDelayButton_Click);
            // 
            // label2
            // 
            this.label2.AutoSize = true;
            this.label2.Location = new System.Drawing.Point(100, 23);
            this.label2.Name = "label2";
            this.label2.Size = new System.Drawing.Size(85, 13);
            this.label2.TabIndex = 5;
            this.label2.Text = "Задержка (мс):";
            // 
            // CustomDelayTimeBox
            // 
            this.CustomDelayTimeBox.Location = new System.Drawing.Point(190, 20);
            this.CustomDelayTimeBox.Maximum = new decimal(new int[] {
            100000,
            0,
            0,
            0});
            this.CustomDelayTimeBox.Minimum = new decimal(new int[] {
            1,
            0,
            0,
            0});
            this.CustomDelayTimeBox.Name = "CustomDelayTimeBox";
            this.CustomDelayTimeBox.Size = new System.Drawing.Size(60, 20);
            this.CustomDelayTimeBox.TabIndex = 4;
            this.CustomDelayTimeBox.ValueChanged += new System.EventHandler(this.CustomDelayTimeBox_ValueChanged);
            this.CustomDelayTimeBox.Value = new decimal(new int[] {
            200,
            0,
            0,
            0});
            // 
            // label1
            // 
            this.label1.AutoSize = true;
            this.label1.Location = new System.Drawing.Point(6, 23);
            this.label1.Name = "label1";
            this.label1.Size = new System.Drawing.Size(56, 13);
            this.label1.TabIndex = 3;
            this.label1.Text = "Символ:";
            // 
            // CustomDelayCharacterBox
            // 
            this.CustomDelayCharacterBox.Location = new System.Drawing.Point(65, 20);
            this.CustomDelayCharacterBox.MaxLength = 1;
            this.CustomDelayCharacterBox.Name = "CustomDelayCharacterBox";
            this.CustomDelayCharacterBox.Size = new System.Drawing.Size(25, 20);
            this.CustomDelayCharacterBox.TabIndex = 2;
            this.CustomDelayCharacterBox.Text = ".";
            this.CustomDelayCharacterBox.TextChanged += new System.EventHandler(this.CustomDelayCharacterBox_TextChanged);
            // 
            // AddDelayButton
            // 
            this.AddDelayButton.Location = new System.Drawing.Point(6, 61);
            this.AddDelayButton.Name = "AddDelayButton";
            this.AddDelayButton.Size = new System.Drawing.Size(80, 23);
            this.AddDelayButton.TabIndex = 1;
            this.AddDelayButton.Text = "Добавить";
            this.AddDelayButton.UseVisualStyleBackColor = true;
            this.AddDelayButton.Click += new System.EventHandler(this.AddDelayButton_Click);
            // 
            // CustomDelayLowerTempoButton
            // 
            this.CustomDelayLowerTempoButton.Location = new System.Drawing.Point(6, 90);
            this.CustomDelayLowerTempoButton.Name = "CustomDelayLowerTempoButton";
            this.CustomDelayLowerTempoButton.Size = new System.Drawing.Size(140, 23);
            this.CustomDelayLowerTempoButton.Text = "Темп ниже (медленнее)";
            this.CustomDelayLowerTempoButton.UseVisualStyleBackColor = true;
            this.CustomDelayLowerTempoButton.Click += new System.EventHandler(this.CustomDelayLowerTempoButton_Click);
            this.toolTip1.SetToolTip(this.CustomDelayLowerTempoButton, "Увеличивает ВСЕ заданные здесь паузы (';' ':' ',') на 10% - независимо " +
                "от «Обычной»/«Быстрой» задержки на вкладке «Настройки».");
            // 
            // CustomDelayRaiseTempoButton
            // 
            this.CustomDelayRaiseTempoButton.Location = new System.Drawing.Point(152, 90);
            this.CustomDelayRaiseTempoButton.Name = "CustomDelayRaiseTempoButton";
            this.CustomDelayRaiseTempoButton.Size = new System.Drawing.Size(140, 23);
            this.CustomDelayRaiseTempoButton.Text = "Темп выше (быстрее)";
            this.CustomDelayRaiseTempoButton.UseVisualStyleBackColor = true;
            this.CustomDelayRaiseTempoButton.Click += new System.EventHandler(this.CustomDelayRaiseTempoButton_Click);
            this.toolTip1.SetToolTip(this.CustomDelayRaiseTempoButton, "Уменьшает ВСЕ заданные здесь паузы (';' ':' ',') на ~10% - независимо " +
                "от «Обычной»/«Быстрой» задержки на вкладке «Настройки».");
            // 
            // DelayListBox
            // 
            this.DelayListBox.Location = new System.Drawing.Point(6, 117);
            this.DelayListBox.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Bottom | System.Windows.Forms.AnchorStyles.Left | System.Windows.Forms.AnchorStyles.Right;
            this.DelayListBox.FormattingEnabled = true;
            this.DelayListBox.Name = "DelayListBox";
            this.DelayListBox.Size = new System.Drawing.Size(299, 251);
            this.DelayListBox.TabIndex = 0;
            this.DelayListBox.SelectedIndexChanged += new System.EventHandler(this.DelayListBox_SelectedIndexChanged);
            // 
            // VirtualPianoTabPage
            // 
            this.VirtualPianoTabPage.Controls.Add(this.VPStatusLabel);
            this.VirtualPianoTabPage.Controls.Add(this.vpGroupPaste);
            this.VirtualPianoTabPage.Controls.Add(this.SpeedMultiplierBox);
            this.VirtualPianoTabPage.Controls.Add(this.SpeedMultiplierLabel);
            this.VirtualPianoTabPage.Controls.Add(this.VPAppendCheckBox);
            this.VirtualPianoTabPage.Controls.Add(this.VPImportMidiButton);
            this.VirtualPianoTabPage.Controls.Add(this.MidiOctaveOffsetBox);
            this.VirtualPianoTabPage.Controls.Add(this.vpGroupUrl);
            this.VirtualPianoTabPage.Controls.Add(this.vpGroupSearch);
            this.VirtualPianoTabPage.Location = new System.Drawing.Point(4, 22);
            this.VirtualPianoTabPage.Name = "VirtualPianoTabPage";
            this.VirtualPianoTabPage.Padding = new System.Windows.Forms.Padding(3);
            this.VirtualPianoTabPage.Size = new System.Drawing.Size(700, 620);
            this.VirtualPianoTabPage.TabIndex = 3;
            this.VirtualPianoTabPage.Text = "Поиск и загрузка песен";
            this.VirtualPianoTabPage.UseVisualStyleBackColor = true;
            // 
            // vpGroupSearch
            // 
            this.vpGroupSearch.Controls.Add(this.vpSearchLabel);
            this.vpGroupSearch.Controls.Add(this.VPSearchTextBox);
            this.vpGroupSearch.Controls.Add(this.VPSearchButton);
            this.vpGroupSearch.Controls.Add(this.VPResultsListBox);
            this.vpGroupSearch.Controls.Add(this.VPLoadSelectedButton);
            this.vpGroupSearch.Location = new System.Drawing.Point(8, 6);
            this.vpGroupSearch.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Left | System.Windows.Forms.AnchorStyles.Right;
            this.vpGroupSearch.Name = "vpGroupSearch";
            this.vpGroupSearch.Size = new System.Drawing.Size(619, 172);
            this.vpGroupSearch.TabIndex = 0;
            this.vpGroupSearch.TabStop = false;
            this.vpGroupSearch.Text = "Найти песню на virtualpiano.net";
            // 
            // vpSearchLabel
            // 
            this.vpSearchLabel.AutoSize = true;
            this.vpSearchLabel.Location = new System.Drawing.Point(6, 25);
            this.vpSearchLabel.Name = "vpSearchLabel";
            this.vpSearchLabel.Size = new System.Drawing.Size(72, 13);
            this.vpSearchLabel.TabIndex = 0;
            this.vpSearchLabel.Text = "Песня или исполнитель:";
            // 
            // VPSearchTextBox
            // 
            this.VPSearchTextBox.Location = new System.Drawing.Point(170, 22);
            this.VPSearchTextBox.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Left | System.Windows.Forms.AnchorStyles.Right;
            this.VPSearchTextBox.Name = "VPSearchTextBox";
            this.VPSearchTextBox.Size = new System.Drawing.Size(334, 20);
            this.VPSearchTextBox.TabIndex = 1;
            this.VPSearchTextBox.KeyDown += new System.Windows.Forms.KeyEventHandler(this.VPSearchTextBox_KeyDown);
            // 
            // VPSearchButton
            // 
            this.VPSearchButton.Location = new System.Drawing.Point(510, 20);
            this.VPSearchButton.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Right;
            this.VPSearchButton.Name = "VPSearchButton";
            this.VPSearchButton.Size = new System.Drawing.Size(95, 23);
            this.VPSearchButton.TabIndex = 2;
            this.VPSearchButton.Text = "Искать";
            this.VPSearchButton.UseVisualStyleBackColor = true;
            this.VPSearchButton.Click += new System.EventHandler(this.VPSearchButton_Click);
            // 
            // VPResultsListBox
            // 
            this.VPResultsListBox.FormattingEnabled = true;
            this.VPResultsListBox.Location = new System.Drawing.Point(6, 50);
            this.VPResultsListBox.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Left | System.Windows.Forms.AnchorStyles.Right;
            this.VPResultsListBox.Name = "VPResultsListBox";
            this.VPResultsListBox.Size = new System.Drawing.Size(599, 82);
            this.VPResultsListBox.TabIndex = 3;
            this.VPResultsListBox.DoubleClick += new System.EventHandler(this.VPResultsListBox_DoubleClick);
            // 
            // VPLoadSelectedButton
            // 
            this.VPLoadSelectedButton.Location = new System.Drawing.Point(6, 141);
            this.VPLoadSelectedButton.Name = "VPLoadSelectedButton";
            this.VPLoadSelectedButton.Size = new System.Drawing.Size(220, 23);
            this.VPLoadSelectedButton.TabIndex = 4;
            this.VPLoadSelectedButton.Text = "Загрузить выбранную песню";
            this.VPLoadSelectedButton.UseVisualStyleBackColor = true;
            this.VPLoadSelectedButton.Click += new System.EventHandler(this.VPLoadSelectedButton_Click);
            // 
            // vpGroupUrl
            // 
            this.vpGroupUrl.Controls.Add(this.vpUrlLabel);
            this.vpGroupUrl.Controls.Add(this.VPUrlTextBox);
            this.vpGroupUrl.Controls.Add(this.VPLoadUrlButton);
            this.vpGroupUrl.Location = new System.Drawing.Point(8, 184);
            this.vpGroupUrl.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Left | System.Windows.Forms.AnchorStyles.Right;
            this.vpGroupUrl.Name = "vpGroupUrl";
            this.vpGroupUrl.Size = new System.Drawing.Size(619, 58);
            this.vpGroupUrl.TabIndex = 1;
            this.vpGroupUrl.TabStop = false;
            this.vpGroupUrl.Text = "Или загрузить по прямой ссылке virtualpiano.net";
            // 
            // vpUrlLabel
            // 
            this.vpUrlLabel.AutoSize = true;
            this.vpUrlLabel.Location = new System.Drawing.Point(6, 25);
            this.vpUrlLabel.Name = "vpUrlLabel";
            this.vpUrlLabel.Size = new System.Drawing.Size(30, 13);
            this.vpUrlLabel.TabIndex = 0;
            this.vpUrlLabel.Text = "Ссылка:";
            // 
            // VPUrlTextBox
            // 
            this.VPUrlTextBox.Location = new System.Drawing.Point(70, 22);
            this.VPUrlTextBox.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Left | System.Windows.Forms.AnchorStyles.Right;
            this.VPUrlTextBox.Name = "VPUrlTextBox";
            this.VPUrlTextBox.Size = new System.Drawing.Size(434, 20);
            this.VPUrlTextBox.TabIndex = 1;
            // 
            // VPLoadUrlButton
            // 
            this.VPLoadUrlButton.Location = new System.Drawing.Point(510, 20);
            this.VPLoadUrlButton.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Right;
            this.VPLoadUrlButton.Name = "VPLoadUrlButton";
            this.VPLoadUrlButton.Size = new System.Drawing.Size(95, 23);
            this.VPLoadUrlButton.TabIndex = 2;
            this.VPLoadUrlButton.Text = "Загрузить";
            this.VPLoadUrlButton.UseVisualStyleBackColor = true;
            this.VPLoadUrlButton.Click += new System.EventHandler(this.VPLoadUrlButton_Click);
            // 
            // VPAppendCheckBox
            // 
            this.VPAppendCheckBox.AutoSize = true;
            this.VPAppendCheckBox.Location = new System.Drawing.Point(11, 250);
            this.VPAppendCheckBox.Name = "VPAppendCheckBox";
            this.VPAppendCheckBox.Size = new System.Drawing.Size(258, 17);
            this.VPAppendCheckBox.TabIndex = 2;
            this.VPAppendCheckBox.Text = "Добавить к текущим нотам вместо замены";
            this.VPAppendCheckBox.UseVisualStyleBackColor = true;
            // 
            // VPImportMidiButton
            // 
            this.VPImportMidiButton.Location = new System.Drawing.Point(497, 246);
            this.VPImportMidiButton.Name = "VPImportMidiButton";
            this.VPImportMidiButton.Size = new System.Drawing.Size(95, 23);
            this.VPImportMidiButton.TabIndex = 16;
            this.VPImportMidiButton.Text = "MIDI файл...";
            this.VPImportMidiButton.UseVisualStyleBackColor = true;
            this.VPImportMidiButton.Click += new System.EventHandler(this.VPImportMidiButton_Click);
            // 
            // MidiOctaveOffsetBox
            // 
            this.MidiOctaveOffsetBox.Location = new System.Drawing.Point(596, 247);
            this.MidiOctaveOffsetBox.Minimum = new decimal(new int[] { 3, 0, 0, int.MinValue });
            this.MidiOctaveOffsetBox.Maximum = new decimal(new int[] { 3, 0, 0, 0 });
            this.MidiOctaveOffsetBox.Name = "MidiOctaveOffsetBox";
            this.MidiOctaveOffsetBox.Size = new System.Drawing.Size(31, 20);
            this.MidiOctaveOffsetBox.TabIndex = 17;
            this.toolTip1.SetToolTip(this.MidiOctaveOffsetBox, "Сдвиг MIDI-нот на N октав перед загрузкой - поправьте, если после загрузки песня " +
                "звучит на октаву не там (см. описание в приложении о неподтверждённом диапазоне клавиш).");
            // 
            // SpeedMultiplierLabel
            // 
            this.SpeedMultiplierLabel.AutoSize = true;
            this.SpeedMultiplierLabel.Location = new System.Drawing.Point(300, 250);
            this.SpeedMultiplierLabel.Name = "SpeedMultiplierLabel";
            this.SpeedMultiplierLabel.Size = new System.Drawing.Size(108, 13);
            this.SpeedMultiplierLabel.TabIndex = 4;
            this.SpeedMultiplierLabel.Text = "Множитель скорости:";
            // 
            // SpeedMultiplierBox
            // 
            this.SpeedMultiplierBox.DecimalPlaces = 2;
            this.SpeedMultiplierBox.Increment = new decimal(new int[] {
            5,
            0,
            0,
            131072});
            this.SpeedMultiplierBox.Location = new System.Drawing.Point(430, 248);
            this.SpeedMultiplierBox.Maximum = new decimal(new int[] {
            3,
            0,
            0,
            0});
            this.SpeedMultiplierBox.Minimum = new decimal(new int[] {
            3,
            0,
            0,
            65536});
            this.SpeedMultiplierBox.Name = "SpeedMultiplierBox";
            this.SpeedMultiplierBox.Size = new System.Drawing.Size(60, 20);
            this.SpeedMultiplierBox.TabIndex = 5;
            this.SpeedMultiplierBox.Value = new decimal(new int[] {
            1,
            0,
            0,
            0});
            // 
            // vpGroupPaste
            // 
            this.vpGroupPaste.Controls.Add(this.VPPasteTextBox);
            this.vpGroupPaste.Controls.Add(this.pasteDifficultyLabel);
            this.vpGroupPaste.Controls.Add(this.VPPasteDifficultyBox);
            this.vpGroupPaste.Controls.Add(this.VPPasteLoadButton);
            this.vpGroupPaste.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Left | System.Windows.Forms.AnchorStyles.Right;
            this.vpGroupPaste.Location = new System.Drawing.Point(8, 272);
            this.vpGroupPaste.Name = "vpGroupPaste";
            this.vpGroupPaste.Size = new System.Drawing.Size(619, 67);
            this.vpGroupPaste.TabIndex = 15;
            this.vpGroupPaste.TabStop = false;
            this.vpGroupPaste.Text = "Вставить ноты вручную (скопированные откуда угодно)";
            // 
            // VPPasteTextBox
            // 
            this.VPPasteTextBox.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Bottom | System.Windows.Forms.AnchorStyles.Left;
            this.VPPasteTextBox.Location = new System.Drawing.Point(6, 17);
            this.VPPasteTextBox.Multiline = true;
            this.VPPasteTextBox.Name = "VPPasteTextBox";
            this.VPPasteTextBox.ScrollBars = System.Windows.Forms.ScrollBars.Vertical;
            this.VPPasteTextBox.Size = new System.Drawing.Size(280, 44);
            this.VPPasteTextBox.TabIndex = 0;
            // 
            // pasteDifficultyLabel
            // 
            this.pasteDifficultyLabel.AutoSize = true;
            
            this.pasteDifficultyLabel.Location = new System.Drawing.Point(292, 39);
            this.pasteDifficultyLabel.Name = "pasteDifficultyLabel";
            this.pasteDifficultyLabel.Size = new System.Drawing.Size(60, 13);
            this.pasteDifficultyLabel.TabIndex = 1;
            this.pasteDifficultyLabel.Text = "Сложность:";
            // 
            // VPPasteDifficultyBox
            // 
            this.VPPasteDifficultyBox.DropDownStyle = System.Windows.Forms.ComboBoxStyle.DropDownList;
            this.VPPasteDifficultyBox.FormattingEnabled = true;
            
            this.VPPasteDifficultyBox.Location = new System.Drawing.Point(352, 36);
            this.VPPasteDifficultyBox.Name = "VPPasteDifficultyBox";
            this.VPPasteDifficultyBox.Size = new System.Drawing.Size(90, 21);
            this.VPPasteDifficultyBox.TabIndex = 2;
            // 
            // VPPasteLoadButton
            // 
            
            this.VPPasteLoadButton.Location = new System.Drawing.Point(448, 35);
            this.VPPasteLoadButton.Name = "VPPasteLoadButton";
            this.VPPasteLoadButton.Size = new System.Drawing.Size(165, 23);
            this.VPPasteLoadButton.TabIndex = 3;
            this.VPPasteLoadButton.Text = "Преобразовать";
            this.VPPasteLoadButton.UseVisualStyleBackColor = true;
            this.VPPasteLoadButton.Click += new System.EventHandler(this.VPPasteLoadButton_Click);
            // 
            // VPStatusLabel
            // 
            this.VPStatusLabel.AutoSize = false;
            this.VPStatusLabel.Anchor = System.Windows.Forms.AnchorStyles.Left | System.Windows.Forms.AnchorStyles.Right;
            this.VPStatusLabel.Location = new System.Drawing.Point(8, 345);
            this.VPStatusLabel.Name = "VPStatusLabel";
            this.VPStatusLabel.Size = new System.Drawing.Size(619, 27);
            this.VPStatusLabel.TabIndex = 3;
            this.VPStatusLabel.Text = "Найдите песню, вставьте ссылку, или вставьте текст нот вручную. Скорость подстро" +
                "ится под сложность песни.";
            // 
            // GenreTabPage
            // 
            this.GenreTabPage.Controls.Add(this.SongMetaLabel);
            this.GenreTabPage.Controls.Add(this.SongCoverPictureBox);
            this.GenreTabPage.Controls.Add(this.GenreStatusLabel);
            this.GenreTabPage.Controls.Add(this.LoadGenreSongButton);
            this.GenreTabPage.Controls.Add(this.GenreAppendCheckBox);
            this.GenreTabPage.Controls.Add(this.genreSongGroup);
            this.GenreTabPage.Controls.Add(this.genreArtistGroup);
            this.GenreTabPage.Controls.Add(this.genreSelectGroup);
            this.GenreTabPage.Location = new System.Drawing.Point(4, 22);
            this.GenreTabPage.Name = "GenreTabPage";
            this.GenreTabPage.Padding = new System.Windows.Forms.Padding(3);
            this.GenreTabPage.Size = new System.Drawing.Size(700, 620);
            this.GenreTabPage.TabIndex = 4;
            this.GenreTabPage.Text = "Выбор песен";
            this.GenreTabPage.UseVisualStyleBackColor = true;
            // 
            // genreSelectGroup
            // 
            this.genreSelectGroup.Controls.Add(this.genreLabel);
            this.genreSelectGroup.Controls.Add(this.GenreComboBox);
            this.genreSelectGroup.Controls.Add(this.LoadGenreButton);
            this.genreSelectGroup.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Left | System.Windows.Forms.AnchorStyles.Right;
            this.genreSelectGroup.Location = new System.Drawing.Point(8, 6);
            this.genreSelectGroup.Name = "genreSelectGroup";
            this.genreSelectGroup.Size = new System.Drawing.Size(619, 55);
            this.genreSelectGroup.TabIndex = 0;
            this.genreSelectGroup.TabStop = false;
            this.genreSelectGroup.Text = "Жанр";
            // 
            // genreLabel
            // 
            this.genreLabel.AutoSize = true;
            this.genreLabel.Location = new System.Drawing.Point(10, 25);
            this.genreLabel.Name = "genreLabel";
            this.genreLabel.Size = new System.Drawing.Size(38, 13);
            this.genreLabel.TabIndex = 0;
            this.genreLabel.Text = "Жанр:";
            // 
            // GenreComboBox
            // 
            this.GenreComboBox.DropDownStyle = System.Windows.Forms.ComboBoxStyle.DropDownList;
            this.GenreComboBox.FormattingEnabled = true;
            this.GenreComboBox.Location = new System.Drawing.Point(60, 22);
            this.GenreComboBox.Name = "GenreComboBox";
            this.GenreComboBox.Size = new System.Drawing.Size(300, 21);
            this.GenreComboBox.TabIndex = 1;
            // 
            // LoadGenreButton
            // 
            this.LoadGenreButton.Location = new System.Drawing.Point(370, 20);
            this.LoadGenreButton.Name = "LoadGenreButton";
            this.LoadGenreButton.Size = new System.Drawing.Size(140, 23);
            this.LoadGenreButton.TabIndex = 2;
            this.LoadGenreButton.Text = "Показать песни";
            this.LoadGenreButton.UseVisualStyleBackColor = true;
            this.LoadGenreButton.Click += new System.EventHandler(this.LoadGenreButton_Click);
            // 
            // genreArtistGroup
            // 
            this.genreArtistGroup.Controls.Add(this.ArtistListBox);
            this.genreArtistGroup.Location = new System.Drawing.Point(8, 67);
            this.genreArtistGroup.Name = "genreArtistGroup";
            this.genreArtistGroup.Size = new System.Drawing.Size(300, 210);
            this.genreArtistGroup.TabIndex = 1;
            this.genreArtistGroup.TabStop = false;
            this.genreArtistGroup.Text = "Исполнители";
            // 
            // ArtistListBox
            // 
            this.ArtistListBox.FormattingEnabled = true;
            this.ArtistListBox.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Bottom | System.Windows.Forms.AnchorStyles.Left | System.Windows.Forms.AnchorStyles.Right;
            this.ArtistListBox.Location = new System.Drawing.Point(6, 19);
            this.ArtistListBox.Name = "ArtistListBox";
            this.ArtistListBox.Size = new System.Drawing.Size(288, 185);
            this.ArtistListBox.TabIndex = 0;
            this.ArtistListBox.SelectedIndexChanged += new System.EventHandler(this.ArtistListBox_SelectedIndexChanged);
            // 
            // genreSongGroup
            // 
            this.genreSongGroup.Controls.Add(this.GenreSongListBox);
            this.genreSongGroup.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Right;
            this.genreSongGroup.Location = new System.Drawing.Point(316, 67);
            this.genreSongGroup.Name = "genreSongGroup";
            this.genreSongGroup.Size = new System.Drawing.Size(311, 210);
            this.genreSongGroup.TabIndex = 2;
            this.genreSongGroup.TabStop = false;
            this.genreSongGroup.Text = "Песни";
            // 
            // GenreSongListBox
            // 
            this.GenreSongListBox.FormattingEnabled = true;
            this.GenreSongListBox.Anchor = System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Bottom | System.Windows.Forms.AnchorStyles.Left | System.Windows.Forms.AnchorStyles.Right;
            this.GenreSongListBox.Location = new System.Drawing.Point(6, 19);
            this.GenreSongListBox.Name = "GenreSongListBox";
            this.GenreSongListBox.Size = new System.Drawing.Size(299, 185);
            this.GenreSongListBox.TabIndex = 0;
            this.GenreSongListBox.DoubleClick += new System.EventHandler(this.GenreSongListBox_DoubleClick);
            this.GenreSongListBox.SelectedIndexChanged += new System.EventHandler(this.GenreSongListBox_SelectedIndexChanged);
            // 
            // GenreAppendCheckBox
            // 
            this.GenreAppendCheckBox.AutoSize = true;
            this.GenreAppendCheckBox.Anchor = System.Windows.Forms.AnchorStyles.Bottom | System.Windows.Forms.AnchorStyles.Left;
            this.GenreAppendCheckBox.Location = new System.Drawing.Point(11, 283);
            this.GenreAppendCheckBox.Name = "GenreAppendCheckBox";
            this.GenreAppendCheckBox.Size = new System.Drawing.Size(258, 17);
            this.GenreAppendCheckBox.TabIndex = 3;
            this.GenreAppendCheckBox.Text = "Добавить к текущим нотам вместо замены";
            this.GenreAppendCheckBox.UseVisualStyleBackColor = true;
            // 
            // LoadGenreSongButton
            // 
            this.LoadGenreSongButton.Anchor = System.Windows.Forms.AnchorStyles.Bottom | System.Windows.Forms.AnchorStyles.Left;
            this.LoadGenreSongButton.Location = new System.Drawing.Point(400, 280);
            this.LoadGenreSongButton.Name = "LoadGenreSongButton";
            this.LoadGenreSongButton.Size = new System.Drawing.Size(227, 23);
            this.LoadGenreSongButton.TabIndex = 4;
            this.LoadGenreSongButton.Text = "Загрузить выбранную песню";
            this.LoadGenreSongButton.UseVisualStyleBackColor = true;
            this.LoadGenreSongButton.Click += new System.EventHandler(this.LoadGenreSongButton_Click);
            // 
            // GenreStatusLabel
            // 
            this.GenreStatusLabel.AutoSize = false;
            this.GenreStatusLabel.Anchor = System.Windows.Forms.AnchorStyles.Bottom | System.Windows.Forms.AnchorStyles.Left | System.Windows.Forms.AnchorStyles.Right;
            this.GenreStatusLabel.Location = new System.Drawing.Point(8, 305);
            this.GenreStatusLabel.Name = "GenreStatusLabel";
            this.GenreStatusLabel.Size = new System.Drawing.Size(619, 63);
            this.GenreStatusLabel.TabIndex = 5;
            this.GenreStatusLabel.Text = "Выберите жанр и нажмите «Показать песни». Затем можно выбрать исполнителя слев" +
                "а, чтобы отфильтровать список песен справа, или сразу выбрать песню из полного" +
                " списка.";
            // 
            // SongCoverPictureBox
            // 
            this.SongCoverPictureBox.Anchor = System.Windows.Forms.AnchorStyles.Bottom | System.Windows.Forms.AnchorStyles.Left;
            this.SongCoverPictureBox.BorderStyle = System.Windows.Forms.BorderStyle.FixedSingle;
            this.SongCoverPictureBox.Location = new System.Drawing.Point(8, 378);
            this.SongCoverPictureBox.Name = "SongCoverPictureBox";
            this.SongCoverPictureBox.Size = new System.Drawing.Size(150, 150);
            this.SongCoverPictureBox.SizeMode = System.Windows.Forms.PictureBoxSizeMode.Zoom;
            this.SongCoverPictureBox.TabStop = false;
            this.toolTip1.SetToolTip(this.SongCoverPictureBox, "Обложка выбранной песни (когда её удаётся найти) - подгружается через iTunes " +
                "по названию и исполнителю, чисто для вида и никак не влияет на саму песню.");
            // 
            // SongMetaLabel
            // 
            this.SongMetaLabel.Anchor = ((System.Windows.Forms.AnchorStyles)((((System.Windows.Forms.AnchorStyles.Bottom
                        | System.Windows.Forms.AnchorStyles.Left)
                        | System.Windows.Forms.AnchorStyles.Right))));
            this.SongMetaLabel.AutoSize = false;
            this.SongMetaLabel.Location = new System.Drawing.Point(166, 378);
            this.SongMetaLabel.Name = "SongMetaLabel";
            this.SongMetaLabel.Size = new System.Drawing.Size(526, 150);
            this.SongMetaLabel.Text = "";
            this.toolTip1.SetToolTip(this.SongMetaLabel, "Исполнитель, альбом и год - из того же источника, что и обложка слева. " +
                "Для саундтреков в поле «Альбом» обычно и есть название игры/фильма.");
            // 
            // NotesTabPage
            // 
            this.NotesTabPage.Controls.Add(this.OpenTrelloSiteButton);
            this.NotesTabPage.Controls.Add(this.site3DescLabel);
            this.NotesTabPage.Controls.Add(this.site3NameLabel);
            this.NotesTabPage.Controls.Add(this.OpenForumSiteButton);
            this.NotesTabPage.Controls.Add(this.site2DescLabel);
            this.NotesTabPage.Controls.Add(this.site2NameLabel);
            this.NotesTabPage.Controls.Add(this.OpenVpSiteButton);
            this.NotesTabPage.Controls.Add(this.site1DescLabel);
            this.NotesTabPage.Controls.Add(this.site1NameLabel);
            this.NotesTabPage.Controls.Add(this.notesTitleLabel);
            this.NotesTabPage.Location = new System.Drawing.Point(4, 22);
            this.NotesTabPage.Name = "NotesTabPage";
            this.NotesTabPage.Padding = new System.Windows.Forms.Padding(3);
            this.NotesTabPage.Size = new System.Drawing.Size(700, 620);
            this.NotesTabPage.TabIndex = 5;
            this.NotesTabPage.Text = "Ноты";
            this.NotesTabPage.UseVisualStyleBackColor = true;
            // 
            // notesTitleLabel
            // 
            this.notesTitleLabel.AutoSize = true;
            this.notesTitleLabel.Location = new System.Drawing.Point(8, 10);
            this.notesTitleLabel.Name = "notesTitleLabel";
            this.notesTitleLabel.Size = new System.Drawing.Size(240, 13);
            this.notesTitleLabel.TabIndex = 0;
            this.notesTitleLabel.Text = "Где искать ноты для этого приложения:";
            // 
            // site1NameLabel
            // 
            this.site1NameLabel.AutoSize = true;
            this.site1NameLabel.Location = new System.Drawing.Point(8, 40);
            this.site1NameLabel.Name = "site1NameLabel";
            this.site1NameLabel.Size = new System.Drawing.Size(280, 13);
            this.site1NameLabel.TabIndex = 1;
            this.site1NameLabel.Text = "1. virtualpiano.net — полная интеграция в приложении";
            // 
            // site1DescLabel
            // 
            this.site1DescLabel.AutoSize = false;
            this.site1DescLabel.Location = new System.Drawing.Point(8, 58);
            this.site1DescLabel.Name = "site1DescLabel";
            this.site1DescLabel.Size = new System.Drawing.Size(619, 32);
            this.site1DescLabel.TabIndex = 2;
            this.site1DescLabel.Text = "Поиск, вставка прямой ссылки и выбор песни по жанру уже работают на вкладках «V" +
                "irtual Piano» и «Выбор песен» — отдельно открывать сайт не нужно.";
            // 
            // OpenVpSiteButton
            // 
            this.OpenVpSiteButton.Location = new System.Drawing.Point(8, 93);
            this.OpenVpSiteButton.Name = "OpenVpSiteButton";
            this.OpenVpSiteButton.Size = new System.Drawing.Size(220, 23);
            this.OpenVpSiteButton.TabIndex = 3;
            this.OpenVpSiteButton.Text = "Открыть virtualpiano.net";
            this.OpenVpSiteButton.UseVisualStyleBackColor = true;
            this.OpenVpSiteButton.Click += new System.EventHandler(this.OpenVpSiteButton_Click);
            // 
            // site2NameLabel
            // 
            this.site2NameLabel.AutoSize = true;
            this.site2NameLabel.Location = new System.Drawing.Point(8, 134);
            this.site2NameLabel.Name = "site2NameLabel";
            this.site2NameLabel.Size = new System.Drawing.Size(280, 13);
            this.site2NameLabel.TabIndex = 4;
            this.site2NameLabel.Text = "2. Форум Tower Unite — Piano Lessons Sharing Thread";
            // 
            // site2DescLabel
            // 
            this.site2DescLabel.AutoSize = false;
            this.site2DescLabel.Location = new System.Drawing.Point(8, 152);
            this.site2DescLabel.Name = "site2DescLabel";
            this.site2DescLabel.Size = new System.Drawing.Size(619, 32);
            this.site2DescLabel.TabIndex = 5;
            this.site2DescLabel.Text = "Официальная тема разработчика игры. Скопируйте текст урока из нужного поста и в" +
                "ставьте во вкладке «Поиск и загрузка песен» в поле «Вставить ноты вручную».";
            // 
            // OpenForumSiteButton
            // 
            this.OpenForumSiteButton.Location = new System.Drawing.Point(8, 187);
            this.OpenForumSiteButton.Name = "OpenForumSiteButton";
            this.OpenForumSiteButton.Size = new System.Drawing.Size(220, 23);
            this.OpenForumSiteButton.TabIndex = 6;
            this.OpenForumSiteButton.Text = "Открыть тему на форуме";
            this.OpenForumSiteButton.UseVisualStyleBackColor = true;
            this.OpenForumSiteButton.Click += new System.EventHandler(this.OpenForumSiteButton_Click);
            // 
            // site3NameLabel
            // 
            this.site3NameLabel.AutoSize = true;
            this.site3NameLabel.Location = new System.Drawing.Point(8, 228);
            this.site3NameLabel.Name = "site3NameLabel";
            this.site3NameLabel.Size = new System.Drawing.Size(280, 13);
            this.site3NameLabel.TabIndex = 7;
            this.site3NameLabel.Text = "3. \"A certain VP trello\" — сторонняя доска по жанрам";
            // 
            // site3DescLabel
            // 
            this.site3DescLabel.AutoSize = false;
            this.site3DescLabel.Location = new System.Drawing.Point(8, 246);
            this.site3DescLabel.Name = "site3DescLabel";
            this.site3DescLabel.Size = new System.Drawing.Size(619, 32);
            this.site3DescLabel.TabIndex = 8;
            this.site3DescLabel.Text = "Список Trello блокирует автоматический доступ, поэтому прямой интеграции нет. С" +
                "копируйте текст нот из карточки и вставьте вручную так же, как для форума.";
            // 
            // OpenTrelloSiteButton
            // 
            this.OpenTrelloSiteButton.Location = new System.Drawing.Point(8, 281);
            this.OpenTrelloSiteButton.Name = "OpenTrelloSiteButton";
            this.OpenTrelloSiteButton.Size = new System.Drawing.Size(220, 23);
            this.OpenTrelloSiteButton.TabIndex = 9;
            this.OpenTrelloSiteButton.Text = "Открыть Trello-доску";
            this.OpenTrelloSiteButton.UseVisualStyleBackColor = true;
            this.OpenTrelloSiteButton.Click += new System.EventHandler(this.OpenTrelloSiteButton_Click);
            // 
            // MidiFilesTabPage
            // 
            this.MidiFilesTabPage.Controls.Add(this.OpenOnlineSequencerSiteButton);
            this.MidiFilesTabPage.Controls.Add(this.midiSite3DescLabel);
            this.MidiFilesTabPage.Controls.Add(this.midiSite3NameLabel);
            this.MidiFilesTabPage.Controls.Add(this.OpenBitMidiSiteButton);
            this.MidiFilesTabPage.Controls.Add(this.midiSite2DescLabel);
            this.MidiFilesTabPage.Controls.Add(this.midiSite2NameLabel);
            this.MidiFilesTabPage.Controls.Add(this.OpenMidiFindSiteButton);
            this.MidiFilesTabPage.Controls.Add(this.midiSite1DescLabel);
            this.MidiFilesTabPage.Controls.Add(this.midiSite1NameLabel);
            this.MidiFilesTabPage.Controls.Add(this.midiFilesTitleLabel);
            this.MidiFilesTabPage.Location = new System.Drawing.Point(4, 22);
            this.MidiFilesTabPage.Name = "MidiFilesTabPage";
            this.MidiFilesTabPage.Padding = new System.Windows.Forms.Padding(3);
            this.MidiFilesTabPage.Size = new System.Drawing.Size(700, 620);
            this.MidiFilesTabPage.TabIndex = 6;
            this.MidiFilesTabPage.Text = "MIDI файлы";
            this.MidiFilesTabPage.UseVisualStyleBackColor = true;
            // 
            // midiFilesTitleLabel
            // 
            this.midiFilesTitleLabel.AutoSize = true;
            this.midiFilesTitleLabel.Location = new System.Drawing.Point(8, 10);
            this.midiFilesTitleLabel.Name = "midiFilesTitleLabel";
            this.midiFilesTitleLabel.Size = new System.Drawing.Size(240, 13);
            this.midiFilesTitleLabel.TabIndex = 0;
            this.midiFilesTitleLabel.Text = "Где искать MIDI-файлы для этого приложения:";
            // 
            // midiSite1NameLabel
            // 
            this.midiSite1NameLabel.AutoSize = true;
            this.midiSite1NameLabel.Location = new System.Drawing.Point(8, 40);
            this.midiSite1NameLabel.Name = "midiSite1NameLabel";
            this.midiSite1NameLabel.Size = new System.Drawing.Size(280, 13);
            this.midiSite1NameLabel.TabIndex = 1;
            this.midiSite1NameLabel.Text = "1. midifind.com — библиотека MIDI по артистам";
            // 
            // midiSite1DescLabel
            // 
            this.midiSite1DescLabel.AutoSize = false;
            this.midiSite1DescLabel.Location = new System.Drawing.Point(8, 58);
            this.midiSite1DescLabel.Name = "midiSite1DescLabel";
            this.midiSite1DescLabel.Size = new System.Drawing.Size(619, 32);
            this.midiSite1DescLabel.TabIndex = 2;
            this.midiSite1DescLabel.Text = "70 000+ MIDI по артистам, играм и фильмам. Скачанный .mid импортируйте на вкладке «Поиск и загрузка песен» кнопкой «MIDI файл…».";
            // 
            // OpenMidiFindSiteButton
            // 
            this.OpenMidiFindSiteButton.Location = new System.Drawing.Point(8, 93);
            this.OpenMidiFindSiteButton.Name = "OpenMidiFindSiteButton";
            this.OpenMidiFindSiteButton.Size = new System.Drawing.Size(220, 23);
            this.OpenMidiFindSiteButton.TabIndex = 3;
            this.OpenMidiFindSiteButton.Text = "Открыть midifind.com";
            this.OpenMidiFindSiteButton.UseVisualStyleBackColor = true;
            this.OpenMidiFindSiteButton.Click += new System.EventHandler(this.OpenMidiFindSiteButton_Click);
            // 
            // midiSite2NameLabel
            // 
            this.midiSite2NameLabel.AutoSize = true;
            this.midiSite2NameLabel.Location = new System.Drawing.Point(8, 134);
            this.midiSite2NameLabel.Name = "midiSite2NameLabel";
            this.midiSite2NameLabel.Size = new System.Drawing.Size(280, 13);
            this.midiSite2NameLabel.TabIndex = 4;
            this.midiSite2NameLabel.Text = "2. bitmidi.com — архив MIDI с онлайн-плеером";
            // 
            // midiSite2DescLabel
            // 
            this.midiSite2DescLabel.AutoSize = false;
            this.midiSite2DescLabel.Location = new System.Drawing.Point(8, 152);
            this.midiSite2DescLabel.Name = "midiSite2DescLabel";
            this.midiSite2DescLabel.Size = new System.Drawing.Size(619, 32);
            this.midiSite2DescLabel.TabIndex = 5;
            this.midiSite2DescLabel.Text = "Архив из 100 000+ MIDI с плеером на странице — можно проверить звучание перед скачиванием. Импорт тем же способом.";
            // 
            // OpenBitMidiSiteButton
            // 
            this.OpenBitMidiSiteButton.Location = new System.Drawing.Point(8, 187);
            this.OpenBitMidiSiteButton.Name = "OpenBitMidiSiteButton";
            this.OpenBitMidiSiteButton.Size = new System.Drawing.Size(220, 23);
            this.OpenBitMidiSiteButton.TabIndex = 6;
            this.OpenBitMidiSiteButton.Text = "Открыть bitmidi.com";
            this.OpenBitMidiSiteButton.UseVisualStyleBackColor = true;
            this.OpenBitMidiSiteButton.Click += new System.EventHandler(this.OpenBitMidiSiteButton_Click);
            // 
            // midiSite3NameLabel
            // 
            this.midiSite3NameLabel.AutoSize = true;
            this.midiSite3NameLabel.Location = new System.Drawing.Point(8, 228);
            this.midiSite3NameLabel.Name = "midiSite3NameLabel";
            this.midiSite3NameLabel.Size = new System.Drawing.Size(280, 13);
            this.midiSite3NameLabel.TabIndex = 7;
            this.midiSite3NameLabel.Text = "3. onlinesequencer.net — секвенсор с экспортом в MIDI";
            // 
            // midiSite3DescLabel
            // 
            this.midiSite3DescLabel.AutoSize = false;
            this.midiSite3DescLabel.Location = new System.Drawing.Point(8, 246);
            this.midiSite3DescLabel.Name = "midiSite3DescLabel";
            this.midiSite3DescLabel.Size = new System.Drawing.Size(619, 32);
            this.midiSite3DescLabel.TabIndex = 8;
            this.midiSite3DescLabel.Text = "Миллионы пользовательских секвенций. На странице секвенции: Export → MIDI, затем импорт тем же способом.";
            // 
            // OpenOnlineSequencerSiteButton
            // 
            this.OpenOnlineSequencerSiteButton.Location = new System.Drawing.Point(8, 281);
            this.OpenOnlineSequencerSiteButton.Name = "OpenOnlineSequencerSiteButton";
            this.OpenOnlineSequencerSiteButton.Size = new System.Drawing.Size(220, 23);
            this.OpenOnlineSequencerSiteButton.TabIndex = 9;
            this.OpenOnlineSequencerSiteButton.Text = "Открыть onlinesequencer.net";
            this.OpenOnlineSequencerSiteButton.UseVisualStyleBackColor = true;
            this.OpenOnlineSequencerSiteButton.Click += new System.EventHandler(this.OpenOnlineSequencerSiteButton_Click);
            // 
            // PianoOnlineTabPage
            // 
            this.PianoOnlineTabPage.Controls.Add(this.pianoNotationLegendLabel);
            this.PianoOnlineTabPage.Controls.Add(this.pianoModeLabel);
            this.PianoOnlineTabPage.Controls.Add(this.PianoKeyboardPreview);
            this.PianoOnlineTabPage.Controls.Add(this.pianoOnlineHotkeyLabel);
            this.PianoOnlineTabPage.Controls.Add(this.PianoOnlineStopButton);
            this.PianoOnlineTabPage.Controls.Add(this.PianoOnlineStartButton);
            this.PianoOnlineTabPage.Controls.Add(this.PianoOnlineNoteTextBox);
            this.PianoOnlineTabPage.Controls.Add(this.pianoOnlineTitleLabel);
            this.PianoOnlineTabPage.Location = new System.Drawing.Point(4, 22);
            this.PianoOnlineTabPage.Name = "PianoOnlineTabPage";
            this.PianoOnlineTabPage.Padding = new System.Windows.Forms.Padding(3);
            this.PianoOnlineTabPage.Size = new System.Drawing.Size(700, 620);
            this.PianoOnlineTabPage.TabIndex = 7;
            this.PianoOnlineTabPage.Text = "Монитор клавиш";
            this.PianoOnlineTabPage.UseVisualStyleBackColor = true;
            // 
            // pianoOnlineTitleLabel
            // 
            this.pianoOnlineTitleLabel.AutoSize = true;
            this.pianoOnlineTitleLabel.Location = new System.Drawing.Point(8, 10);
            this.pianoOnlineTitleLabel.Name = "pianoOnlineTitleLabel";
            this.pianoOnlineTitleLabel.Size = new System.Drawing.Size(300, 13);
            this.pianoOnlineTitleLabel.Text = "Визуальное фортепиано (по образцу virtualpiano.net):";
            this.toolTip1.SetToolTip(this.pianoOnlineTitleLabel, "Показывает, какие клавиши сейчас нажимает автоплеер - звук по-прежнему " +
                "производит игра, это только визуальный предпросмотр, как на virtualpiano.net.");
            // 
            // PianoOnlineNoteTextBox
            // 
            this.PianoOnlineNoteTextBox.Anchor = ((System.Windows.Forms.AnchorStyles)((System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Left) | System.Windows.Forms.AnchorStyles.Right));
            this.PianoOnlineNoteTextBox.Location = new System.Drawing.Point(8, 30);
            this.PianoOnlineNoteTextBox.Name = "PianoOnlineNoteTextBox";
            this.PianoOnlineNoteTextBox.ReadOnly = true;
            this.PianoOnlineNoteTextBox.Size = new System.Drawing.Size(684, 270);
            this.PianoOnlineNoteTextBox.TabIndex = 1;
            this.PianoOnlineNoteTextBox.Text = "";
            this.toolTip1.SetToolTip(this.PianoOnlineNoteTextBox, "Зеркало загруженной композиции с вкладки «Главная» - только для просмотра, " +
                "редактируется она там же.");
            // 
            // PianoOnlineStartButton
            // 
            this.PianoOnlineStartButton.Location = new System.Drawing.Point(8, 313);
            this.PianoOnlineStartButton.Name = "PianoOnlineStartButton";
            this.PianoOnlineStartButton.Size = new System.Drawing.Size(140, 30);
            this.PianoOnlineStartButton.TabIndex = 2;
            this.PianoOnlineStartButton.Text = "Прослушать";
            this.PianoOnlineStartButton.UseVisualStyleBackColor = true;
            this.PianoOnlineStartButton.Click += new System.EventHandler(this.PianoOnlineStartButton_Click);
            // 
            // PianoOnlineStopButton
            // 
            this.PianoOnlineStopButton.Location = new System.Drawing.Point(156, 313);
            this.PianoOnlineStopButton.Name = "PianoOnlineStopButton";
            this.PianoOnlineStopButton.Size = new System.Drawing.Size(140, 30);
            this.PianoOnlineStopButton.TabIndex = 3;
            this.PianoOnlineStopButton.Text = "Стоп";
            this.PianoOnlineStopButton.UseVisualStyleBackColor = true;
            this.PianoOnlineStopButton.Click += new System.EventHandler(this.PianoOnlineStopButton_Click);
            // 
            // pianoOnlineHotkeyLabel
            // 
            this.pianoOnlineHotkeyLabel.AutoSize = false;
            this.pianoOnlineHotkeyLabel.Location = new System.Drawing.Point(304, 313);
            this.pianoOnlineHotkeyLabel.Name = "pianoOnlineHotkeyLabel";
            this.pianoOnlineHotkeyLabel.Size = new System.Drawing.Size(388, 30);
            this.pianoOnlineHotkeyLabel.Text = "Предпросмотр управляется кнопками. Горячие клавиши воспроизведения и остановки работают только в студии.";
            // 
            // PianoKeyboardPreview
            // 
            this.PianoKeyboardPreview.Anchor = ((System.Windows.Forms.AnchorStyles)((System.Windows.Forms.AnchorStyles.Top
                        | System.Windows.Forms.AnchorStyles.Left)
                        | System.Windows.Forms.AnchorStyles.Right));
            this.PianoKeyboardPreview.Location = new System.Drawing.Point(8, 350);
            this.PianoKeyboardPreview.Name = "PianoKeyboardPreview";
            this.PianoKeyboardPreview.Size = new System.Drawing.Size(684, 160);
            this.PianoKeyboardPreview.TabIndex = 4;
            this.PianoKeyboardPreview.Text = "pianoKeyboardControl1";
            // 
            // pianoModeLabel
            // 
            this.pianoModeLabel.AutoSize = false;
            this.pianoModeLabel.Anchor = ((System.Windows.Forms.AnchorStyles)((System.Windows.Forms.AnchorStyles.Top | System.Windows.Forms.AnchorStyles.Left)));
            this.pianoModeLabel.Location = new System.Drawing.Point(8, 516);
            this.pianoModeLabel.Name = "pianoModeLabel";
            this.pianoModeLabel.Size = new System.Drawing.Size(340, 60);
            this.pianoModeLabel.Text = "Локальный предпросмотр: нажмите «Прослушать» или «Стоп». Нажатия в игру не отправляются.";
            // 
            // pianoNotationLegendLabel
            // 
            this.pianoNotationLegendLabel.AutoSize = false;
            this.pianoNotationLegendLabel.Anchor = ((System.Windows.Forms.AnchorStyles)((((System.Windows.Forms.AnchorStyles.Top
                        | System.Windows.Forms.AnchorStyles.Left)
                        | System.Windows.Forms.AnchorStyles.Right)))); 
            this.pianoNotationLegendLabel.Location = new System.Drawing.Point(356, 516);
            this.pianoNotationLegendLabel.Name = "pianoNotationLegendLabel";
            this.pianoNotationLegendLabel.Size = new System.Drawing.Size(336, 60);
            this.pianoNotationLegendLabel.Text = "Программа нажимает клавиши автоматически. [В скобках] — аккорд: все эти клавиши, " +
                "неважно в каком порядке. «{» / «}» — переключение быстрой скорости, это не ноты. " +
                "«(» «)» и другие символы верхнего ряда — обычные (высокие) ноты, а не группировка.";
            // 
            // bpmLookupGroup
            // 
            this.bpmLookupGroup.Controls.Add(this.bpmLookupHintLabel);
            this.bpmLookupGroup.Controls.Add(this.BpmLookupStatusLabel);
            this.bpmLookupGroup.Controls.Add(this.FindBpmButton);
            this.bpmLookupGroup.Controls.Add(this.BpmLookupArtistBox);
            this.bpmLookupGroup.Controls.Add(this.bpmArtistLabel);
            this.bpmLookupGroup.Controls.Add(this.BpmLookupTitleBox);
            this.bpmLookupGroup.Controls.Add(this.bpmSongLabel);
            this.bpmLookupGroup.Location = new System.Drawing.Point(0, 480);
            this.bpmLookupGroup.Name = "bpmLookupGroup";
            this.bpmLookupGroup.Size = new System.Drawing.Size(560, 130);
            this.bpmLookupGroup.TabStop = false;
            this.bpmLookupGroup.Text = "Подбор темпа по названию (GetSongBPM)";
            this.toolTip1.SetToolTip(this.bpmLookupGroup, "Найти реальный BPM песни по названию/исполнителю и подставить его в " +
                "«Задержку на обычной/быстрой скорости» выше - независимо от импорта, просто по названию. Нужен ключ из группы выше.");
            // 
            // bpmSongLabel
            // 
            this.bpmSongLabel.AutoSize = true;
            this.bpmSongLabel.Location = new System.Drawing.Point(6, 25);
            this.bpmSongLabel.Name = "bpmSongLabel";
            this.bpmSongLabel.Size = new System.Drawing.Size(40, 13);
            this.bpmSongLabel.Text = "Песня:";
            // 
            // BpmLookupTitleBox
            // 
            this.BpmLookupTitleBox.Location = new System.Drawing.Point(70, 22);
            this.BpmLookupTitleBox.Name = "BpmLookupTitleBox";
            this.BpmLookupTitleBox.Size = new System.Drawing.Size(230, 20);
            // 
            // bpmArtistLabel
            // 
            this.bpmArtistLabel.AutoSize = true;
            this.bpmArtistLabel.Location = new System.Drawing.Point(6, 55);
            this.bpmArtistLabel.Name = "bpmArtistLabel";
            this.bpmArtistLabel.Size = new System.Drawing.Size(63, 13);
            this.bpmArtistLabel.Text = "Исполнитель:";
            // 
            // BpmLookupArtistBox
            // 
            this.BpmLookupArtistBox.Location = new System.Drawing.Point(70, 52);
            this.BpmLookupArtistBox.Name = "BpmLookupArtistBox";
            this.BpmLookupArtistBox.Size = new System.Drawing.Size(230, 20);
            // 
            // FindBpmButton
            // 
            this.FindBpmButton.Location = new System.Drawing.Point(310, 21);
            this.FindBpmButton.Name = "FindBpmButton";
            this.FindBpmButton.Size = new System.Drawing.Size(120, 23);
            this.FindBpmButton.Text = "Найти BPM";
            this.FindBpmButton.UseVisualStyleBackColor = true;
            this.FindBpmButton.Click += new System.EventHandler(this.FindBpmButton_Click);
            // 
            // BpmLookupStatusLabel
            // 
            this.BpmLookupStatusLabel.AutoSize = true;
            this.BpmLookupStatusLabel.Location = new System.Drawing.Point(310, 55);
            this.BpmLookupStatusLabel.Name = "BpmLookupStatusLabel";
            this.BpmLookupStatusLabel.Size = new System.Drawing.Size(0, 13);
            // 
            // bpmLookupHintLabel
            // 
            this.bpmLookupHintLabel.AutoSize = false;
            this.bpmLookupHintLabel.Location = new System.Drawing.Point(6, 85);
            this.bpmLookupHintLabel.Name = "bpmLookupHintLabel";
            this.bpmLookupHintLabel.Size = new System.Drawing.Size(548, 32);
            this.bpmLookupHintLabel.Text = "Подставляет найденный BPM в задержки выше — так же, как при импорте с virtualpiano.net. Нужен ключ из группы выше.";
            // 
            // GraphicalUserInterface
            // 
            this.AutoScaleDimensions = new System.Drawing.SizeF(96F, 96F);
            this.AutoScaleMode = System.Windows.Forms.AutoScaleMode.Dpi;
            this.MinimumSize = new System.Drawing.Size(680, 600);
            this.ClientSize = new System.Drawing.Size(700, 620);
            this.Controls.Add(this.tabControl1);
            this.Name = "GraphicalUserInterface";
            this.Text = "Tower Unite Instrument Autoplayer";
            this.tabControl1.ResumeLayout(false);
            this.MainTabPage.ResumeLayout(false);
            this.groupBox1.ResumeLayout(false);
            this.groupBox1.PerformLayout();
            this.SettingsTabPage.ResumeLayout(false);
            this.groupBox5.ResumeLayout(false);
            this.groupBox5.PerformLayout();
            ((System.ComponentModel.ISupportInitialize)(this.FastDelayBox)).EndInit();
            ((System.ComponentModel.ISupportInitialize)(this.NormalDelayBox)).EndInit();
            this.groupBox4.ResumeLayout(false);
            this.groupBox4.PerformLayout();
            this.CustomizeTabButton.ResumeLayout(false);
            this.groupBox3.ResumeLayout(false);
            this.groupBox3.PerformLayout();
            this.groupBox2.ResumeLayout(false);
            this.groupBox2.PerformLayout();
            ((System.ComponentModel.ISupportInitialize)(this.CustomDelayTimeBox)).EndInit();
            this.VirtualPianoTabPage.ResumeLayout(false);
            this.VirtualPianoTabPage.PerformLayout();
            ((System.ComponentModel.ISupportInitialize)(this.SpeedMultiplierBox)).EndInit();
            ((System.ComponentModel.ISupportInitialize)(this.SingleKeyHoldBox)).EndInit();
            ((System.ComponentModel.ISupportInitialize)(this.ChordDelayBox)).EndInit();
            ((System.ComponentModel.ISupportInitialize)(this.MaxNotesBox)).EndInit();
            ((System.ComponentModel.ISupportInitialize)(this.BurstGapBox)).EndInit();
            ((System.ComponentModel.ISupportInitialize)(this.MidiOctaveOffsetBox)).EndInit();
            ((System.ComponentModel.ISupportInitialize)(this.SongCoverPictureBox)).EndInit();
            ((System.ComponentModel.ISupportInitialize)(this.MainSongCoverPictureBox)).EndInit();
            this.vpGroupUrl.ResumeLayout(false);
            this.vpGroupUrl.PerformLayout();
            this.vpGroupPaste.ResumeLayout(false);
            this.vpGroupPaste.PerformLayout();
            this.vpGroupSearch.ResumeLayout(false);
            this.vpGroupSearch.PerformLayout();
            this.GenreTabPage.ResumeLayout(false);
            this.GenreTabPage.PerformLayout();
            this.genreSelectGroup.ResumeLayout(false);
            this.genreSelectGroup.PerformLayout();
            this.genreArtistGroup.ResumeLayout(false);
            this.genreSongGroup.ResumeLayout(false);
            this.ResumeLayout(false);

        }

        #endregion

        private System.Windows.Forms.TabControl tabControl1;
        private System.Windows.Forms.TabPage MainTabPage;
        private System.Windows.Forms.TabPage SettingsTabPage;
        private System.Windows.Forms.TabPage CustomizeTabButton;
        private System.Windows.Forms.GroupBox groupBox1;
        private System.Windows.Forms.PictureBox MainSongCoverPictureBox;
        private System.Windows.Forms.Label MainSongMetaLabel;
        private System.Windows.Forms.Label VersionLabel;
        private System.Windows.Forms.Button SaveButton;
        private System.Windows.Forms.Button LoadButton;
        private System.Windows.Forms.Button StopButton;
        private System.Windows.Forms.Button PlayButton;
        private NotationEditor NoteTextBox;
        private System.Windows.Forms.GroupBox groupBox2;
        private System.Windows.Forms.GroupBox groupBox3;
        private System.Windows.Forms.Label label2;
        private System.Windows.Forms.NumericUpDown CustomDelayTimeBox;
        private System.Windows.Forms.Label label1;
        private System.Windows.Forms.TextBox CustomDelayCharacterBox;
        private System.Windows.Forms.Button AddDelayButton;
        private System.Windows.Forms.ListBox DelayListBox;
        private System.Windows.Forms.Button RemoveDelayButton;
        private System.Windows.Forms.Button ClearNotesButton;
        private System.Windows.Forms.CheckBox LoopCheckBox;
        private System.Windows.Forms.GroupBox groupBox4;
        private System.Windows.Forms.TextBox StopKeyTextBox;
        private System.Windows.Forms.TextBox StartKeyTextBox;
        private System.Windows.Forms.Label StopKeyLabel;
        private System.Windows.Forms.Label StartKeyLabel;
        private System.Windows.Forms.GroupBox groupBox5;
        private System.Windows.Forms.Label getSongBpmLabel;
        private System.Windows.Forms.TextBox GetSongBpmApiKeyBox;
        private System.Windows.Forms.Label ApiKeyStatusLabel;
        private System.Windows.Forms.Button CheckApiKeyButton;
        private System.Windows.Forms.Button LowerTempoButton;
        private System.Windows.Forms.Button RaiseTempoButton;
        private System.Windows.Forms.CheckBox ApplyTempoToCustomizationCheckBox;
        private System.Windows.Forms.Button CustomDelayLowerTempoButton;
        private System.Windows.Forms.Button CustomDelayRaiseTempoButton;
        private System.Windows.Forms.GroupBox getSongBpmRegGroup;
        private System.Windows.Forms.GroupBox timingGroupBox;
        private System.Windows.Forms.Label singleKeyHoldLabel;
        private System.Windows.Forms.NumericUpDown SingleKeyHoldBox;
        private System.Windows.Forms.Label chordDelayLabel;
        private System.Windows.Forms.NumericUpDown ChordDelayBox;
        private System.Windows.Forms.Label maxNotesLabel;
        private System.Windows.Forms.NumericUpDown MaxNotesBox;
        private System.Windows.Forms.Label burstGapLabel;
        private System.Windows.Forms.NumericUpDown BurstGapBox;
        private System.Windows.Forms.Button OpenGetSongBpmSiteButton;
        private System.Windows.Forms.Label websiteUrlHintLabel;
        private System.Windows.Forms.TextBox WebsiteUrlBox;
        private System.Windows.Forms.Button CopyWebsiteUrlButton;
        private System.Windows.Forms.Label backlinkUrlHintLabel;
        private System.Windows.Forms.TextBox BacklinkUrlBox;
        private System.Windows.Forms.Button CopyBacklinkUrlButton;
        private System.Windows.Forms.Label label3;
        private System.Windows.Forms.Label label4;
        private System.Windows.Forms.Label label5;
        private System.Windows.Forms.NumericUpDown FastDelayBox;
        private System.Windows.Forms.Label label6;
        private System.Windows.Forms.NumericUpDown NormalDelayBox;
        private System.Windows.Forms.GroupBox bpmLookupGroup;
        private System.Windows.Forms.Label bpmSongLabel;
        private System.Windows.Forms.TextBox BpmLookupTitleBox;
        private System.Windows.Forms.Label bpmArtistLabel;
        private System.Windows.Forms.TextBox BpmLookupArtistBox;
        private System.Windows.Forms.Button FindBpmButton;
        private System.Windows.Forms.Label BpmLookupStatusLabel;
        private System.Windows.Forms.Label bpmLookupHintLabel;
        private System.Windows.Forms.Button RemoveAllDelayButton;
        private System.Windows.Forms.TextBox CustomNoteNewCharacterBox;
        private System.Windows.Forms.Button RemoveAllNotesButton;
        private System.Windows.Forms.ListBox CustomNoteListBox;
        private System.Windows.Forms.Button RemoveNoteButton;
        private System.Windows.Forms.Button AddNoteButton;
        private System.Windows.Forms.Label label7;
        private System.Windows.Forms.TextBox CustomNoteCharacterBox;
        private System.Windows.Forms.Label label8;
        private System.Windows.Forms.Label ErrorLabel;
        private System.Windows.Forms.TabPage VirtualPianoTabPage;
        private System.Windows.Forms.GroupBox vpGroupSearch;
        private System.Windows.Forms.Label vpSearchLabel;
        private System.Windows.Forms.TextBox VPSearchTextBox;
        private System.Windows.Forms.Button VPSearchButton;
        private System.Windows.Forms.ListBox VPResultsListBox;
        private System.Windows.Forms.Button VPLoadSelectedButton;
        private System.Windows.Forms.GroupBox vpGroupUrl;
        private System.Windows.Forms.Label vpUrlLabel;
        private System.Windows.Forms.TextBox VPUrlTextBox;
        private System.Windows.Forms.Button VPLoadUrlButton;
        private System.Windows.Forms.CheckBox VPAppendCheckBox;
        private System.Windows.Forms.Button VPImportMidiButton;
        private System.Windows.Forms.NumericUpDown MidiOctaveOffsetBox;
        private System.Windows.Forms.ToolTip toolTip1;
        private System.Windows.Forms.Label VPStatusLabel;
        private System.Windows.Forms.Button AuthorSiteButton;
        private System.Windows.Forms.Label SpeedMultiplierLabel;
        private System.Windows.Forms.NumericUpDown SpeedMultiplierBox;
        private System.Windows.Forms.GroupBox vpGroupPaste;
        private System.Windows.Forms.TextBox VPPasteTextBox;
        private System.Windows.Forms.Label pasteDifficultyLabel;
        private System.Windows.Forms.ComboBox VPPasteDifficultyBox;
        private System.Windows.Forms.Button VPPasteLoadButton;
        private System.Windows.Forms.TabPage GenreTabPage;
        private System.Windows.Forms.TabPage NotesTabPage;
        private System.Windows.Forms.Label notesTitleLabel;
        private System.Windows.Forms.Label site1NameLabel;
        private System.Windows.Forms.Label site1DescLabel;
        private System.Windows.Forms.Button OpenVpSiteButton;
        private System.Windows.Forms.Label site2NameLabel;
        private System.Windows.Forms.Label site2DescLabel;
        private System.Windows.Forms.Button OpenForumSiteButton;
        private System.Windows.Forms.Label site3NameLabel;
        private System.Windows.Forms.Label site3DescLabel;
        private System.Windows.Forms.Button OpenTrelloSiteButton;
        private System.Windows.Forms.TabPage MidiFilesTabPage;
        private System.Windows.Forms.Label midiFilesTitleLabel;
        private System.Windows.Forms.Label midiSite1NameLabel;
        private System.Windows.Forms.Label midiSite1DescLabel;
        private System.Windows.Forms.Button OpenMidiFindSiteButton;
        private System.Windows.Forms.Label midiSite2NameLabel;
        private System.Windows.Forms.Label midiSite2DescLabel;
        private System.Windows.Forms.Button OpenBitMidiSiteButton;
        private System.Windows.Forms.Label midiSite3NameLabel;
        private System.Windows.Forms.Label midiSite3DescLabel;
        private System.Windows.Forms.Button OpenOnlineSequencerSiteButton;
        private System.Windows.Forms.TabPage PianoOnlineTabPage;
        private System.Windows.Forms.Label pianoOnlineTitleLabel;
        private NotationEditor PianoOnlineNoteTextBox;
        private System.Windows.Forms.Button PianoOnlineStartButton;
        private System.Windows.Forms.Button PianoOnlineStopButton;
        private System.Windows.Forms.Label pianoOnlineHotkeyLabel;
        private Tower_Unite_Instrument_Autoplayer.GUI.PianoKeyboardControl PianoKeyboardPreview;
        private System.Windows.Forms.Label pianoModeLabel;
        private System.Windows.Forms.Label pianoNotationLegendLabel;
        private System.Windows.Forms.GroupBox genreSelectGroup;
        private System.Windows.Forms.Label genreLabel;
        private System.Windows.Forms.ComboBox GenreComboBox;
        private System.Windows.Forms.Button LoadGenreButton;
        private System.Windows.Forms.GroupBox genreArtistGroup;
        private System.Windows.Forms.ListBox ArtistListBox;
        private System.Windows.Forms.GroupBox genreSongGroup;
        private System.Windows.Forms.ListBox GenreSongListBox;
        private System.Windows.Forms.CheckBox GenreAppendCheckBox;
        private System.Windows.Forms.Button LoadGenreSongButton;
        private System.Windows.Forms.Label GenreStatusLabel;
        private System.Windows.Forms.PictureBox SongCoverPictureBox;
        private System.Windows.Forms.Label SongMetaLabel;
        private System.Windows.Forms.Button PlaySelectionButton;
        private System.Windows.Forms.Button SaveToPlaylistButton;
        private System.Windows.Forms.Button PlayPlaylistButton;
        private System.Windows.Forms.Label PlaylistStatusLabel;
        private System.Windows.Forms.Label PlaylistSongsLabel;
        private System.Windows.Forms.ListBox PlaylistSongsListBox;
    }
}

