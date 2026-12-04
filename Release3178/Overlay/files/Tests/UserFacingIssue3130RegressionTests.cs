using System;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class UserFacingIssue3130RegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        const string details = "Не удалось получить каталог. Способ 1: HTTP 403; нужна проверка в браузере.\nStack trace retained. · код P-DBFB78ABE3";
        var issue = UserFacingIssue3130.Describe("catalog", details);
        check(issue.Summary.Contains("проверку доступа") && issue.Summary.Length < 180 && !issue.Summary.Contains("Stack trace"),
            "catalog access challenges produce a short explanation instead of a raw technical paragraph");
        check(issue.Details == details && issue.Code == "P-DBFB78ABE3" && issue.DisplayText.EndsWith(" · код P-DBFB78ABE3", StringComparison.Ordinal),
            "the complete original diagnostic and its code remain available behind the short message");
        check(Has(issue, UserFacingIssueActions3130.Retry | UserFacingIssueActions3130.OpenSaved | UserFacingIssueActions3130.OpenSite),
            "a catalog access challenge offers explicit retry, saved compositions and the normal site view");
        const string timedOutChallenge = "Не удалось загрузить: Способ 1: Online Sequencer запросил проверку в браузере (403). "
            + "Способ 2: Время ожидания браузера истекло. Повторите загрузку. Сохранённые композиции остаются доступны.";
        issue = UserFacingIssue3130.Describe("catalog", timedOutChallenge);
        check(issue.Summary.Contains("ожидание браузера истекло") && issue.Summary.Contains("Откройте сайт")
            && issue.Details == timedOutChallenge && Has(issue, UserFacingIssueActions3130.Retry
                | UserFacingIssueActions3130.OpenSaved | UserFacingIssueActions3130.OpenSite),
            "a real challenge followed by browser timeout explains both attempts and keeps normal site/saved/retry actions");
        foreach (string message in new[] {
            "Не удалось проиграть: Для этих настроек не найден клавиатурный план с достаточным запасом. Воспроизведение не начато.",
            "Подготовка к игре: темп 100%. Для этой партии остаётся перегрузка. Проверьте дорожки и темп.",
            "Ручные настройки устойчивого ввода не помещаются в этот темп. Включите автонастройку или уменьшите темп. Воспроизведение не начато." })
        {
            issue = UserFacingIssue3130.Describe("studio", message);
            check(issue.Summary.Contains("плотная") && issue.Summary.Contains("Уменьшите темп")
                && issue.Details == message && issue.Actions == UserFacingIssueActions3130.None,
                "an overloaded keyboard plan retains its actionable tempo explanation instead of the generic completion error");
        }
        issue = UserFacingIssue3130.Describe("catalog", "Не удалось прочитать сведения. Код P-11403FAAB0");
        check(!issue.Summary.Contains("проверку доступа"), "digits inside a diagnostic identifier are not mistaken for HTTP 403");
        issue = UserFacingIssue3130.Describe("catalog", "Показана сохранённая страница от 19.11.2026. Обновление не удалось: HTTP 403");
        check(issue.Summary.Contains("сохранённая страница") && Has(issue, UserFacingIssueActions3130.Retry | UserFacingIssueActions3130.OpenSaved),
            "a failed refresh makes it clear that the cached catalog remains visible and usable");

        const string savedAfterDeletion = "Композиция сохранена в «Все композиции»: Fixture title. Подборка назначения удалена; выберите другую подборку и добавьте композицию повторно. · код P-AABBCC9988";
        issue = UserFacingIssue3130.Describe("catalog", savedAfterDeletion);
        check(issue.Summary.Contains("Подборка назначения удалена") && issue.Summary.Contains("Композиция сохранена")
            && issue.Summary.Contains("Все композиции") && issue.Actions == UserFacingIssueActions3130.OpenSaved,
            "deleting a download destination reports the already saved composition and offers saved music without suggesting another download");
        check(issue.Details == savedAfterDeletion && issue.Code == "P-AABBCC9988" && !issue.Summary.Contains("Fixture title"),
            "the completed-download warning preserves its title and diagnostic code in full details without expanding the inline summary");
        issue = UserFacingIssue3130.Describe("catalog", "Не удалось скачать: композиция сохранена в «Все композиции»: title. Подборка назначения удалена;");
        check(!issue.Summary.Contains("Композиция сохранена") && Has(issue, UserFacingIssueActions3130.Retry),
            "a failed download containing similar words cannot be presented as a successful save");

        AssertAction(check, "studio", "Не выбрано игровое окно для исполнения.", UserFacingIssueActions3130.SelectGame,
            "an execution target error directs the user to select the game");
        AssertAction(check, "preview", "WaveOut device is unavailable. HRESULT: 0x88890004", UserFacingIssueActions3130.AudioSettings,
            "a playback device failure directs the user to sound settings");
        AssertAction(check, "preview", "Звуковое устройство отключено", UserFacingIssueActions3130.AudioSettings,
            "localized audio-device errors select the same recovery action");
        AssertAction(check, "import", "135 is invalid value for parameter of channel event of PitchBend type.", UserFacingIssueActions3130.SelectFile,
            "invalid MIDI events explain the source problem and offer another composition");
        AssertAction(check, "import", "NoteOn без NoteOff — 8", UserFacingIssueActions3130.SelectFile,
            "unbalanced MIDI notes retain their full diagnostics behind an actionable short message");
        AssertAction(check, "playlist", "System.IO.FileNotFoundException: Could not find file C:\\music\\lost.mid", UserFacingIssueActions3130.SelectFile,
            "a missing saved composition offers selecting its file again");
        AssertAction(check, "catalog", "Слишком длинный путь или имя файла.", UserFacingIssueActions3130.OpenStorage,
            "a long-path error directs the user to storage diagnostics");
        AssertAction(check, "playlist", "Access to the path C:\\private\\library.json is denied.", UserFacingIssueActions3130.OpenStorage | UserFacingIssueActions3130.Retry,
            "a persistence permission error explains access instead of exposing a private path in its summary");
        AssertAction(check, "updates", "Недостаточно свободного места на диске", UserFacingIssueActions3130.OpenStorage,
            "a full disk directs the user to storage instead of repeatedly retrying the same download");
        AssertAction(check, "catalog", "Нужна ссылка на композицию", UserFacingIssueActions3130.OpenSite,
            "invalid source input offers the source site without inventing a successful import");
        AssertAction(check, "catalog", "Соединение с сервером прервано: timeout", UserFacingIssueActions3130.Retry | UserFacingIssueActions3130.OpenSaved,
            "a network failure keeps an offline catalog action available");
        AssertAction(check, "updates", "Server connection timed out", UserFacingIssueActions3130.Retry,
            "an update-server timeout offers retry while retaining the original server diagnostic");
        AssertAction(check, "catalog", "Не удалось восстановить каталог: сохранённый вид повреждён.", UserFacingIssueActions3130.Retry | UserFacingIssueActions3130.OpenSaved,
            "a saved-view restore problem offers a new search and saved compositions");

        foreach (string context in new[] { "catalog", "preview", "studio", "playlist", "import", "updates", "general" })
        {
            string raw = "System.NullReferenceException: Object reference not set.\nC:\\private\\logs\\error.txt · код p-aabbcc1122";
            issue = UserFacingIssue3130.Describe(context, raw);
            check(issue.Summary.Length < 180 && !issue.Summary.Contains("C:\\") && issue.Details == raw
                && issue.Code == "P-AABBCC1122", context + " generic errors keep technical details and normalize only the displayed code");
        }
        issue = UserFacingIssue3130.Describe(null, null);
        check(issue.Summary.Length > 0 && issue.Details == "" && issue.Code == "" && issue.Actions == UserFacingIssueActions3130.None,
            "missing optional diagnostics still produce a safe short explanation");
        string large = new string('x', 50000) + "\n · код P-001122AABB";
        issue = UserFacingIssue3130.Describe("catalog", large);
        check(issue.Summary.Length < 180 && issue.Details == large && issue.Code == "P-001122AABB",
            "large diagnostics remain complete while the displayed reason stays bounded and retains a trailing code");
    }
    private static void AssertAction(Action<bool, string> check, string context, string raw,
        UserFacingIssueActions3130 action, string label)
    {
        var issue = UserFacingIssue3130.Describe(context, raw);
        check(Has(issue, action) && issue.Details == raw && issue.Summary.Length < 180 && !issue.Summary.Contains("C:\\"), label);
    }
    private static bool Has(UserFacingIssue3130 issue, UserFacingIssueActions3130 action)
    { return (issue.Actions & action) == action; }
}
