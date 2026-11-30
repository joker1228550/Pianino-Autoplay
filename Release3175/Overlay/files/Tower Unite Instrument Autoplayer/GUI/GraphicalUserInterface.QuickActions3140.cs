using System;
using System.Drawing;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private readonly StudioButton quickActionsButton3140 = new StudioButton { Name = "QuickActionsButton3140",
            Text = "Найти действие", AccessibleName = "Найти действие или раздел. Control K",
            AccessibleDescription = "Поиск по разделам приложения и основным действиям", Compact = true };
        private bool quickActionsOpen3140;

        internal static QuickAction3140[] CreateQuickActions3140()
        {
            return new[] {
                new QuickAction3140("studio", "Студия и библиотека", "Композиции, подборки и воспроизведение", "главная плейлист избранное поиск локальный музыка"),
                new QuickAction3140("midi", "Каталог MIDI", "Поиск композиций и сохранённые MIDI", "online sequencer онлайн скачать миди"),
                new QuickAction3140("sheet", "Каталог нот", "Ноты по исполнителю и жанру", "virtual piano песни листы"),
                new QuickAction3140("import", "Импорт композиции", "Открыть MIDI, текстовые ноты или ссылку", "файл загрузить добавить вставить"),
                new QuickAction3140("queue", "Очередь воспроизведения", "Посмотреть порядок и изменить временную очередь", "следующая далее играть"),
                new QuickAction3140("continue", "Продолжить работу", "Вернуться к сохранённой композиции или версии", "восстановить сеанс черновик история"),
                new QuickAction3140("audio", "Звук и предпросмотр", "Пианино, громкость и устройство вывода", "пиано аудио наушники динамики прослушивание"),
                new QuickAction3140("interface", "Вид интерфейса", "Размер текста, плотность и помощник", "настройки шрифт масштаб дизайн оформление"),
                new QuickAction3140("keys", "Исполнение и клавиши", "Клавиши запуска и остановки, настройка игры", "горячие f2 f3 профиль задержка калибровка"),
                new QuickAction3140("stable-input", StableGameInputCaption3161, "Проверить партию с выбранным темпом и текущими настройками", "игра подготовка темп пропуски съедает сжёвывает ноты задержка пинг нажатия"),
                new QuickAction3140("updates", "Обновления приложения", "Проверить новую версию и управлять обновлением", "версия скачать установка перезапуск откат google drive"),
                new QuickAction3140("storage", DiagnosticHubCaption3174, "Полный отчёт, записи звука и очистка кэша в одном окне", "память кеш место папка журналы лог проблема диагностика отчёт отчет запись звук"),
                new QuickAction3140("library", "Настройки библиотеки", "Импорт, резервная копия и восстановление", "архив экспорт сохранить"),
                new QuickAction3140("preview", "Монитор клавиш", "Прослушать композицию и увидеть нажатые клавиши", "пианино предпросмотр звук пауза"),
                new QuickAction3140("composition", "Параметры текущей композиции", "Темп, дорожки и подготовка к исполнению", "партия скорость midi интервал задержка"),
                new QuickAction3140("notation", "Ноты и паузы", "Настроить длительности и обозначения", "символы синтаксис аккорды"),
                new QuickAction3140("sources", "Источники нот", "Открыть подборки и справку по импорту", "помощь ссылки сайты")
            };
        }

        private async Task ShowQuickActions3140Async()
        {
            if (quickActionsOpen3140 || isClosing || IsDisposed) return;
            quickActionsOpen3140 = true;
            string selected = null;
            try
            {
                using (var form = new QuickActionsForm3140(CreateQuickActions3140()))
                    if (form.ShowDialog(this) == DialogResult.OK) selected = form.SelectedActionId;
            }
            catch (Exception error)
            {
                if (!isClosing && !IsDisposed) SetPlaylistStatus("Не удалось открыть поиск действий: " + error.Message, true);
                return;
            }
            finally { quickActionsOpen3140 = false; }
            if (isClosing || IsDisposed || selected == null) return;
            try
            {
                switch (selected)
                {
                    case "studio": tabControl1.SelectedTab = MainTabPage; break;
                    case "midi": tabControl1.SelectedTab = MidiFilesTabPage; onlineSearch.Focus(); break;
                    case "sheet": tabControl1.SelectedTab = GenreTabPage; break;
                    case "import": tabControl1.SelectedTab = VirtualPianoTabPage; break;
                    case "queue": await ShowPlaylistQueueAsync(); break;
                    case "continue": await GuardWorkbenchAsync(ShowContinueWork311Async); break;
                    case "audio": OpenSettingsSection311("preview"); break;
                    case "interface": OpenSettingsSection311("interface"); break;
                    case "keys": OpenSettingsSection311("execution"); break;
                    case "stable-input": await GuardWorkbenchAsync(PrepareStableGameInput3161Async); break;
                    case "updates": await OpenUpdateManagerAsync(); break;
                    case "storage": await OpenDiagnosticsAsync(); break;
                    case "library": OpenSettingsSection311("library"); break;
                    case "preview": tabControl1.SelectedTab = PianoOnlineTabPage; break;
                    case "composition": await GuardWorkbenchAsync(OpenCompositionSettings311Async); break;
                    case "notation": tabControl1.SelectedTab = CustomizeTabButton; break;
                    case "sources": tabControl1.SelectedTab = NotesTabPage; break;
                }
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { if (!isClosing && !IsDisposed) SetPlaylistStatus("Не удалось открыть действие: " + error.Message, true); }
        }

        protected override bool ProcessCmdKey(ref Message msg, Keys keyData)
        {
            bool capturing = (StartKeyTextBox != null && StartKeyTextBox.ContainsFocus)
                || (StopKeyTextBox != null && StopKeyTextBox.ContainsFocus)
                || (settingsStartKey311 != null && settingsStartKey311.ContainsFocus)
                || (settingsStopKey311 != null && settingsStopKey311.ContainsFocus);
            if (keyData == (Keys.Control | Keys.K) && !capturing)
            { _ = ShowQuickActions3140Async(); return true; }
            return base.ProcessCmdKey(ref msg, keyData);
        }
    }
}
