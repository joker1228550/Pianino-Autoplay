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
        private PreviewAudioPreferences audioPreferences311;
        private ComboBox audioEndpointSelector311;
        private NumericUpDown audioVolumeDraft311;
        private Label audioDeviceStatus311;
        private int audioEnumeration311;
        private bool audioDeviceTest311;

        private void LoadPreviewAudioPreferences311()
        {
            if (audioPreferences311 != null) return;
            string warning;
            audioPreferences311 = PreviewAudioPreferencesStore.Current.Load(out warning);
            previewVolume.Value = audioPreferences311.VolumePercent;
            previewVolumeLabel.Text = "Громкость " + previewVolume.Value + "%";
            if (!string.IsNullOrEmpty(warning)) System.Diagnostics.Trace.TraceWarning(warning);
        }

        partial void PopulatePreviewSettings311(FlowLayoutPanel panel)
        {
            LoadPreviewAudioPreferences311();
            audioEndpointSelector311 = new StudioComboBox { Name = "AudioOutputSettings311", Width = 380,
                AccessibleName = "Устройство предпросмотра" };
            audioVolumeDraft311 = new NumericUpDown { Name = "AudioVolumeSettings311", Minimum = 0, Maximum = 100,
                Value = previewVolume.Value, Width = 110, AccessibleName = "Громкость предпросмотра в процентах" };
            audioDeviceStatus311 = new Label { AutoSize = true, MaximumSize = new Size(600, 0), Text = "Чтение аудиоустройств…" };
            AddSettingsRow311(panel, "Аудиовыход", audioEndpointSelector311,
                "Применяется к следующему прослушиванию. Отключённый выбранный выход не заменяется другим автоматически.");
            AddSettingsRow311(panel, "Громкость, %", audioVolumeDraft311,
                "Влияет только на звук на этом компьютере, а не на отправку клавиш в игру.");
            AddSettingsAction311(panel, "Проверить / остановить звук", "Короткие три ноты на выбранном выходе. Настройки для пробы сохранять не требуется.", TestAudioDevice311Async, false, allowReentry: true);
            AddSettingsAction311(panel, "Обновить список устройств", "Используйте после подключения наушников или динамиков.", () => RefreshAudioEndpoints311Async(true), false);
            // The live status follows the same bounded card layout as the
            // other settings, including width changes and asynchronous text.
            AddSettingsRow311(panel, "Состояние аудиовыхода", audioDeviceStatus311);
            RegisterSettingsTransaction311(ApplyAudioPreferences311, () => {
                if (audioDeviceTest311) localPreviewCancellation?.Cancel();
                RefreshPreviewSettings311();
            }, ValidateAudioDraft311);
            RefreshPreviewSettings311();
        }

        partial void RefreshPreviewSettings311()
        {
            if (audioEndpointSelector311 == null) return;
            string warning;
            audioPreferences311 = PreviewAudioPreferencesStore.Current.Load(out warning);
            RunSettingsRefresh311(() => audioVolumeDraft311.Value = previewVolume.Value);
            if (!string.IsNullOrEmpty(warning)) SetAudioSettingsStatus311(warning, true);
            _ = RefreshAudioEndpoints311Async(false);
        }

        private async Task RefreshAudioEndpoints311Async(bool preserveDraft)
        {
            if (audioEndpointSelector311 == null || isClosing) return;
            int generation = ++audioEnumeration311;
            var selected = preserveDraft ? audioEndpointSelector311.SelectedItem as PreviewAudioEndpoint : null;
            string wanted = selected == null ? audioPreferences311.DeviceKey : selected.Key;
            string wantedName = selected == null ? audioPreferences311.DeviceName : selected.Name;
            audioEndpointSelector311.Enabled = false;
            SetAudioSettingsStatus311("Чтение аудиоустройств…", false);
            try
            {
                var endpoints = await Task.Run(() => PreviewAudioDeviceCatalog.Enumerate());
                if (isClosing || IsDisposed || generation != audioEnumeration311 || audioEndpointSelector311.IsDisposed) return;
                var chosen = endpoints.FirstOrDefault(x => string.Equals(x.Key, wanted, StringComparison.OrdinalIgnoreCase));
                if (chosen == null)
                {
                    chosen = new PreviewAudioEndpoint { Key = wanted, Name = string.IsNullOrWhiteSpace(wantedName) ? "Сохранённый аудиовыход" : wantedName, Available = false };
                    endpoints.Add(chosen);
                }
                RunSettingsRefresh311(() => {
                    audioEndpointSelector311.BeginUpdate();
                    try { audioEndpointSelector311.Items.Clear(); audioEndpointSelector311.Items.AddRange(endpoints.Cast<object>().ToArray()); audioEndpointSelector311.SelectedItem = chosen; }
                    finally { audioEndpointSelector311.EndUpdate(); }
                });
                SetAudioSettingsStatus311(Environment.OSVersion.Platform != PlatformID.Win32NT
                    ? "Выбор физического аудиоустройства доступен в Windows."
                    : chosen.Available ? "Устройство выбрано. Изменения сохраняются кнопкой «Применить раздел»."
                    : "Сохранённый выход сейчас недоступен. Подключите его или выберите другой.", !chosen.Available);
            }
            catch (Exception error)
            {
                if (!isClosing && !IsDisposed && generation == audioEnumeration311)
                    SetAudioSettingsStatus311("Не удалось получить устройства: " + error.Message, true);
            }
            finally
            {
                if (!isClosing && !IsDisposed && generation == audioEnumeration311 && !audioEndpointSelector311.IsDisposed)
                    audioEndpointSelector311.Enabled = true;
            }
        }

        private PreviewAudioPreferences AudioDraft311()
        {
            var selected = audioEndpointSelector311.SelectedItem as PreviewAudioEndpoint;
            if (selected == null) throw new InvalidOperationException("Дождитесь списка и выберите аудиовыход.");
            return new PreviewAudioPreferences { DeviceKey = selected.Key, DeviceName = selected.Name, VolumePercent = (int)audioVolumeDraft311.Value };
        }
        private void ValidateAudioDraft311()
        {
            PreviewAudioPreferencesStore.Validate(AudioDraft311());
            var selected = (PreviewAudioEndpoint)audioEndpointSelector311.SelectedItem;
            if (!selected.Available && !string.Equals(selected.Key, audioPreferences311.DeviceKey, StringComparison.OrdinalIgnoreCase))
                throw new InvalidOperationException("Выбранный аудиовыход недоступен.");
        }
        private void ApplyAudioPreferences311()
        {
            var next = AudioDraft311();
            PreviewAudioPreferencesStore.Current.Save(next);
            audioPreferences311 = next;
            previewVolume.Value = next.VolumePercent;
            SetAudioSettingsStatus311("Сохранено. Выбранный выход будет использован при следующем прослушивании.", false);
        }
        private void SetAudioSettingsStatus311(string text, bool failed)
        {
            if (audioDeviceStatus311 == null || audioDeviceStatus311.IsDisposed) return;
            audioDeviceStatus311.Text = text;
            audioDeviceStatus311.ForeColor = failed ? StudioTheme.Error : StudioTheme.Muted;
        }

        private async Task TestAudioDevice311Async()
        {
            if (audioDeviceTest311) { await StopLocalPreviewAsync(); return; }
            if (IsDocumentBusy()) { SetAudioSettingsStatus311("Сначала остановите исполнение или дождитесь подготовки.", false); return; }
            PreviewAudioPreferences draft;
            try { draft = AudioDraft311(); ValidateAudioDraft311(); }
            catch (Exception error) { SetAudioSettingsStatus311(error.Message, true); return; }
            if (draft.VolumePercent == 0) { SetAudioSettingsStatus311("Громкость равна 0%. Увеличьте её перед пробой.", false); return; }
            var cancellation = CancellationTokenSource.CreateLinkedTokenSource(lifetimeCancellation.Token);
            audioDeviceTest311 = true;
            localPreviewCancellation = cancellation;
            localPreviewFromCatalog = false;
            localPreviewTask = RunAudioDeviceTest311Async(draft, cancellation);
            SetDocumentBusyControls();
            await localPreviewTask;
        }

        private async Task RunAudioDeviceTest311Async(PreviewAudioPreferences preferences, CancellationTokenSource owner)
        {
            ILocalPreviewSession session = null;
            await Task.Yield();
            try
            {
                owner.Token.ThrowIfCancellationRequested();
                var notes = new List<TimedNoteEvent>();
                int[] pitches = { 60, 64, 67 };
                for (int index = 0; index < pitches.Length; index++)
                {
                    char character;
                    PianoKeyboardLayout.TryGetCharacter(pitches[index], out character);
                    notes.Add(new TimedNoteEvent { StartMs = index * 280, DurationMs = 240, MidiNoteNumber = pitches[index], Velocity = 80, Character = character });
                }
                var document = new SongDocument { TimedNotes = notes, DurationMs = 850, NormalDelayMs = 200 };
                document.Notes = SongDocumentCodec.BuildTimedNotation(notes);
                var prepared = SongDocumentCodec.Prepare(document);
                session = new LocalPianoPreviewSession(() => new WaveOutPreviewAudioDevice(preferences.DeviceKey)) { Volume = preferences.VolumePercent / 100f };
                localPreviewSession = session;
                SetAudioSettingsStatus311("Проверка звука… Нажмите ещё раз, чтобы остановить.", false);
                await session.PlayAsync(prepared, owner.Token);
                if (!isClosing) SetAudioSettingsStatus311("Проба завершена. Если звук не слышен, проверьте громкость Windows и выбранный выход.", false);
            }
            catch (OperationCanceledException) { if (!isClosing) SetAudioSettingsStatus311("Проверка звука остановлена.", false); }
            catch (Exception error) { if (!isClosing) SetAudioSettingsStatus311("Не удалось проверить звук: " + error.Message, true); }
            finally
            {
                try { session?.Dispose(); }
                catch (Exception error) { if (!isClosing) SetAudioSettingsStatus311("Ошибка освобождения аудиоустройства: " + error.Message, true); }
                localPreviewSession = null;
                localPreviewCancellation = null;
                audioDeviceTest311 = false;
                owner.Dispose();
                if (!isClosing && !IsDisposed) SetDocumentBusyControls();
            }
        }

        private async Task FlushPreviewAudioPreferences311Async()
        {
            if (audioPreferences311 == null) return;
            var snapshot = audioPreferences311.Clone(); snapshot.VolumePercent = previewVolume.Value;
            try { await Task.Run(() => PreviewAudioPreferencesStore.Current.Save(snapshot)); }
            catch (Exception error) { System.Diagnostics.Trace.TraceWarning("Сохранение громкости: " + error.Message); }
        }
    }
}
