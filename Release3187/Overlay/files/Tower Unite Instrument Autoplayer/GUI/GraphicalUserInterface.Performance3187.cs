using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Utilities;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private string PerformanceProfilePath3187 { get { return Path.Combine(WorkbenchFolder, "neon-performance3187.json"); } }
        private PerformanceSkillRecord3187 ReadPerformanceProfile3187()
        {
            try
            {
                string path = PerformanceProfilePath3187;
                if (!File.Exists(path) || new FileInfo(path).Length > 128 * 1024) return null;
                var record = new JavaScriptSerializer { MaxJsonLength = 128 * 1024 }.Deserialize<PerformanceSkillRecord3187>(File.ReadAllText(path));
                if (record == null) return null;
                record.Build(PerformanceTimeline3187.LayoutIdentity); return record;
            }
            catch (Exception e) when (e is IOException || e is UnauthorizedAccessException || e is ArgumentException ||
                e is InvalidOperationException || e is FormatException)
            { return null; }
        }
        private void WritePerformanceProfile3187(PerformanceSkillRecord3187 record)
        {
            record.Build(PerformanceTimeline3187.LayoutIdentity);
            string path = PerformanceProfilePath3187;
            Directory.CreateDirectory(WorkbenchFolder);
            string temporary = path + "." + Guid.NewGuid().ToString("N") + ".new";
            try
            {
                File.WriteAllText(temporary, new JavaScriptSerializer().Serialize(record));
                if (File.Exists(path)) File.Replace(temporary,path,null); else File.Move(temporary,path);
            }
            finally { if (File.Exists(temporary)) File.Delete(temporary); }
        }
        private static string SkillText3187(PerformanceSkillRecord3187 record)
        {
            return record == null ? "Пока используется начальный профиль. Пройдите тест, чтобы уточнить сложность."
                : "Измеренный профиль: " + record.NotesPerSecond.ToString("0.#") + " нот/с · до " + record.ChordKeys +
                " клавиш в проверенных сочетаниях.\r\nПопадания: " + record.Correct + "/" + record.Total +
                " · лишних: " + record.Wrong + " · смещение: " + record.TimingOffsetMs.ToString("+0;-0;0") +
                " мс · разброс: " + record.TimingSpreadMs.ToString("0") + " мс.\r\nПри смене клавиатуры или раскладки пройдите тест снова.";
        }

        private static string MidiSourceText3187(MidiSourceReport3187 source,bool overview=false)
        {
            if(source==null||!source.Available)return "Исходный MIDI-поток отсутствует. Анализируется сохранённая клавиатурная партия.";
            var n=source.Overall;
            var text=new System.Text.StringBuilder("Сохранённый MIDI-поток до клавиатурной проекции\r\n");
            if(overview)
                return text.Append("Атак: ").Append(n.Attacks).Append(" · Дорожки/каналы: ").Append(source.Parts.Length)
                    .Append(" · ноты вне диапазона: ").Append(n.OutsideRange).Append(" · канал 10: ").Append(source.ChannelTenAttacks).ToString();
            text.Append("Атак: ").Append(n.Attacks).Append(" · пик/с: ").Append(n.PeakRate)
                .Append(" · группа (12 мс): ").Append(n.PeakGroup).Append(" · одновременно незакрытых атак: ").Append(n.PeakOpen)
                .Append("\r\nДорожки/каналы: ").Append(source.Parts.Length).Append(" · ноты вне диапазона: ").Append(n.OutsideRange)
                .Append(" · канал 10: ").Append(source.ChannelTenAttacks)
                .Append(" · быстрые повторы: ").Append(n.FastRepeats)
                .Append("\r\nРазрывы атак ≥1,2 с: ").Append(n.AttackBreaks).Append(" · сообщения педали CC64: ").Append(source.PedalMessages);
            if(source.UnmatchedReleases!=0||n.Unclosed!=0)
                text.Append("\r\nНепарные отпускания: ").Append(source.UnmatchedReleases).Append(" · незакрытые атаки: ").Append(n.Unclosed);
            foreach(var part in source.Parts.Take(6))
            {
                text.Append("\r\n  Дорожка ").Append(part.Track<0?"без номера":part.Track.ToString())
                    .Append(" / канал ").Append(part.Channel+1).Append(": ").Append(part.Attacks)
                    .Append(" нот · пик/с ").Append(part.PeakRate).Append(" · группа ").Append(part.PeakGroup)
                    .Append(" · диапазон ").Append(part.Low).Append("–").Append(part.High);
                if(source.MelodyCandidates.Contains(part))text.Append(" · кандидат мелодии (эвристика)");
            }
            if(source.Parts.Length>6)text.Append("\r\n  Остальных сочетаний дорожек/каналов: ").Append(source.Parts.Length-6);
            text.Append("\r\nЭти показатели относятся к сохранённым MIDI-сообщениям. Не восстанавливают BPM или исходную карту темпа; не заменяют клавиатурную партию.");
            return text.ToString();
        }

        private static string GamePlanText3187(GameAssistKeyboardPlan3187 plan,GameAssistAdaptivePlan3187 adaptive=null)
        {
            if(adaptive!=null)
            {
                if(adaptive.Ready)return "Игровой план: все "+adaptive.CheckedVariants+" вариантов безопасных фраз прошли статическую проверку. "+
                    "Гарантированные минимальные партии: ваши "+adaptive.MinimumUserNotes+", программы "+adaptive.MinimumProgramNotes+
                    ". Смена только будущих фраз; приём конкретной игрой требует проверки.";
                return "Игровой план: адаптивный запуск заблокирован. "+adaptive.Reason+
                    (adaptive.Failure==null?"":" Фраза "+(adaptive.FailedPhrase+1)+", уровень "+(adaptive.FailedTier+1)+". "+
                        GamePlanText3187(adaptive.Failure));
            }
            if(plan==null)return "Игровой план: адаптивная проверка не выполнена.";
            if(plan.TooLarge)return "Игровой план: превышен предел предварительной проверки; локальное исполнение не ограничено этим пределом.";
            if(plan.Ready)return "Игровой план: статическая проверка пройдена, переходов автоматики "+plan.Edges.Length+
                ". Приём конкретной игрой требует отдельной проверки.";
            return "Игровой план: несовместим с консервативной клавиатурной схемой. Недоступные ноты "+
                plan.Unsupported+" · слишком короткие удержания "+plan.ShortHolds+" · конфликты клавиш "+plan.KeyConflicts+
                " · конфликты Shift "+plan.ShiftConflicts+"."+
                (plan.UserNotes==0||plan.ProgramNotes==0?" Требуются обе партии.":"");
        }

        private PerformanceSongAnalysis3187 performanceAnalysisCache3187;
        private bool performanceSetupOpening3187;
        private bool performanceGameModal3187;
        private Task ShowPerformanceSetup3187Async()
        { return ShowPerformanceSetupForOrder3187Async(studioShortcutOrder3123.CaptureStart()); }

        private async Task ShowPerformanceSetupForOrder3187Async(long acceptedStart,bool gameAnalysisOnly=false)
        {
            if (performanceSetupOpening3187 || isClosing || IsDisposed || !Enabled || IsAnythingPlaying() ||
                IsDocumentBusy() || !studioShortcutOrder3123.IsCurrent(acceptedStart) || PlaybackWindows.ForegroundWindow != Handle) return;
            performanceSetupOpening3187 = true;
            try
            {
                if (!await FlushEditorAsync() || isClosing || IsDisposed || !Enabled || IsAnythingPlaying() ||
                    IsDocumentBusy() || !studioShortcutOrder3123.IsCurrent(acceptedStart) || PlaybackWindows.ForegroundWindow != Handle) return;
                await OpenPerformanceSetup3187Async(acceptedStart,gameAnalysisOnly);
            }
            finally { performanceSetupOpening3187 = false; if (!IsDisposed && !isClosing) RefreshNeonPlayback3180(); }
        }

        // The analyzed plan, not an ordinary automatic player, owns this local
        // rehearsal. A Stop overtaking editor preparation invalidates the start.
        private async Task OpenPerformanceSetup3187Async(long acceptedStart,bool gameAnalysisOnly)
        {
            SongDocument snapshot = null; long revision = -1;
            if (Autoplayer.HasPlayableSong) snapshot = Autoplayer.CaptureImportSnapshot(out revision);
            var record = ReadPerformanceProfile3187();
            IntPtr gameTarget=gameAnalysisOnly&&IsSelectedKeyboardTargetValid()?selectedKeyboardTarget:IntPtr.Zero;
            uint gameProcess=gameTarget==IntPtr.Zero?0:selectedKeyboardTargetProcess;
            using (var dialog = new Form { Name = "PerformanceSetup3187", Text = gameAnalysisOnly ? "Neon Assist · анализ для игры" : "Neon Assist · профиль и анализ",
                StartPosition = FormStartPosition.CenterParent, ShowInTaskbar = false, MinimizeBox = false,
                MaximizeBox = true, AutoScaleMode = AutoScaleMode.Font, Font = Font,
                ClientSize = new Size(980, 620), MinimumSize = new Size(620, 420), Icon = Icon })
            using (var lifetime = CancellationTokenSource.CreateLinkedTokenSource(lifetimeCancellation.Token))
            {
                var root = new TableLayoutPanel { Dock = DockStyle.Fill, AutoSize = false, GrowStyle = TableLayoutPanelGrowStyle.FixedSize, ColumnCount = 1, RowCount = 7, Padding = new Padding(18) };
                root.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
                root.RowStyles.Add(new RowStyle(SizeType.AutoSize)); root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
                root.RowStyles.Add(new RowStyle(SizeType.AutoSize)); root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
                root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
                root.RowStyles.Add(new RowStyle(SizeType.Percent,100)); root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
                var title = new Label { Text = "Neon Assist  /  Профиль и анализ", AutoSize = true, Margin = new Padding(4,4,4,8) };
                StudioTheme.Heading(title,true);
                var profile = new Label { Name = "PerformanceProfile3187", Text = SkillText3187(record), Dock = DockStyle.Fill, AutoSize = true, MaximumSize = new Size(590,0) };
                var test = NeonButton3180("PerformanceRetest3187",record == null ? "Пройти тест навыков" : "Повторить тест навыков"); test.AutoSize = true;
                var select = new FlowLayoutPanel { AutoSize = true, Dock = DockStyle.Fill, WrapContents = true };
                select.Controls.Add(new Label { Text = "Сложность", AutoSize = true, Margin = new Padding(4,9,4,4) });
                var level = new StudioComboBox { Name = "PerformanceLevel3187", DropDownStyle = ComboBoxStyle.DropDownList, Width = 200 };
                level.Items.AddRange(new object[] {"Новичок","Лёгкий","Средний","Сложный","Эксперт","Адаптивный"});
                level.SelectedIndex = 2; select.Controls.Add(level);
                int[] tempos = {100,85,70,50};
                var tempo = gameAnalysisOnly ? null : new StudioComboBox { Name = "PerformanceTrainingTempo3187", DropDownStyle = ComboBoxStyle.DropDownList, Width = 120 };
                if(!gameAnalysisOnly)
                {
                    var tempoGroup=new FlowLayoutPanel {AutoSize=true,AutoSizeMode=AutoSizeMode.GrowAndShrink,WrapContents=false,Margin=Padding.Empty};
                    tempoGroup.Controls.Add(new Label { Text = "Темп", AutoSize = true, Margin = new Padding(4,9,4,4) });
                    tempo.Items.AddRange(tempos.Select(p=>(object)(p+"%")).ToArray());
                    tempo.SelectedIndex=0;tempoGroup.Controls.Add(tempo);select.Controls.Add(tempoGroup);
                }
                Func<int> currentTempo=()=>gameAnalysisOnly?100:tempos[Math.Max(0,tempo.SelectedIndex)];
                var refresh = NeonButton3180("PerformanceAnalyze3187","Пересчитать"); refresh.AutoSize = true; select.Controls.Add(refresh);
                var reportTabs = new StudioSegment3180("Обзор","Исходный MIDI","Условия запуска")
                {Name="PerformanceReportTabs3187",Dock=DockStyle.Fill,Height=44,Margin=new Padding(0,6,0,6),AccessibleName="Раздел отчёта Neon Assist"};
                var detail = new TextBox { Name = "PerformanceAnalysis3187", Dock = DockStyle.Fill, Multiline = true,
                    WordWrap = true, ReadOnly = true, ScrollBars = ScrollBars.Vertical, Margin=Padding.Empty };
                StudioTheme.Prose(detail);
                var reportSurface=new StudioNeonSurface3180{Dock=DockStyle.Fill,Padding=new Padding(14),Margin=new Padding(0,0,0,8)};
                reportSurface.Controls.Add(detail);
                string[] pages={"Подготовка анализа…","Подготовка анализа…","Подготовка анализа…"};
                Action showPage=()=>{detail.Text=pages[reportTabs.SelectedIndex];detail.Select(0,0);detail.ScrollToCaret();};
                Action<string> showStatus=message=>{pages=new[]{message,message,message};showPage();};
                reportTabs.SelectionChanged+=(s,e)=>showPage();
                var close = NeonButton3180("PerformanceClose3187","Закрыть"); close.AutoSize = true; close.DialogResult = DialogResult.Cancel;
                var play = NeonButton3180("PerformancePlayLocal3187",gameAnalysisOnly ? "Совместная игра · в игре" : "Совместная игра · на ПК"); play.AutoSize = true; play.Enabled = false;
                var history = NeonButton3180("PerformanceHistoryOpen3187","Результаты"); history.AutoSize = true;
                var historyStore = new PerformanceHistoryStore3187(WorkbenchFolder);
                var footer = new FlowLayoutPanel { Dock = DockStyle.Fill, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, FlowDirection = FlowDirection.LeftToRight, WrapContents = true };
                footer.Controls.AddRange(new Control[] { play,history,close });
                history.Click += async (s,e) =>
                {
                    history.Enabled = false;
                    try
                    {
                        var saved = await Task.Run(() => historyStore.Load(),lifetime.Token);
                        if (!dialog.IsDisposed && !lifetime.IsCancellationRequested)
                            using (var results = new PerformanceHistoryForm3187(saved,Font)) results.ShowDialog(dialog);
                    }
                    catch (OperationCanceledException) { }
                    catch (Exception error) when (error is IOException || error is UnauthorizedAccessException || error is InvalidDataException)
                    { if (!dialog.IsDisposed) MessageBox.Show(dialog,error.Message,"Результаты",MessageBoxButtons.OK,MessageBoxIcon.Warning); }
                    finally { if (!dialog.IsDisposed) history.Enabled = true; }
                };
                var profileActions=new FlowLayoutPanel {AutoSize=true,AutoSizeMode=AutoSizeMode.GrowAndShrink,Dock=DockStyle.Fill,Margin=Padding.Empty};
                profileActions.Controls.Add(test);
                root.Controls.Add(title,0,0); root.Controls.Add(profile,0,1); root.Controls.Add(profileActions,0,2);
                root.Controls.Add(select,0,3); root.Controls.Add(reportTabs,0,4);
                root.Controls.Add(reportSurface,0,5); root.Controls.Add(footer,0,6);
                dialog.Controls.Add(root); dialog.CancelButton = close;
                Action fitProfile = () =>
                {
                    int width=Math.Max(120,root.ClientSize.Width-root.Padding.Horizontal-12);
                    title.MaximumSize=new Size(width,0);profile.MaximumSize=new Size(width,0);
                    // The title bar already identifies the dialog on a short screen.
                    float scale=StudioTheme.DpiScale(root);
                    bool compact=root.ClientSize.Height<StudioVisuals312.Scale(375,scale);
                    title.Visible=root.ClientSize.Height>=StudioVisuals312.Scale(430,scale);
                    profile.Visible=!compact;
                    // Group both actions on a single row when space is constrained.
                    var targetRow=compact?profileActions:select;
                    if(refresh.Parent!=targetRow)targetRow.Controls.Add(refresh);
                };
                root.ClientSizeChanged+=(s,e)=>fitProfile();fitProfile();
                StudioTheme.Apply(dialog); StudioTheme.Primary(play);
                PerformanceDialog3187.FitChoice(level);
                if(!gameAnalysisOnly)PerformanceDialog3187.FitChoice(tempo);
                PerformanceDialog3187.FitToScreen(dialog,this);
                reportTabs.Height=Math.Max(38,StudioVisuals312.Scale(38,StudioTheme.DpiScale(dialog)));
                int generation = 0;
                PerformanceSongAnalysis3187 localAnalysis = null;
                PerformanceAssignment3187[] acceptedChart = null;
                PerformanceProfile3187 acceptedProfile = null;
                PerformanceChartIdentity3187 acceptedIdentity = null;
                AdaptivePerformancePlan3187 acceptedAdaptive = null;
                GameAssistKeyboardPlan3187 acceptedGame = null;
                GameAssistAdaptivePlan3187 acceptedGameAdaptive = null;
                int acceptedLevel = -1, acceptedTempo = -1;
                CancellationTokenSource pending = null;
                Func<Task> analyze = async () =>
                {
                    int current = ++generation;
                    pending?.Cancel();
                    acceptedChart = null; acceptedProfile = null; acceptedIdentity = null; acceptedAdaptive = null; acceptedGame = null; acceptedGameAdaptive = null; acceptedLevel = -1; acceptedTempo = -1; play.Enabled = false;
                    if (snapshot == null) { showStatus("Загрузите композицию, чтобы увидеть распределение партии. Тест навыков доступен без композиции."); return; }
                    var cancellation = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
                    pending = cancellation; CancellationToken token = cancellation.Token;
                    showStatus("Анализ подготовленной партии…");
                    var selected = (PerformanceLevel3187)Math.Max(0,level.SelectedIndex);
                    int selectedTempo = currentTempo();
                    var currentProfile = record == null ? PerformanceProfile3187.Conservative() : record.Build(PerformanceTimeline3187.LayoutIdentity);
                    try
                    {
                        var analysis=localAnalysis??performanceAnalysisCache3187;
                        if(analysis==null||analysis.Revision!=revision)
                            analysis=await Task.Run(()=>PerformanceSongAnalysis3187.Build(snapshot,revision,token),token);
                        if(token.IsCancellationRequested||dialog.IsDisposed||current!=generation)return;
                        if(Autoplayer.CurrentDocumentRevision!=revision)
                        {showStatus("Композиция изменилась. Откройте анализ снова.");return;}
                        localAnalysis=analysis;performanceAnalysisCache3187=analysis;
                        var report = await Task.Run(() =>
                        {
                            // Recompute density and partition at the chosen real
                            // practice time scale, not merely slow the display.
                            var local=PerformanceTrainingTempo3187.Scale(analysis.Notes,selectedTempo,token);
                            var difficulty = selectedTempo==100?analysis.Difficulty:PerformancePlanner3187.Analyze(local,token);
                            var adaptivePlan = selected==PerformanceLevel3187.Adaptive
                                ? AdaptivePerformancePlan3187.Create(local,currentProfile,token) : null;
                            var assignment = adaptivePlan==null ? PerformancePlanner3187.Plan(local,currentProfile,selected,token) : adaptivePlan.InitialChart;
                            int user = assignment.Count(a => a.Owner == NoteOwner3187.User), program = assignment.Count(a => a.Owner == NoteOwner3187.Program);
                            int unavailable = assignment.Length-user-program;
                            var identity = selected != PerformanceLevel3187.Adaptive && user>0 && program>0 && unavailable==0
                                ? PerformanceChartIdentity3187.Create(assignment,(int)selected,currentProfile.TimingOffsetMs,token) : null;
                            var gamePlan = adaptivePlan==null&&selectedTempo==100 ? GameAssistKeyboardPlan3187.Build(assignment,currentProfile.TimingOffsetMs,token) : null;
                            var adaptiveGame=adaptivePlan==null||!gameAnalysisOnly?null:
                                GameAssistAdaptivePlan3187.Build(adaptivePlan,currentProfile.TimingOffsetMs,token);
                            return new { Difficulty = difficulty, Assignment = assignment, Identity = identity, Adaptive = adaptivePlan, Game = gamePlan, AdaptiveGame=adaptiveGame, User = user, Program = program, Unavailable = unavailable };
                        },token);
                        if (token.IsCancellationRequested || dialog.IsDisposed || current != generation) return;
                        if (Autoplayer.CurrentDocumentRevision != revision)
                        { detail.Text = "Композиция изменилась. Откройте анализ снова."; return; }
                        acceptedChart = report.Assignment; acceptedProfile = currentProfile; acceptedIdentity = report.Identity; acceptedLevel = (int)selected; acceptedTempo = selectedTempo;
                        acceptedAdaptive=report.Adaptive;
                        acceptedGame=report.Game;acceptedGameAdaptive=report.AdaptiveGame;
                        play.Enabled=gameAnalysisOnly
                            ? gameTarget!=IntPtr.Zero&&gkh.IsInstalled&&
                                (report.Game!=null&&report.Game.Ready||report.AdaptiveGame!=null&&report.AdaptiveGame.Ready)
                            : acceptedIdentity!=null||acceptedAdaptive!=null&&report.User>0&&report.Program>0&&report.Unavailable==0;
                        string launchPlan = selectedTempo==100?GamePlanText3187(report.Game,report.AdaptiveGame):
                            "Тренировочный темп применяется только к локальному пианино; игровой план не меняется.";
                        string destination = gameAnalysisOnly ? (gameTarget==IntPtr.Zero
                            ? "Сначала выберите окно игры в главной панели."
                            : "Цель зафиксирована. После открытия сеанса перейдите в выбранное окно и нажмите "+pauseKey+".")
                            : "Игра на ПК.";
                        string adaptiveText=report.Adaptive==null ? "" : "\r\nАдаптивный: старт со среднего уровня, безопасных фраз "+report.Adaptive.Phrases.Length+
                            ". Показанные ноты не меняются. Доли — стартовый план; результат без рейтинга."+
                            (report.Adaptive.Phrases.Length==1 ? " Нет достаточных пауз для смены сложности." : "");
                        string warning=(report.User==0||report.Program==0?"\r\nНужны обе партии: выберите другую сложность или композицию.":"")+
                            (report.Unavailable>0?"\r\nЕсть недоступные ноты: запуск заблокирован.":"")+
                            (snapshot.KeyboardSkippedNoteCount>0?"\r\nИсключено при исходном преобразовании MIDI: "+snapshot.KeyboardSkippedNoteCount+".":"");
                        string compatibility=selectedTempo==100
                            ? "Игровой план: "+((report.Game!=null&&report.Game.Ready||report.AdaptiveGame!=null&&report.AdaptiveGame.Ready)
                                ?"проверка пройдена.":"см. условия запуска.")
                            : "Тренировка только на ПК.";
                        pages=new[]{
                            "Ваша партия: "+report.User+"  ·  Программа: "+report.Program+"  ·  Недоступно: "+report.Unavailable+
                            "  ·  Ваша доля: "+(report.Difficulty.NoteCount==0?0:100.0*report.User/report.Difficulty.NoteCount).ToString("0.#")+"%"+
                            "\r\nТемп исполнения: "+selectedTempo+"%"+(selectedTempo==100?"":" · тренировка без рейтинга")+
                            "\r\nВсего нот: "+report.Difficulty.NoteCount+" · пик: "+report.Difficulty.PeakPerSecond+" нот/с · аккорд: "+report.Difficulty.PeakChord+
                            "\r\nБыстрые повторы: "+report.Difficulty.FastRepeats+" · смены модификаторов: "+report.Difficulty.ModifierTransitions+
                            "\r\n"+compatibility+" "+destination+warning+"\r\n\r\n"+MidiSourceText3187(analysis.Source,true),
                            MidiSourceText3187(analysis.Source)+"\r\n\r\nПодготовленная партия: "+report.Difficulty.NoteCount+
                            " нот; исключено при исходном преобразовании: "+snapshot.KeyboardSkippedNoteCount+".",
                            "УСЛОВИЯ ЗАПУСКА\r\n\r\n"+launchPlan+"\r\n\r\n"+destination+adaptiveText+warning+
                            "\r\n\r\n"+SkillText3187(record)+"\r\n\r\nИсходный MIDI остаётся неизменным."
                        };
                        showPage();
                    }
                    catch (OperationCanceledException) { }
                    catch (Exception error)
                    { if (!dialog.IsDisposed && current == generation) showStatus("Не удалось проанализировать партию: " + error.Message); }
                    finally { if (ReferenceEquals(pending,cancellation)) pending = null; cancellation.Dispose(); }
                };
                test.Click += async (s,e) =>
                {
                    if (!gkh.IsInstalled) { MessageBox.Show(dialog,"Физическая клавиатура недоступна для измерения.","Neon Assist",MessageBoxButtons.OK,MessageBoxIcon.Warning); return; }
                    using (var calibration = new PerformanceCalibrationForm3187(gkh,Font,() => PlaybackWindows.ForegroundWindow))
                    {
                        if (calibration.ShowDialog(dialog) != DialogResult.OK || calibration.Result == null) return;
                        try { WritePerformanceProfile3187(calibration.Result); record = calibration.Result; profile.Text = SkillText3187(record); test.Text = "Повторить тест навыков"; await analyze(); }
                        catch (Exception error) when (error is IOException || error is UnauthorizedAccessException || error is ArgumentException)
                        { MessageBox.Show(dialog,"Профиль не сохранён. Предыдущий профиль оставлен без изменений.\r\n" + error.Message,"Neon Assist",MessageBoxButtons.OK,MessageBoxIcon.Warning); }
                    }
                };
                play.Click += (s,e) =>
                {
                    if (acceptedChart == null || acceptedProfile == null || (acceptedIdentity == null && acceptedAdaptive==null) || acceptedLevel != level.SelectedIndex || acceptedTempo != currentTempo() ||
                        !gkh.IsInstalled || !studioShortcutOrder3123.IsCurrent(acceptedStart) ||
                        isClosing || IsDisposed || IsAnythingPlaying() || Autoplayer.CurrentDocumentRevision != revision) return;
                    if (snapshot.KeyboardSkippedNoteCount > 0 &&
                        MessageBox.Show(dialog,"При исходном преобразовании MIDI были исключены ноты: " + snapshot.KeyboardSkippedNoteCount +
                            ". Играть только подготовленную партию? Исходный MIDI не изменится.","Neon Assist",
                            MessageBoxButtons.YesNo,MessageBoxIcon.Warning) != DialogResult.Yes) return;
                    if(gameAnalysisOnly)
                    {
                        if((acceptedAdaptive==null?(acceptedGame==null||!acceptedGame.Ready):
                            (acceptedGameAdaptive==null||!acceptedGameAdaptive.Ready))||
                            gameTarget==IntPtr.Zero||!IsSelectedKeyboardTargetValid()||selectedKeyboardTarget!=gameTarget||
                            selectedKeyboardTargetProcess!=gameProcess||gameProcess==PlaybackWindows.CurrentProcessId)return;
                        var target=new PianoManualOverlayTarget31710(gameTarget);
                        if(target.ProcessId!=gameProcess||target.ThreadId==0)return;
                        performanceGameModal3187=true;
                        try
                        {
                            using(var game=new PerformanceGameForm3187(gkh,Autoplayer.KeyboardSink,target,acceptedChart,
                                acceptedProfile.TimingOffsetMs,string.IsNullOrWhiteSpace(lastLoadedSongTitle)?"Текущая композиция":lastLoadedSongTitle,
                                level.SelectedItem.ToString(),pauseKey,stopKey,manualOverlaySettings31710,Font,lifetime.Token,null,acceptedGameAdaptive,NeonReducedMotion3180))
                                game.ShowDialog(dialog);
                        }
                        catch(Exception error)when(error is ArgumentException||error is InvalidOperationException)
                        {MessageBox.Show(dialog,error.Message,"Neon Assist",MessageBoxButtons.OK,MessageBoxIcon.Warning);}
                        finally{performanceGameModal3187=false;}
                        return;
                    }
                    try
                    {
                        using (var player = new PerformancePlayForm3187(gkh,Font,() => PlaybackWindows.ForegroundWindow,
                            ManualPianoAudioFactory31710,acceptedChart,acceptedProfile.TimingOffsetMs,
                            string.IsNullOrWhiteSpace(lastLoadedSongTitle) ? "Текущая композиция" : lastLoadedSongTitle,
                            level.SelectedItem.ToString(),previewVolume.Value / 100f,lifetime.Token,historyStore,acceptedIdentity,acceptedAdaptive,trainingPercent:acceptedTempo,reducedMotion:NeonReducedMotion3180))
                            player.ShowDialog(dialog);
                    }
                    catch (Exception error) when (error is ArgumentException || error is InvalidOperationException)
                    { MessageBox.Show(dialog,error.Message,"Neon Assist",MessageBoxButtons.OK,MessageBoxIcon.Warning); }
                };
                level.SelectedIndexChanged += async (s,e) => await analyze();
                if(!gameAnalysisOnly)tempo.SelectedIndexChanged += async (s,e) => await analyze();
                refresh.Click += async (s,e) => await analyze();
                dialog.Shown += async (s,e) => await analyze();
                dialog.FormClosed += (s,e) => { ++generation; lifetime.Cancel(); pending?.Cancel(); };
                dialog.ShowDialog(this);
                await Task.CompletedTask;
            }
        }
    }

    // Shared presentation controls for the new Neon windows. Preserve the
    // WinForms CheckBox contract (Checked, keyboard, accessibility and events).
    internal sealed class NeonToggle3187 : CheckBox
    {
        internal NeonToggle3187()
        {
            AutoSize=true;Cursor=Cursors.Hand;AccessibleRole=AccessibleRole.CheckButton;
            SetStyle(ControlStyles.UserPaint|ControlStyles.AllPaintingInWmPaint|ControlStyles.OptimizedDoubleBuffer|ControlStyles.ResizeRedraw,true);
        }
        public override Size GetPreferredSize(Size proposedSize)
        {
            float scale=StudioTheme.DpiScale(this);
            int width=StudioVisuals312.Scale(38,scale),height=StudioVisuals312.Scale(23,scale);
            return new Size(width+(string.IsNullOrEmpty(Text)?0:StudioVisuals312.Scale(8,scale)+TextRenderer.MeasureText(Text,Font).Width),
                Math.Max(height,Font.Height+4));
        }
        protected override void OnCheckedChanged(EventArgs e){base.OnCheckedChanged(e);Invalidate();}
        protected override void OnGotFocus(EventArgs e){base.OnGotFocus(e);Invalidate();}
        protected override void OnLostFocus(EventArgs e){base.OnLostFocus(e);Invalidate();}
        protected override void OnPaint(PaintEventArgs e)
        {
            var g=e.Graphics;g.Clear(StudioVisuals312.BackgroundFor(Parent));
            float scale=StudioTheme.DpiScale(this);
            int w=Math.Min(Width,StudioVisuals312.Scale(36,scale)),h=Math.Min(Height,StudioVisuals312.Scale(19,scale));
            if(w<6||h<6)return;
            var bounds=new RectangleF(1,(Height-h)/2f,Math.Max(1,w-2),h-1);
            g.SmoothingMode=System.Drawing.Drawing2D.SmoothingMode.AntiAlias;
            var active=Enabled?StudioTheme.Accent:StudioTheme.Disabled;
            StudioNeonVisuals3180.Gradient(g,bounds,Checked?StudioTheme.Selection:StudioTheme.Input,Checked?StudioTheme.Raised:StudioTheme.Input,h/2f);
            StudioNeonVisuals3180.Outline(g,bounds,h/2f,Checked?active:StudioTheme.Border,Checked?StudioTheme.AccentSecondary:StudioTheme.Border,false,scale);
            float knob=Math.Max(3,h-6),x=Checked?bounds.Right-knob-3:bounds.Left+3;
            using(var brush=new SolidBrush(Checked?active:StudioTheme.Muted))g.FillEllipse(brush,x,bounds.Top+3,knob,knob);
            if(!string.IsNullOrEmpty(Text))
                TextRenderer.DrawText(g,Text,Font,new Rectangle(w+6,0,Math.Max(0,Width-w-6),Height),
                    Enabled?StudioTheme.Text:StudioTheme.Disabled,TextFormatFlags.VerticalCenter|TextFormatFlags.SingleLine|TextFormatFlags.NoPrefix|TextFormatFlags.EndEllipsis);
            if(Focused&&ShowFocusCues)ControlPaint.DrawFocusRectangle(g,Rectangle.Inflate(ClientRectangle,-1,-1),active,BackColor);
        }
    }

    internal static class PerformanceDialog3187
    {
        // StudioComboBox reserves an arrow and three insets when painting.
        // Measure after theme application, including the longest unselected value.
        internal static void FitChoice(StudioComboBox box)
        {
            Action measure=()=>
            {
                float scale=StudioTheme.DpiScale(box);
                int chrome=StudioVisuals312.Scale(20,scale)+3*StudioVisuals312.Scale(6,scale);
                int text=box.Items.Cast<object>().Max(item=>TextRenderer.MeasureText(box.GetItemText(item),box.Font,
                    new Size(int.MaxValue,int.MaxValue),TextFormatFlags.SingleLine|TextFormatFlags.NoPrefix).Width);
                int desired=chrome+text+StudioVisuals312.Scale(10,scale);
                box.MinimumSize=new Size(desired,0);
                if(box.Dock==DockStyle.None)box.Width=Math.Max(box.Width,desired);
                box.DropDownWidth=desired;
            };
            box.FontChanged+=(sender,args)=>measure();
            box.HandleCreated+=(sender,args)=>measure();
            measure();
        }

        internal static void FitToScreen(Form form,Control owner)
        {
            if(owner!=null&&owner is Form)form.Icon=((Form)owner).Icon;
            else if(Form.ActiveForm!=null)form.Icon=Form.ActiveForm.Icon;
            Rectangle area=(owner==null?Screen.FromPoint(Cursor.Position):Screen.FromControl(owner)).WorkingArea;
            int width=Math.Max(320,area.Width-32),height=Math.Max(240,area.Height-32);
            form.MinimumSize=new Size(Math.Min(form.MinimumSize.Width,width),Math.Min(form.MinimumSize.Height,height));
            form.Size=new Size(Math.Min(form.Width,width),Math.Min(form.Height,height));
        }
    }

    // Visual, local calibration. The low-level hook already rejects injected
    // events and repeated downs. Every recorded edge is further gated by the
    // exact foreground dialog and a fresh run generation.
    internal sealed class PerformanceCalibrationForm3187 : Form
    {
        private readonly GlobalKeyboardHook hook;
        private readonly Func<IntPtr> foreground;
        private readonly Func<long> timestamp;
        private IntPtr testTarget;
        private readonly TrainingGroup3187[] exercise = PerformanceTimeline3187.Exercise();
        private readonly System.Windows.Forms.Timer tick = new System.Windows.Forms.Timer { Interval = 16 };
        private readonly Label info, progress;
        private readonly Cue3187 cue;
        private readonly Button start, save;
        private CalibrationRun3187 run;
        private long origin, generation;
        private bool running;
        private int subscribed;
        internal PerformanceSkillRecord3187 Result { get; private set; }

        internal PerformanceCalibrationForm3187(GlobalKeyboardHook hook,Font font,Func<IntPtr> foreground,Func<long> timestamp=null)
        {
            this.hook = hook ?? throw new ArgumentNullException(nameof(hook));
            this.foreground = foreground ?? throw new ArgumentNullException(nameof(foreground));
            this.timestamp = timestamp ?? Stopwatch.GetTimestamp;
            Name = "PerformanceCalibration3187"; Text = "Neon Assist · тест навыков";
            Font = font; StartPosition = FormStartPosition.CenterParent; AutoScaleMode = AutoScaleMode.Font;
            ShowInTaskbar = false; MinimizeBox = false; MaximizeBox = true;
            ClientSize = new Size(860,490); MinimumSize = new Size(480,360);
            var root = new TableLayoutPanel { Dock = DockStyle.Fill, AutoSize = false, GrowStyle = TableLayoutPanelGrowStyle.FixedSize, ColumnCount = 1, RowCount = 4, Padding = new Padding(12) };
            root.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
            root.RowStyles.Add(new RowStyle(SizeType.AutoSize)); root.RowStyles.Add(new RowStyle(SizeType.Percent,100));
            root.RowStyles.Add(new RowStyle(SizeType.AutoSize)); root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            info = new Label { AutoSize = true, MaximumSize = new Size(640,0), Text =
                "Нажмите клавишу, когда метка дойдёт до линии. Для чёрных нот удерживайте Shift. Тест не измеряет задержку звука." };
            cue = new Cue3187 { Name = "PerformanceCue3187", Dock = DockStyle.Fill };
            progress = new Label { Name = "PerformanceCalibrationProgress3187", AutoSize = true, Text = "Готов к тесту. Нажмите «Начать»." };
            var actions = new FlowLayoutPanel { AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, Dock = DockStyle.Fill, FlowDirection = FlowDirection.LeftToRight, WrapContents = true };
            var cancel = new StudioButton { Text = "Отмена", AutoSize = true, DialogResult = DialogResult.Cancel };
            save = new StudioButton { Name = "PerformanceCalibrationSave3187", Text = "Сохранить", AccessibleName="Сохранить профиль", AutoSize = true, Enabled = false, DialogResult = DialogResult.OK };
            start = new StudioButton { Name = "PerformanceCalibrationStart3187", Text = "Начать", AutoSize = true };
            actions.Controls.AddRange(new Control[] {start,save,cancel});
            root.Controls.Add(info,0,0);root.Controls.Add(cue,0,1);root.Controls.Add(progress,0,2);root.Controls.Add(actions,0,3);
            Controls.Add(root);CancelButton = cancel;
            Action fit = () =>
            {
                int width=Math.Max(120,root.ClientSize.Width-root.Padding.Horizontal-12);
                info.MaximumSize=new Size(width,0);progress.MaximumSize=new Size(width,0);
            };
            root.ClientSizeChanged += (s,e) => fit();fit();
            StudioTheme.Apply(this);StudioTheme.Primary(start);StudioTheme.Secondary(info);
            StudioTheme.Heading(progress);PerformanceDialog3187.FitToScreen(this,null);
            start.Click += (s,e) => BeginRun();
            tick.Tick += (s,e) => UpdateRun();
            Deactivate += (s,e) => { if (running) AbortRun("Фокус потерян. Начните тест заново; профиль не изменён."); };
            FormClosed += (s,e) => EndRun();
            Disposed += (s,e) => { EndRun();tick.Dispose(); };
        }

        private static double Milliseconds(long ticks)
        { return ticks * 1000.0 / Stopwatch.Frequency; }
        private void BeginRun()
        {
            EndRun(); Result = null; save.Enabled = false;
            if (!hook.IsInstalled) { progress.Text = "Физическая клавиатура недоступна.";return; }
            testTarget = Handle;
            // Instructions stay available before and after a run. While playing,
            // reserve vertical space for all five upcoming cue rows.
            info.Visible=false;
            run = new CalibrationRun3187(exercise); running = true; start.Enabled = false;
            Interlocked.Exchange(ref origin, timestamp() + 2 * Stopwatch.Frequency);
            Interlocked.Increment(ref generation);
            hook.PhysicalKeyChanged31710 += PhysicalEdge; Interlocked.Exchange(ref subscribed,1);
            tick.Start();UpdateRun();
        }
        private void EndRun()
        {
            Interlocked.Increment(ref generation); running = false; tick.Stop();
            if(!Disposing&&!IsDisposed&&!info.IsDisposed)info.Visible=true;
            if (Interlocked.Exchange(ref subscribed,0) != 0) hook.PhysicalKeyChanged31710 -= PhysicalEdge;
        }
        private void AbortRun(string message)
        {
            run?.Abort();EndRun();Result = null;save.Enabled = false;start.Enabled = true;start.Text = "Повторить";progress.Text = message;
            cue.UpdateCues(new TrainingGroup3187[0],0);
        }
        private void PhysicalEdge(object sender,GlobalKeyboardHook.PhysicalKeyEventArgs31710 args)
        {
            long captured = Interlocked.Read(ref generation);
            long startAt = Interlocked.Read(ref origin);
            double time = Milliseconds(timestamp() - startAt);
            if (Volatile.Read(ref subscribed) == 0 || !IsHandleCreated || IsDisposed) return;
            // Do not observe typing in any other window, even if a queued UI
            // callback executes after focus changes back to the test.
            IntPtr target = testTarget;
            if (foreground() != target) return;
            int key = (int)args.Key, pitch;
            bool valid = PerformanceTimeline3187.TryPitch(key,args.Shift,out pitch);
            if (args.IsDown && (!valid || args.OtherModifier)) return;
            try
            {
                BeginInvoke((MethodInvoker)(() =>
                {
                    if (!running || captured != Interlocked.Read(ref generation) || IsDisposed || foreground() != target) return;
                    run.Observe(key,pitch,args.IsDown,time);
                }));
            }
            catch (InvalidOperationException) { }
        }
        private void UpdateRun()
        {
            if (!running) return;
            if (!hook.IsInstalled) { AbortRun("Наблюдение за клавиатурой отключилось. Повторите тест.");return; }
            if (foreground() != testTarget) { AbortRun("Фокус потерян. Повторите тест.");return; }
            double now = Milliseconds(timestamp()-Interlocked.Read(ref origin));
            cue.UpdateCues(run.Upcoming(now,5),now);
            if (now < 0) progress.Text = "Начало через " + Math.Max(1,(int)Math.Ceiling(-now/1000));
            else progress.Text = "Попадания " + run.Correct + "/" + run.Count + " · лишних " + run.Wrong +
                " · " + Math.Max(0,(int)Math.Ceiling((run.EndMs-now)/1000)) + " с";
            // Allow already captured physical edges to drain from the UI queue.
            if (now < run.EndMs + 300) return;
            PerformanceSkillRecord3187 result;
            bool ok = run.TryComplete(now,PerformanceTimeline3187.LayoutIdentity,DateTime.UtcNow,out result);
            EndRun();start.Enabled = true;start.Text = "Повторить";cue.UpdateCues(new TrainingGroup3187[0],0);
            if (!ok) { progress.Text = "Недостаточно устойчивых попаданий для профиля. Повторите тест.";return; }
            Result = result;save.Enabled = true;
            progress.Text = "Результат: " + result.NotesPerSecond.ToString("0.#") + " нот/с · аккорды до " + result.ChordKeys +
                " · смещение " + result.TimingOffsetMs.ToString("+0;-0;0") + " мс. Сохраните или повторите тест.";
        }

        private sealed class Cue3187 : Control
        {
            private TrainingGroup3187[] cues = new TrainingGroup3187[0];
            private double now;
            // WinForms scales the font independently of this custom drawing surface.
            // Only recompute the optional compact font when dimensions change.
            private Font compact;
            private Font CueFont { get { return compact??Font; } }
            private int CaptionHeight { get { return CueFont.Height+8; } }
            private int RowHeight { get { return Math.Max(1,(ClientSize.Height-CaptionHeight-6)/5); } }
            internal bool LabelsFit3187 { get { return RowHeight-4>=CueFont.Height&&CaptionHeight>=CueFont.Height+4; } }
            private void MeasureCues()
            {
                if(compact!=null){compact.Dispose();compact=null;}
                if(IsDisposed||Disposing||ClientSize.Height<=0||LabelsFit3187)return;
                int target=Math.Max(9,(ClientSize.Height-34)/6);
                float points=Math.Max(5f,Font.SizeInPoints*(target-1)/Math.Max(1,Font.Height));
                compact=new Font(Font.FontFamily,points,Font.Style,GraphicsUnit.Point);
            }
            protected override void OnResize(EventArgs e){base.OnResize(e);MeasureCues();}
            protected override void OnFontChanged(EventArgs e){base.OnFontChanged(e);MeasureCues();}
            protected override void Dispose(bool disposing)
            {
                if(disposing&&compact!=null){compact.Dispose();compact=null;}
                base.Dispose(disposing);
            }
            internal Cue3187()
            { SetStyle(ControlStyles.AllPaintingInWmPaint|ControlStyles.UserPaint|ControlStyles.OptimizedDoubleBuffer|ControlStyles.ResizeRedraw,true); }
            internal void UpdateCues(TrainingGroup3187[] value,double time)
            { cues = value;now = time;Invalidate(); }
            protected override void OnPaint(PaintEventArgs e)
            {
                base.OnPaint(e);
                var g = e.Graphics;
                g.Clear(StudioTheme.Panel);
                int left = 20,right = Math.Max(left+1,ClientSize.Width-20), strike = left+(right-left)/4;
                int top = CaptionHeight, bottom = Math.Max(top+1,ClientSize.Height-4);
                var face=CueFont;
                using (var rail = new Pen(StudioTheme.Accent,2)) g.DrawLine(rail,strike,top,strike,bottom);
                TextRenderer.DrawText(g,"Линия попадания",face,new Rectangle(left,1,right-left,top-2),StudioTheme.Text,TextFormatFlags.Left|TextFormatFlags.SingleLine|TextFormatFlags.VerticalCenter);
                if (cues.Length == 0)
                { TextRenderer.DrawText(g,"Готов к следующему тесту",face,new Rectangle(left,top,right-left,bottom-top),StudioTheme.Muted,TextFormatFlags.HorizontalCenter|TextFormatFlags.VerticalCenter);return; }
                int height = RowHeight;
                for (int i=0;i<cues.Length;i++)
                {
                    var item = cues[i];double delta = item.Time-now;
                    if (delta > 1800) continue;
                    int x = strike+(int)(delta/1800*(right-strike-5));
                    string label = string.Join(" + ",item.Notes.Select(n => (n.Modifier == 1 ? "Shift+" : "")+((char)n.Key).ToString()));
                    int y = top+2+i*height;
                    var size = TextRenderer.MeasureText(g,label,face);
                    var box = new Rectangle(Math.Max(left,Math.Min(x-Math.Min(size.Width+12,right-left)/2,right-Math.Min(size.Width+12,right-left))),y,
                        Math.Min(size.Width+12,right-left),Math.Max(1,height-4));
                    using (var brush = new SolidBrush(Math.Abs(delta)<=item.Window ? StudioTheme.Accent : StudioTheme.Input)) g.FillRectangle(brush,box);
                    TextRenderer.DrawText(g,label,face,box,Math.Abs(delta)<=item.Window ? StudioTheme.Panel : StudioTheme.Text,
                        TextFormatFlags.HorizontalCenter|TextFormatFlags.VerticalCenter|TextFormatFlags.SingleLine|TextFormatFlags.EndEllipsis);
                }
            }
        }
    }
}
