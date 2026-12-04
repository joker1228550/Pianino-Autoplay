using System;
using System.Text.RegularExpressions;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    [Flags]
    internal enum UserFacingIssueActions3130
    {
        None = 0, Retry = 1, OpenSaved = 2, OpenSite = 4, SelectGame = 8,
        AudioSettings = 16, SelectFile = 32, OpenStorage = 64
    }

    // Presentation only: the caller retains logging, operation ownership and
    // the exact diagnostic text. Describing an issue never performs recovery.
    internal sealed class UserFacingIssue3130
    {
        private static readonly Regex DiagnosticCode = new Regex(@"\bP-[0-9A-F]{6,16}\b",
            RegexOptions.IgnoreCase | RegexOptions.CultureInvariant, TimeSpan.FromMilliseconds(100));
        internal string Summary { get; private set; }
        internal string Details { get; private set; }
        internal string Code { get; private set; }
        internal UserFacingIssueActions3130 Actions { get; private set; }
        internal string DisplayText { get { return Summary + (Code.Length == 0 ? "" : " · код " + Code); } }

        private UserFacingIssue3130(string summary, string details, UserFacingIssueActions3130 actions)
        {
            Summary = summary; Details = details; Actions = actions; Code = "";
            try { var match = DiagnosticCode.Match(details); if (match.Success) Code = match.Value.ToUpperInvariant(); }
            catch (RegexMatchTimeoutException) { /* The complete details still retain any diagnostic code. */ }
        }

        internal static UserFacingIssue3130 Describe(string context, string details)
        {
            details = details ?? "";
            // Classify a bounded prefix; the unabridged details are still kept.
            string text = (details.Length > 16384 ? details.Substring(0, 16384) : details).ToLowerInvariant();
            context = (context ?? "general").ToLowerInvariant();
            bool catalog = Has(context, "catalog", "каталог");
            bool preview = Has(context, "preview", "прослуш", "аудио") || Has(text, "не удалось прослуш", "не удалось изменить прослушивание");
            bool updates = Has(context, "updat", "обновлен");
            UserFacingIssueActions3130 catalogActions = UserFacingIssueActions3130.Retry
                | UserFacingIssueActions3130.OpenSaved | UserFacingIssueActions3130.OpenSite;

            if (catalog && text.StartsWith("композиция сохранена в «все композиции»:", StringComparison.Ordinal)
                && Has(text, ". подборка назначения удалена;"))
                return New("Подборка назначения удалена. Композиция сохранена в «Все композиции».",
                    UserFacingIssueActions3130.OpenSaved, details);
            if (catalog && Has(text, "показана сохранённая страница"))
                return New("Показана сохранённая страница. Обновить каталог не удалось.", catalogActions, details);
            bool accessChallenge = HasStandaloneStatus(text, "403")
                || Has(text, "проверку доступа", "проверки доступа", "проверку в браузере", "captcha", "challenge required");
            if (catalog && accessChallenge && Has(text, "время ожидания браузера истекло"))
                return New("Сайт запросил проверку; ожидание браузера истекло. Откройте сайт и повторите загрузку.", catalogActions, details);
            if (accessChallenge)
                return New("Сайт запросил проверку доступа.", catalog ? catalogActions : UserFacingIssueActions3130.OpenSite, details);
            if (Has(context, "studio", "студи") && Has(text, "для этой партии остаётся перегрузка",
                "не найден клавиатурный план с достаточным запасом", "ручные настройки устойчивого ввода не помещаются в этот темп"))
                return New("Партия слишком плотная для этого темпа. Уменьшите темп или число дорожек.", UserFacingIssueActions3130.None, details);
            if (Has(text, "игровое окно", "окно игры", "целевое окно", "выберите игру", "target window"))
                return New("Выберите игровое окно для исполнения.", UserFacingIssueActions3130.SelectGame, details);
            if (Has(text, "аудио", "звуков", "audio", "waveout", "wasapi", "preview", "прослуш")
                && Has(text, "устройств", "выход", "device", "driver", "hresult", "waveout"))
                return New("Аудиоустройство недоступно. Выберите другой выход.", UserFacingIssueActions3130.AudioSettings | UserFacingIssueActions3130.Retry, details);
            if (Has(text, "недостаточно места", "свободного места", "disk full", "no space left"))
                return New("Недостаточно свободного места для операции.", UserFacingIssueActions3130.OpenStorage, details);
            if (Has(text, "доступ на запись", "отказано в доступе", "access to the path", "unauthorizedaccessexception", "permission denied"))
                return New("Нет доступа к папке данных. Проверьте доступ на запись.", UserFacingIssueActions3130.OpenStorage | UserFacingIssueActions3130.Retry, details);
            if (Has(text, "слишком длинный путь", "path too long", "pathtoolongexception"))
                return New("Не удалось открыть папку: слишком длинный путь.", UserFacingIssueActions3130.OpenStorage, details);
            if (Has(text, "вставьте ссылку", "нужна ссылка", "некорректная ссылка", "нужна страница каталога"))
                return New("Проверьте ссылку на композицию или каталог.", UserFacingIssueActions3130.OpenSite, details);
            if (Has(text, "noteon", "noteoff", "pitchbend", "некорректные midi", "invalid midi"))
                return New("В композиции обнаружены некорректные MIDI-события.", UserFacingIssueActions3130.SelectFile, details);
            if (Has(text, "файл не найден", "filenotfoundexception", "could not find file", "файл отсутствует"))
                return New("Файл композиции недоступен. Выберите его заново.", UserFacingIssueActions3130.SelectFile, details);
            if (Has(text, "подключиться", "подключение", "соединение", "сервер", "timeout", "timed out", "no data", "socketexception", "http 5", "интернет", "сеть недоступна"))
            {
                if (catalog) return New("Каталог временно недоступен.", catalogActions, details);
                if (updates) return New("Не удалось связаться с сервером обновлений.", UserFacingIssueActions3130.Retry, details);
                return New("Не удалось подключиться. Проверьте соединение.", UserFacingIssueActions3130.Retry, details);
            }
            if (catalog && Has(text, "восстановить каталог")) return New("Сохранённый вид каталога недоступен. Начните новый поиск.",
                UserFacingIssueActions3130.Retry | UserFacingIssueActions3130.OpenSaved, details);
            if (preview) return New("Не удалось начать прослушивание.", UserFacingIssueActions3130.Retry | UserFacingIssueActions3130.AudioSettings, details);
            if (Has(text, "не удалось загрузить:")) return New("Не удалось загрузить композицию.", UserFacingIssueActions3130.SelectFile, details);
            if (catalog) return New("Не удалось выполнить действие в каталоге.", catalogActions, details);
            if (Has(context, "import", "импорт")) return New("Не удалось загрузить композицию.", UserFacingIssueActions3130.SelectFile, details);
            if (Has(context, "playlist", "плейлист", "библиотек")) return New("Не удалось изменить библиотеку.", UserFacingIssueActions3130.Retry, details);
            if (updates) return New("Не удалось завершить обновление.", UserFacingIssueActions3130.Retry, details);
            return New("Не удалось завершить действие. Откройте подробности.", UserFacingIssueActions3130.None, details);
        }

        private static UserFacingIssue3130 New(string summary, UserFacingIssueActions3130 actions, string details)
        { return new UserFacingIssue3130(summary, details, actions); }
        private static bool Has(string value, params string[] parts)
        { foreach (string part in parts) if (value.IndexOf(part, StringComparison.Ordinal) >= 0) return true; return false; }
        private static bool HasStandaloneStatus(string value, string status)
        {
            for (int start = 0; start < value.Length;)
            {
                int index = value.IndexOf(status, start, StringComparison.Ordinal);
                if (index < 0) return false;
                int end = index + status.Length;
                if ((index == 0 || !char.IsLetterOrDigit(value[index - 1]))
                    && (end == value.Length || !char.IsLetterOrDigit(value[end]))) return true;
                start = end;
            }
            return false;
        }
    }
}
