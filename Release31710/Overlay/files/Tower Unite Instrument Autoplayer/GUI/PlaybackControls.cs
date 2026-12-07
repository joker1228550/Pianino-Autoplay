using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private readonly Label OutputStatusLabel = new Label();
        private readonly Label MidiDocumentStatusLabel = new Label();
        private readonly NumericUpDown MidiTempoPercentBox = new NumericUpDown();
        private readonly Button OriginalMidiTempoButton = new StudioButton();
        private readonly Button ManualNotationButton = new StudioButton();
        private readonly CheckBox AutoTuneKeyboardCheckBox = new CheckBox();
        private readonly Button AutoTimingButton = new StudioButton();
        private readonly ComboBox KeyboardModeComboBox = new StudioComboBox();
        private readonly Label TimingAnalysisLabel = new Label();
        private readonly Button LoadMoreGenreButton = new StudioButton();
        private bool playbackOptionsReady;
        private bool updatingPlaybackOptions;
        private bool explicitTempoChangesSelected3162;
        private bool isExactMidiDocument;
        private int originalTimingReferenceMs = 200;
        private int nativeNoteCount;
        private int keyboardNoteCount;
        private int keyboardSkippedNoteCount;
        private string keyboardAdaptationSummary = "";
        private KeyboardTimingAnalysis displayedTimingAnalysis;
        private int manualHoldMs, manualModifierLeadMs, manualBurstSize, manualBurstGapMs;
        private SongDocument manualConversionBackup;
        private string manualConversionPlaylistPath;
        private Func<SongDocument, bool, CancellationToken, Task<PreparedNotationTransition>> notationTransitionPreparer
            = (source, toManual, token) => Task.Run(() => PrepareNotationTransition(source, toManual, token), token);
        private int genreLoadedPage;
        private string genreLoadedPath;
        private bool genreHasMore;
        private CancellationTokenSource genreCatalogReadCancellation;
        private Task genreCatalogReadTask = Task.FromResult(0);
        private int genreCatalogRequestGeneration;
        private Func<string, int, CancellationToken, Task<VirtualPianoCatalogPage>> genreCatalogPageFetcher
            = VirtualPianoImporter.GetCatalogPageAsync;

        internal static void NormalizeKeyboardOutputPreferences(Properties.Settings preferences)
        {
            // Old Midi/Local selections cannot reactivate an output that no longer exists.
            preferences.OutputChoice = "Keyboard";
            preferences.LastExternalOutputRoute = "Keyboard";
            preferences.MidiOutputDeviceName = "";
            Autoplayer.OutputRoute = PlaybackOutputRoute.Keyboard;
            Autoplayer.SendKeyboardInput = true;
            Autoplayer.MidiOutputDeviceId = -1;
        }

        private void InitializePlaybackOptions()
        {
            OutputStatusLabel.Name = "OutputStatusLabel";
            MidiDocumentStatusLabel.Name = "MidiDocumentStatusLabel";
            MidiTempoPercentBox.Name = "MidiTempoPercentBox";
            MidiTempoPercentBox.Minimum = 25;
            MidiTempoPercentBox.Maximum = 400;
            MidiTempoPercentBox.DecimalPlaces = 1;
            MidiTempoPercentBox.Increment = 5;
            MidiTempoPercentBox.Value = 100;
            OriginalMidiTempoButton.Name = "OriginalMidiTempoButton";
            OriginalMidiTempoButton.Text = "100% · исходный";
            OriginalMidiTempoButton.Width = 180;
            ManualNotationButton.Name = "ManualNotationButton";
            ManualNotationButton.Text = "Как текст…";
            ManualNotationButton.AccessibleName = "Редактировать как текст";
            AutoTuneKeyboardCheckBox.Name = "AutoTuneKeyboardCheckBox";
            AutoTuneKeyboardCheckBox.Text = "Автоподбор перед запуском";
            AutoTuneKeyboardCheckBox.AutoSize = true;
            AutoTimingButton.Name = "AutoTimingButton";
            AutoTimingButton.Text = "Подобрать по партии";
            KeyboardModeComboBox.Name = "KeyboardModeComboBox";
            KeyboardModeComboBox.DropDownStyle = ComboBoxStyle.DropDownList;
            KeyboardModeComboBox.Items.AddRange(new object[] { "Сохранить темп", StableGameInputModeCaption3161 });
            TimingAnalysisLabel.Name = "TimingAnalysisLabel";
            TimingAnalysisLabel.Text = "Авто рассчитывает отправку клавиш по плотности партии. Задержка звука в игре не измеряется.";
            LoadMoreGenreButton.Name = "LoadMoreGenreButton";
            LoadMoreGenreButton.Text = "Загрузить ещё";
            LoadMoreGenreButton.Enabled = false;

            var preferences = Properties.Settings.Default;
            NormalizeKeyboardOutputPreferences(preferences);
            Properties.KeyboardTempoPreferences.Normalize(preferences);
            explicitTempoChangesSelected3162 = preferences.TempoChangesExplicitlyAllowed;
            manualHoldMs = (int)ClampToNumericRange(preferences.SingleKeyHoldMs, SingleKeyHoldBox);
            manualModifierLeadMs = (int)ClampToNumericRange(preferences.ChordInternalDelayMs, ChordDelayBox);
            manualBurstSize = (int)ClampToNumericRange(preferences.MaxNotesPerBurst, MaxNotesBox);
            manualBurstGapMs = (int)ClampToNumericRange(preferences.BurstGapMs, BurstGapBox);
            AutoTuneKeyboardCheckBox.Checked = preferences.AutoTuneKeyboard;
            Autoplayer.AutoTuneKeyboard = AutoTuneKeyboardCheckBox.Checked;
            KeyboardModeComboBox.SelectedIndex = preferences.KeyboardMode == "ReliableInput" ? 1 : 0;
            Autoplayer.KeyboardMode = KeyboardModeComboBox.SelectedIndex == 1
                ? KeyboardPlaybackMode.ReliableInput : KeyboardPlaybackMode.PreserveTempo;

            MidiTempoPercentBox.ValueChanged += (s, e) => ApplyMidiTempoPercentage();
            OriginalMidiTempoButton.Click += (s, e) => ResetOriginalMidiTempo();
            ManualNotationButton.Click += (s, e) => ToggleManualNotation();
            AutoTuneKeyboardCheckBox.CheckedChanged += (s, e) =>
            {
                if (updatingPlaybackOptions || !playbackOptionsReady) return;
                Autoplayer.AutoTuneKeyboard = AutoTuneKeyboardCheckBox.Checked;
                displayedTimingAnalysis = null;
                if (!AutoTuneKeyboardCheckBox.Checked) ApplyManualKeyboardProfile();
                RefreshDeviceTimingFields();
                RefreshTimingModeHint();
                RefreshOutputSummary();
                SetDocumentBusyControls();
            };
            AutoTimingButton.Click += async (s, e) => await ApplyAutomaticTimingFromUi();
            KeyboardModeComboBox.SelectedIndexChanged += (s, e) =>
            {
                if (updatingPlaybackOptions || !playbackOptionsReady || IsDocumentBusy()) return;
                explicitTempoChangesSelected3162 = KeyboardModeComboBox.SelectedIndex == 1;
                Autoplayer.KeyboardMode = KeyboardModeComboBox.SelectedIndex == 1
                    ? KeyboardPlaybackMode.ReliableInput : KeyboardPlaybackMode.PreserveTempo;
                displayedTimingAnalysis = null;
                RefreshTimingModeHint();
                RefreshOutputSummary();
            };
            toolTip1.SetToolTip(KeyboardModeComboBox, "«Сохранить темп» подбирает импульсы на заданной скорости. "
                + OptionalSlowdownHelp3162 + " Приём нот игрой не измеряется. " + StableGameRegistrationHelp3161);
            LoadMoreGenreButton.Click += async (s, e) => await LoadGenrePageAsync(true);
            GenreComboBox.SelectedIndexChanged += (s, e) =>
            {
                if (!playbackOptionsReady) return;
                ++genreCatalogRequestGeneration;
                genreCatalogReadCancellation?.Cancel();
                var selectedGenre = GenreComboBox.SelectedItem as VirtualPianoGenre;
                if (selectedGenre != null && selectedGenre.UrlPath != genreLoadedPath)
                    SetGenreStatus("Выбран жанр «" + selectedGenre.DisplayName + "». Нажмите «Показать песни». Загруженный список сохранён.", false);
                SetDocumentBusyControls();
            };
            Disposed += (s, e) => genreCatalogReadCancellation?.Cancel();
            toolTip1.SetToolTip(MidiOctaveOffsetBox, "Октавный сдвиг относится ко всей композиции. При добавлении MIDI сохраняется октава уже открытой композиции.");
            toolTip1.SetToolTip(MidiTempoPercentBox, "100% — темп исходного MIDI; 200% — вдвое быстрее. Паузы и длительности изменяются вместе.");
            toolTip1.SetToolTip(ManualNotationButton, "Редактировать как текст: исходный MIDI-ритм будет заменён приблизительными интервалами. До загрузки другой песни можно восстановить точный ритм этой же кнопкой.");
            toolTip1.SetToolTip(SpeedMultiplierBox, "Множитель относится к текстовым нотам Virtual Piano. MIDI импортируется в исходном темпе; его темп меняется отдельно в процентах.");
            playbackOptionsReady = true;
            RefreshOutputSummary();
            RefreshDocumentModeControls();
        }

        private void RefreshOutputSummary()
        {
            if (!playbackOptionsReady) return;
            bool stable = Autoplayer.KeyboardMode == KeyboardPlaybackMode.ReliableInput;
            string timing = displayedTimingAnalysis == null ? (stable ? " Начальный темп ещё не рассчитан."
                : Autoplayer.IsTimedSong ? " Темп: " + MidiTempoPercentBox.Value.ToString("0.#") + "%." : "")
                : (stable ? " Начальный темп: " : " Темп: ") + displayedTimingAnalysis.EffectiveTempoPercent.ToString("0.##") + "%"
                    + (displayedTimingAnalysis.AutomaticTempoScale > 1.000001 ? " · автоматически снижен для плотной партии." : ".");
            studioOutputDetails = "Клавиатура → окно игры. "
                + (stable ? "Разрешено замедление" : "Сохранение темпа")
                + (AutoTuneKeyboardCheckBox.Checked ? " · автоподбор." : " · ручные тайминги.") + timing
                + "\n" + startKey + " — играть · " + pauseKey + " — пауза / продолжение · " + stopKey + " — стоп."
                + " Кнопка «Играть»: переход в игру за 3 с. Возврат в студию — пауза; переход в другое окно — остановка."
                + (stable ? "\n" + OptionalSlowdownHelp3162 : "\nЗаданный темп сохраняется.")
                + " Пинг и приём нот игрой не измерены.\n" + StableGameRegistrationHelp3161
                + (string.IsNullOrEmpty(keyboardAdaptationSummary) ? "" : "\n" + keyboardAdaptationSummary);
            double effectiveTempo = displayedTimingAnalysis == null ? (double)MidiTempoPercentBox.Value : displayedTimingAnalysis.EffectiveTempoPercent;
            bool tempoReduced = displayedTimingAnalysis?.AutomaticTempoScale > 1.000001;
            string summary = stable ? (displayedTimingAnalysis == null ? "Можно замедлять\nРассчитайте темп"
                : "Можно замедлять\nСтарт: " + effectiveTempo.ToString("0.##") + "%" + (tempoReduced ? " · снижен" : ""))
                : (Autoplayer.IsTimedSong ? "MIDI · темп " + effectiveTempo.ToString("0.##") + "%"
                    : "Текстовые ноты" + (displayedTimingAnalysis == null ? "" : " · темп " + effectiveTempo.ToString("0.##") + "%"))
                    + (tempoReduced ? "\nТемп автоматически снижен" : "");
            if (OutputStatusLabel.Text != summary) OutputStatusLabel.Text = summary;
            OutputStatusLabel.ForeColor = tempoReduced ? StudioTheme.Error : StudioTheme.Muted;
            OutputStatusLabel.AccessibleName = "Режим и темп исполнения";
            OutputStatusLabel.AccessibleDescription = studioOutputDetails;
            toolTip1.SetToolTip(OutputStatusLabel, studioOutputDetails);
        }

        private static string DescribeKeyboardAdaptation(SongDocument document)
        {
            return DescribeKeyboardAdaptation(document.KeyboardAdaptationVersion, document.KeyboardRegisterChangedNoteCount,
                document.KeyboardMergedUnisonCount, document.KeyboardZeroLengthNoteCount);
        }

        private static string DescribeKeyboardAdaptation(int version, int registerChanged, int mergedUnison, int zeroLength)
        {
            if (version == 0) return "";
            var details = new List<string>();
            if (registerChanged > 0)
                details.Add("перенос по октавам: " + registerChanged + " нот");
            if (mergedUnison > 0)
                details.Add("объединено совпадений: " + mergedUnison);
            if (zeroLength > 0)
                details.Add("коротких импульсов: " + zeroLength);
            return details.Count == 0 ? "MIDI адаптирован для клавиатуры без переноса высот."
                : "Адаптация MIDI: " + string.Join(" · ", details) + ".";
        }

        private void RefreshDocumentModeControls()
        {
            if (!playbackOptionsReady) return;
            Autoplayer.DocumentSummary document = Autoplayer.CaptureDocumentSummary();
            displayedTimingAnalysis = null;
            keyboardAdaptationSummary = DescribeKeyboardAdaptation(document.KeyboardAdaptationVersion,
                document.KeyboardRegisterChangedNoteCount, document.KeyboardMergedUnisonCount, document.KeyboardZeroLengthNoteCount);
            RefreshTimingModeHint();
            isExactMidiDocument = document.IsTimedSong;
            if (studioNotationHint != null)
                studioNotationHint.Text = isExactMidiDocument
                    ? "MIDI · Текст защищён"
                    : "Аккорд: [ноты] · Пауза: ;";
            originalTimingReferenceMs = document.TimingReferenceNormalMs;
            nativeNoteCount = document.NativeMidiNoteCount;
            keyboardNoteCount = document.KeyboardNoteCount;
            keyboardSkippedNoteCount = document.KeyboardSkippedNoteCount;
            updatingPlaybackOptions = true;
            try
            {
                decimal percent = isExactMidiDocument ? (decimal)originalTimingReferenceMs * 100m / Math.Max(1, document.NormalDelayMs) : 100m;
                MidiTempoPercentBox.Value = Math.Max(MidiTempoPercentBox.Minimum, Math.Min(MidiTempoPercentBox.Maximum, Math.Round(percent, 1)));
            }
            finally { updatingPlaybackOptions = false; }
            if (isExactMidiDocument)
            {
                MidiDocumentStatusLabel.Text = (nativeNoteCount > 0 ? "MIDI: " + nativeNoteCount + " нот" : "Точная партия: " + keyboardNoteCount + " нот")
                    + ". Клавиатурная проекция: " + keyboardNoteCount
                    + (keyboardSkippedNoteCount > 0 ? " · недоступно клавиатуре: " + keyboardSkippedNoteCount + ". Выберите другие дорожки или октаву при импорте" : "") + "."
                    + (string.IsNullOrEmpty(keyboardAdaptationSummary) ? "" : "\n" + keyboardAdaptationSummary);
            }
            else MidiDocumentStatusLabel.Text = "Ручная нотация использует интервалы и паузы ниже. MIDI-темп доступен после импорта MIDI.";
            ManualNotationButton.Text = isExactMidiDocument ? "Как текст…" : "Вернуть MIDI";
            ManualNotationButton.AccessibleName = isExactMidiDocument ? "Редактировать как текст" : "Восстановить точную MIDI-партию";
            ManualNotationButton.Visible = isExactMidiDocument || manualConversionBackup != null;
            RefreshDeviceTimingFields();
            RefreshOutputSummary();
            SetDocumentBusyControls();
        }

        private void ApplyMidiTempoPercentage()
        {
            if (!playbackOptionsReady || updatingPlaybackOptions || IsDocumentBusy() || !Autoplayer.IsTimedSong) return;
            isLoading = true;
            try
            {
                // Encode the ratio exactly at the UI's 0.1% precision. Rounding a small
                // median interval (e.g. 125 / 2) would otherwise change the requested tempo.
                int reference = (int)Math.Round(MidiTempoPercentBox.Value * 100m);
                Autoplayer.SetTimedSongTempo(10000, reference);
                originalTimingReferenceMs = reference;
                NormalDelayBox.Value = 10000;
            }
            finally { isLoading = false; }
            documentGeneration++;
            RefreshDocumentModeControls();
            SetPlaylistStatus("Темп MIDI: " + MidiTempoPercentBox.Value.ToString("0.#") + "% от исходного. Все интервалы изменены одинаково.", false);
        }

        private void ResetOriginalMidiTempo()
        {
            if (IsDocumentBusy() || !Autoplayer.IsTimedSong) return;
            isLoading = true;
            try { NormalDelayBox.Value = ClampToNumericRange(originalTimingReferenceMs, NormalDelayBox); Autoplayer.DelayAtNormalSpeed = originalTimingReferenceMs; }
            finally { isLoading = false; }
            RefreshDocumentModeControls();
            documentGeneration++;
            SetPlaylistStatus("Восстановлен исходный темп MIDI — 100%.", false);
        }

        private void ToggleManualNotation()
        {
            if (IsDocumentBusy()) return;
            Autoplayer.DocumentSummary summary = Autoplayer.CaptureDocumentSummary();
            bool toManual = summary.IsTimedSong;
            if (toManual)
            {
                if (string.IsNullOrWhiteSpace(Autoplayer.CurrentNotation))
                {
                    SetPlaylistStatus("В этой партии нет доступных клавиш. Откройте MIDI заново и выберите другие дорожки или октавный сдвиг.", true);
                    return;
                }
                if (summary.KeyboardSkippedNoteCount > 0)
                {
                    SetPlaylistStatus("В MIDI есть недоступные клавиатуре ноты. Перед переводом в ручной текст откройте MIDI заново и выберите дорожки или октаву без потери нот.", true);
                    return;
                }
            }
            else if (manualConversionBackup == null) return;

            // Reuse the import operation's busy/cancel/close lifecycle. A complete
            // transition is prepared off the UI thread; backup and paths change only
            // after a current, uncanceled document has been committed.
            Task unused = RunReadOnlyOperationAsync(async token =>
            {
                editorParseTimer.Stop();
                try
                {
                    token.ThrowIfCancellationRequested();
                    long revision;
                    SongDocument current = Autoplayer.CaptureImportSnapshot(out revision);
                    if (toManual != (current.TimedNotes.Count > 0 || current.MidiEvents.Count > 0))
                        throw new OperationCanceledException("Режим композиции изменился во время переключения.");
                    int generation = documentGeneration;
                    SongDocument backup = manualConversionBackup;
                    string path = toManual ? currentPlaylistEntryPath : manualConversionPlaylistPath;
                    SetPlaylistStatus(toManual ? "Подготавливаю ручную нотацию…" : "Восстанавливаю исходную MIDI-партию…", false);
                    PreparedNotationTransition prepared = await notationTransitionPreparer(toManual ? current : backup, toManual, token);
                    token.ThrowIfCancellationRequested();
                    if (isClosing || IsDisposed || generation != documentGeneration
                        || (!toManual && !ReferenceEquals(backup, manualConversionBackup)))
                        throw new OperationCanceledException("Текущая композиция изменилась во время переключения нотации.");
                    Autoplayer.RestorePreparedDocument(prepared.Next, revision);
                    if (toManual)
                    {
                        manualConversionBackup = prepared.Backup;
                        manualConversionPlaylistPath = path;
                        currentPlaylistEntryPath = null;
                    }
                    else
                    {
                        currentPlaylistEntryPath = path;
                        ForgetManualConversion();
                    }
                    documentGeneration++;
                    UpdateEverything();
                    editorErrorMessage = null; ErrorLabel.Hide();
                    SetPlaylistStatus(toManual
                        ? "Включена ручная нотация: исходный MIDI-ритм заменён текстовыми интервалами. «Вернуть MIDI» восстановит исходную партию."
                        : "Исходная MIDI-партия восстановлена.", false);
                }
                finally
                {
                    // A failed/canceled restore must leave the user's unfinished
                    // manual text intact and resume its normal deferred validation.
                    if (editorDirty && !isClosing && !IsDisposed) editorParseTimer.Start();
                }
            }, SetPlaylistStatus);
        }

        internal sealed class PreparedNotationTransition
        {
            internal PreparedSongDocument Next;
            internal SongDocument Backup;
        }

        private static PreparedNotationTransition PrepareNotationTransition(SongDocument source, bool toManual, CancellationToken token)
        {
            token.ThrowIfCancellationRequested();
            if (!toManual)
            {
                // Older persisted draft backups may still need keyboard adaptation.
                // Retain the existing restoration rules, but run them on the worker.
                PreparedSongDocument next = KeyboardMidiAdapter.PrepareSavedProjection(source);
                token.ThrowIfCancellationRequested();
                return new PreparedNotationTransition { Next = next };
            }

            SongDocument backup = SongDocumentCodec.Prepare(source).Document;
            token.ThrowIfCancellationRequested();
            double scale = (double)backup.NormalDelayMs / backup.TimingReferenceNormalMs;
            var gaps = new List<double>();
            double previous = double.NaN;
            for (int i = 0; i < backup.TimedNotes.Count; i++)
            {
                if ((i & 4095) == 0) token.ThrowIfCancellationRequested();
                double start = backup.TimedNotes[i].StartMs;
                if (start == previous) continue;
                if (!double.IsNaN(previous)) gaps.Add((start - previous) * scale);
                previous = start;
            }
            gaps.Sort();
            int normal = (int)Math.Max(1, Math.Min(3600000, Math.Round(gaps.Count == 0 ? 250 : gaps[gaps.Count / 2])));
            // Prepare owns its copies of these small customization lists. No full
            // MIDI arrays are cloned merely to clear them for the manual document.
            var manual = new SongDocument {
                Notes = backup.Notes, NormalDelayMs = normal, FastDelayMs = Math.Max(1, normal / 2),
                TimingReferenceNormalMs = normal, SingleKeyHoldMs = backup.SingleKeyHoldMs,
                ChordInternalDelayMs = backup.ChordInternalDelayMs, MaxNotesPerBurst = backup.MaxNotesPerBurst,
                BurstGapMs = backup.BurstGapMs, Delays = backup.Delays, Mappings = backup.Mappings
            };
            token.ThrowIfCancellationRequested();
            PreparedSongDocument prepared = SongDocumentCodec.Prepare(manual);
            token.ThrowIfCancellationRequested();
            return new PreparedNotationTransition { Next = prepared, Backup = backup };
        }

        private void ForgetManualConversion()
        {
            manualConversionBackup = null;
            manualConversionPlaylistPath = null;
        }

        private void RefreshDeviceTimingFields()
        {
            if (!playbackOptionsReady) return;
            bool loading = isLoading;
            isLoading = true;
            try
            {
                SingleKeyHoldBox.Value = ClampToNumericRange(AutoTuneKeyboardCheckBox.Checked ? Autoplayer.SingleKeyHoldMs : manualHoldMs, SingleKeyHoldBox);
                ChordDelayBox.Value = ClampToNumericRange(AutoTuneKeyboardCheckBox.Checked ? Autoplayer.ChordInternalDelayMs : manualModifierLeadMs, ChordDelayBox);
                MaxNotesBox.Value = ClampToNumericRange(AutoTuneKeyboardCheckBox.Checked ? Autoplayer.MaxNotesPerBurst : manualBurstSize, MaxNotesBox);
                BurstGapBox.Value = ClampToNumericRange(AutoTuneKeyboardCheckBox.Checked ? Autoplayer.BurstGapMs : manualBurstGapMs, BurstGapBox);
            }
            finally { isLoading = loading; }
        }

        private void ApplyManualKeyboardProfile()
        {
            Autoplayer.SingleKeyHoldMs = manualHoldMs;
            Autoplayer.ChordInternalDelayMs = manualModifierLeadMs;
            Autoplayer.MaxNotesPerBurst = manualBurstSize;
            Autoplayer.BurstGapMs = manualBurstGapMs;
        }

        private async Task ApplyAutomaticTimingFromUi()
        {
            if (IsDocumentBusy()) return;
            if (!Autoplayer.HasPlayableSong) { SetPlaylistStatus("Сначала загрузите композицию для анализа.", true); return; }
            AutoTuneKeyboardCheckBox.Checked = true;
            Autoplayer.AutoTuneKeyboard = true;
            await RunImportActionAsync(async token =>
            {
                SetPlaylistStatus("Подбираю тайминги клавиш… Для отмены используйте кнопку «Отмена».", false);
                KeyboardTimingAnalysis analysis = await Autoplayer.ApplyAutomaticKeyboardTimingAsync(token);
                token.ThrowIfCancellationRequested();
                ShowTimingAnalysis(analysis);
                RefreshDeviceTimingFields();
                SetPlaylistStatus(analysis.Summary, analysis.IsOverloaded || keyboardSkippedNoteCount > 0);
            }, SetPlaylistStatus);
        }

        private void RefreshTimingModeHint()
        {
            TimingAnalysisLabel.Text = Autoplayer.KeyboardMode == KeyboardPlaybackMode.PreserveTempo
                ? "Подбирает импульсы клавиш с сохранением заданного темпа. Все ноты адаптированной партии учитываются; скрытого замедления нет."
                : "Разрешено замедление. "
                    + (AutoTuneKeyboardCheckBox.Checked ? "При плотной партии автоподбор может снизить темп. Рассчитайте его перед игрой."
                        : "Автоподбор выключен: начальный темп задаётся вручную.")
                    + " " + OptionalSlowdownHelp3162 + " Пинг и приём нот игрой не измеряются. " + StableGameRegistrationHelp3161;
            TimingAnalysisLabel.ForeColor = StudioTheme.Muted;
        }

        private void ShowTimingAnalysis(KeyboardTimingAnalysis analysis)
        {
            if (analysis == null) return;
            displayedTimingAnalysis = analysis;
            TimingAnalysisLabel.Text = (analysis.PlaybackMode == KeyboardPlaybackMode.ReliableInput
                ? "Разрешено замедление · начальный темп " + analysis.EffectiveTempoPercent.ToString("0.##") + "%\n" : "")
                + analysis.Summary
                + (analysis.PlaybackMode == KeyboardPlaybackMode.ReliableInput ? "\n" + OptionalSlowdownHelp3162 : "")
                + "\n" + StableGameRegistrationHelp3161
                + "\nЭто расчёт очереди клавиш; пинг и приём нот игрой не измерены.";
            TimingAnalysisLabel.ForeColor = analysis.IsOverloaded ? StudioTheme.Error : StudioTheme.Muted;
            RefreshOutputSummary();
        }

        private async Task PreparePlaybackOutputAsync(bool analyzeSong, CancellationToken token)
        {
            Autoplayer.OutputRoute = PlaybackOutputRoute.Keyboard;
            Autoplayer.SendKeyboardInput = true;
            Autoplayer.AutoTuneKeyboard = AutoTuneKeyboardCheckBox.Checked;
            if (AutoTuneKeyboardCheckBox.Checked && analyzeSong && Autoplayer.HasPlayableSong)
            {
                SetPlaylistStatus("Подготавливаю партию и проверяю тайминги… " + stopKey + " — отмена.", false);
                // Preparation must match the plan the user has just seen in either mode.
                // Applying auto timings here rewrites manual-note hold durations
                // and would rebuild a different timeline after that preflight.
                KeyboardTimingAnalysis analysis = await Autoplayer.AnalyzeKeyboardTimingAsync(token);
                token.ThrowIfCancellationRequested();
                ShowTimingAnalysis(analysis);
                // Analyze preserves the document, unlike Apply, and therefore
                // also returns overloaded plans for inspection. Starting a game
                // must still refuse them before selecting or focusing its window.
                if (analysis.IsOverloaded) throw new AutoplayerException(analysis.Summary);
                RefreshDeviceTimingFields();
            }
            else if (!AutoTuneKeyboardCheckBox.Checked)
            {
                ApplyManualKeyboardProfile();
                RefreshDeviceTimingFields();
                if (analyzeSong && Autoplayer.KeyboardMode == KeyboardPlaybackMode.ReliableInput && Autoplayer.HasPlayableSong)
                {
                    var analysis = await Autoplayer.AnalyzeKeyboardTimingAsync(token);
                    token.ThrowIfCancellationRequested();
                    ShowTimingAnalysis(analysis);
                    if (analysis.IsOverloaded)
                        throw new InvalidOperationException("Партия не помещается в выбранные интервалы. Измените ручные тайминги или явно включите автоподбор в настройках исполнения, затем повторите подготовку.");
                }
            }
        }

        private void SetPlaybackOptionAvailability(bool busy)
        {
            if (!playbackOptionsReady) return;
            bool timed = Autoplayer.IsTimedSong;
            NoteTextBox.ReadOnly = busy || timed;
            MidiTempoPercentBox.Enabled = OriginalMidiTempoButton.Enabled = !busy && timed;
            ManualNotationButton.Enabled = !busy && (!timed || NoteTextBox.TextLength > 0);
            NormalDelayBox.Enabled = FastDelayBox.Enabled = LowerTempoButton.Enabled = RaiseTempoButton.Enabled = !busy && !timed;
            ApplyTempoToCustomizationCheckBox.Enabled = !busy && !timed;
            FindBpmButton.Enabled = !busy && !timed && !bpmLookupBusy;
            AutoTuneKeyboardCheckBox.Enabled = AutoTimingButton.Enabled = !busy;
            KeyboardModeComboBox.Enabled = !busy;
            SingleKeyHoldBox.Enabled = ChordDelayBox.Enabled = MaxNotesBox.Enabled = BurstGapBox.Enabled = !busy && !AutoTuneKeyboardCheckBox.Checked;
            SetGenreCatalogAvailability(busy);
        }

        private bool IsGenreCatalogBrowsingBlocked()
        { return IsCatalogBrowsingBlocked() || catalogCacheCleanup311; }

        private void SetGenreCatalogAvailability(bool documentBusy)
        {
            bool blocked = IsGenreCatalogBrowsingBlocked();
            bool loading = genreCatalogReadCancellation != null;
            bool canceling = loading && genreCatalogReadCancellation.IsCancellationRequested;
            var genre = GenreComboBox.SelectedItem as VirtualPianoGenre;
            genreSelectGroup.Enabled = genreArtistGroup.Enabled = genreSongGroup.Enabled = !blocked;
            GenreComboBox.Enabled = ArtistListBox.Enabled = GenreSongListBox.Enabled = !blocked;
            LoadGenreButton.Text = loading ? (canceling ? "Отмена…" : "Отмена") : "Показать песни";
            LoadGenreButton.Enabled = !blocked && !canceling && (loading || genre != null);
            LoadMoreGenreButton.Enabled = !blocked && !loading && genreHasMore
                && genre != null && genre.UrlPath == genreLoadedPath;
            LoadGenreSongButton.Enabled = !documentBusy && !catalogCacheCleanup311
                && GenreSongListBox.SelectedItem is VirtualPianoCategorySong;
            GenreAppendCheckBox.Enabled = !documentBusy && !catalogCacheCleanup311;
        }

        private async Task StopGenreCatalogReadAsync()
        {
            genreCatalogReadCancellation?.Cancel();
            await genreCatalogReadTask;
        }

        private Task LoadGenrePageAsync(bool append)
        {
            if (IsGenreCatalogBrowsingBlocked() || genreCatalogReadCancellation != null) return Task.FromResult(0);
            var genre = GenreComboBox.SelectedItem as VirtualPianoGenre;
            if (genre == null) { SetGenreStatus("Выберите жанр.", true); return Task.FromResult(0); }
            if (append && (!genreHasMore || genre.UrlPath != genreLoadedPath)) return Task.FromResult(0);
            int pageNumber = append ? genreLoadedPage + 1 : 1;
            var cancellation = CancellationTokenSource.CreateLinkedTokenSource(lifetimeCancellation.Token);
            genreCatalogReadCancellation = cancellation;
            int generation = ++genreCatalogRequestGeneration;
            SetGenreStatus("Загружаю «" + genre.DisplayName + "», страница " + pageNumber + "…", false);
            SetDocumentBusyControls();
            genreCatalogReadTask = ExecuteGenreCatalogReadAsync(genre.UrlPath, pageNumber, append, generation, cancellation);
            return genreCatalogReadTask;
        }

        private async Task ExecuteGenreCatalogReadAsync(string genrePath, int pageNumber, bool append,
            int generation, CancellationTokenSource cancellation)
        {
            try
            {
                VirtualPianoCatalogPage page = await genreCatalogPageFetcher(genrePath, pageNumber, cancellation.Token);
                cancellation.Token.ThrowIfCancellationRequested();
                if (isClosing || IsDisposed || generation != genreCatalogRequestGeneration
                    || (GenreComboBox.SelectedItem as VirtualPianoGenre)?.UrlPath != genrePath) return;
                if (page == null || page.Page != pageNumber)
                    throw new InvalidOperationException("Сайт вернул другую страницу каталога. Повторите загрузку.");
                // Selection can change while the request runs. Preserve the current selection,
                // not the one that happened to be highlighted before the network request.
                ApplyGenreCatalogPage(page, genrePath, append,
                    append ? ArtistListBox.SelectedItem as string : AllArtistsEntry,
                    append ? (GenreSongListBox.SelectedItem as VirtualPianoCategorySong)?.Url : null);
            }
            catch (OperationCanceledException)
            {
                if (!isClosing && !IsDisposed && generation == genreCatalogRequestGeneration)
                    SetGenreStatus("Загрузка отменена. Загруженный список и текущая композиция сохранены.", false);
            }
            catch (Exception error)
            {
                if (!isClosing && !IsDisposed && generation == genreCatalogRequestGeneration)
                    SetGenreStatus("Не удалось загрузить каталог: " + error.Message + " Загруженный список и текущая композиция сохранены.", true);
            }
            finally
            {
                if (ReferenceEquals(genreCatalogReadCancellation, cancellation)) genreCatalogReadCancellation = null;
                cancellation.Dispose();
                if (!isClosing && !IsDisposed) SetDocumentBusyControls();
            }
        }

        private void ApplyGenreCatalogPage(VirtualPianoCatalogPage page, string genrePath, bool append, string artist, string selectedSongUrl)
        {
            if (append && (genrePath != genreLoadedPath || page.Page != genreLoadedPage + 1))
                throw new InvalidOperationException("Следующая страница не соответствует открытому жанру. Повторите загрузку каталога.");
            List<VirtualPianoCategorySong> combined = (append ? genreSongs.Concat(page.Songs) : page.Songs)
                .GroupBy(song => song.Url, StringComparer.OrdinalIgnoreCase).Select(group => group.First()).ToList();
            if (append && page.Songs.Count > 0 && combined.Count == genreSongs.Count)
                throw new InvalidOperationException("Сайт повторил уже загруженную страницу. Нажмите «Загрузить ещё», чтобы повторить попытку.");
            genreSongs = combined;
            genreLoadedPath = genrePath;
            genreLoadedPage = page.Page;
            genreHasMore = page.Songs.Count > 0 && page.HasMore;
            ArtistListBox.BeginUpdate();
            try
            {
                ArtistListBox.Items.Clear();
                ArtistListBox.Items.Add(AllArtistsEntry);
                foreach (string name in VirtualPianoImporter.GetDistinctArtists(combined)) ArtistListBox.Items.Add(name);
                int artistIndex = ArtistListBox.Items.IndexOf(artist ?? AllArtistsEntry);
                ArtistListBox.SelectedIndex = Math.Max(0, artistIndex);
            }
            finally { ArtistListBox.EndUpdate(); }
            if (selectedSongUrl != null)
                foreach (var item in GenreSongListBox.Items.Cast<VirtualPianoCategorySong>())
                    if (string.Equals(item.Url, selectedSongUrl, StringComparison.OrdinalIgnoreCase)) { GenreSongListBox.SelectedItem = item; break; }
            SetGenreStatus(combined.Count == 0 ? "В этом жанре пока нет композиций. Выберите другой жанр."
                : combined.Count + " композиций · страница " + genreLoadedPage
                    + (genreHasMore ? " · ещё доступны" : " · каталог загружен"), false);
            SetDocumentBusyControls();
        }
    }
}
