using System.Threading;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal enum PlaybackStopCause3175
    {
        None = 0,
        UnspecifiedCancellation,
        StopButton,
        Shortcut,
        TabChanged,
        ApplicationClosing,
        PlaylistNavigation,
        DocumentChanged,
        FocusLost,
        PlaybackError
    }

    // A signal belongs to one owner, never to the next playback. The first
    // accepted request survives cancellation callbacks and final cleanup.
    internal sealed class PlaybackStopSignal3175
    {
        private int cause;
        internal PlaybackStopCause3175 Cause { get { return (PlaybackStopCause3175)Volatile.Read(ref cause); } }
        internal PlaybackStopCause3175 CancellationCause
        { get { var value = Cause; return value == PlaybackStopCause3175.None ? PlaybackStopCause3175.UnspecifiedCancellation : value; } }
        internal void Record(PlaybackStopCause3175 value)
        {
            if (value != PlaybackStopCause3175.None)
                Interlocked.CompareExchange(ref cause, (int)value, (int)PlaybackStopCause3175.None);
        }
        internal static string Code(PlaybackStopCause3175 value)
        {
            switch (value)
            {
                case PlaybackStopCause3175.StopButton: return "stop_button";
                case PlaybackStopCause3175.Shortcut: return "stop_shortcut";
                case PlaybackStopCause3175.TabChanged: return "tab_changed";
                case PlaybackStopCause3175.ApplicationClosing: return "application_closing";
                case PlaybackStopCause3175.PlaylistNavigation: return "playlist_navigation";
                case PlaybackStopCause3175.DocumentChanged: return "document_changed";
                case PlaybackStopCause3175.FocusLost: return "target_focus_lost";
                case PlaybackStopCause3175.PlaybackError: return "playback_error";
                case PlaybackStopCause3175.None: return "completed";
                default: return "unspecified_cancellation";
            }
        }
        internal static string Description(PlaybackStopCause3175 value)
        {
            switch (value)
            {
                case PlaybackStopCause3175.StopButton: return "Остановлено кнопкой «Стоп».";
                case PlaybackStopCause3175.Shortcut: return "Остановлено горячей клавишей.";
                case PlaybackStopCause3175.TabChanged: return "Остановлено при переходе в другой раздел.";
                case PlaybackStopCause3175.ApplicationClosing: return "Остановлено при закрытии программы.";
                case PlaybackStopCause3175.PlaylistNavigation: return "Остановлено при переходе к другой композиции плейлиста.";
                case PlaybackStopCause3175.DocumentChanged: return "Остановлено: композиция изменилась во время подготовки.";
                case PlaybackStopCause3175.FocusLost: return "Остановлено: выбранное окно игры потеряло фокус.";
                default: return "Воспроизведение отменено. Источник отмены не указан.";
            }
        }
    }
}
