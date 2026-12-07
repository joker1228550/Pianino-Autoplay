using System;
using System.Drawing;

namespace Pianino.DesignReview
{
    public enum NavigationSection { Studio, MidiCatalog, NotesCatalog, Import, YouTubeMidi, Preview, Settings, Help }
    public enum PlaybackActivityStatus { Stopped, Playing, Paused, WaitingForInput, Error }

    public static class NavigationLabels
    {
        public static string Title(NavigationSection section)
        {
            switch (section)
            {
                case NavigationSection.Studio: return "Студия";
                case NavigationSection.MidiCatalog: return "Каталог MIDI";
                case NavigationSection.NotesCatalog: return "Каталог нот";
                case NavigationSection.Import: return "Импорт";
                case NavigationSection.YouTubeMidi: return "YouTube → MIDI";
                case NavigationSection.Preview: return "Предпросмотр";
                case NavigationSection.Settings: return "Настройки";
                default: return "Помощь";
            }
        }

        public static string Hint(NavigationSection section)
        {
            switch (section)
            {
                case NavigationSection.Studio: return "Партитура и игра";
                case NavigationSection.MidiCatalog: return "MIDI-композиции";
                case NavigationSection.NotesCatalog: return "Нотные записи";
                case NavigationSection.Import: return "Файлы и папки";
                case NavigationSection.YouTubeMidi: return "Музыка из видео";
                case NavigationSection.Preview: return "Звук на компьютере";
                case NavigationSection.Settings: return "Параметры студии";
                default: return "Как пользоваться";
            }
        }

        public static string Status(PlaybackActivityStatus status)
        {
            switch (status)
            {
                case PlaybackActivityStatus.Playing: return "Играет";
                case PlaybackActivityStatus.Paused: return "Пауза";
                case PlaybackActivityStatus.WaitingForInput: return "Ждём ноты";
                case PlaybackActivityStatus.Error: return "Ошибка";
                default: return "Остановлено";
            }
        }
    }

    // Review-only state model. A selected navigation page is deliberately not playback state.
    // The session token makes a delayed callback from an old player unable to alter a new one.
    public sealed class NavigationActivity
    {
        private readonly object gate = new object();
        private Guid sessionId;
        private NavigationSection? origin;
        private PlaybackActivityStatus status = PlaybackActivityStatus.Stopped;
        private string compositionName = string.Empty;
        private string errorText = string.Empty;
        public event EventHandler Changed;

        public Guid SessionId { get { lock (gate) return sessionId; } }
        public NavigationSection? Origin { get { lock (gate) return origin; } }
        public PlaybackActivityStatus Status { get { lock (gate) return status; } }
        public string CompositionName { get { lock (gate) return compositionName; } }
        public string ErrorText { get { lock (gate) return errorText; } }
        public bool IsActive { get { return Snapshot().IsActive; } }

        public NavigationPlaybackSnapshot Snapshot()
        {
            lock (gate) return new NavigationPlaybackSnapshot(sessionId, origin, status, compositionName, errorText);
        }

        public Guid Begin(NavigationSection source, string title)
        {
            if (!Enum.IsDefined(typeof(NavigationSection), source)) throw new ArgumentOutOfRangeException("source");
            Guid created = Guid.NewGuid();
            lock (gate)
            {
                sessionId = created;
                origin = source;
                compositionName = string.IsNullOrWhiteSpace(title) ? "Композиция" : title.Trim();
                status = PlaybackActivityStatus.Playing;
                errorText = string.Empty;
            }
            RaiseChanged();
            return created;
        }

        public bool SetStatus(Guid token, PlaybackActivityStatus value, string error = null)
        {
            if (!Enum.IsDefined(typeof(PlaybackActivityStatus), value)) throw new ArgumentOutOfRangeException("value");
            bool changed;
            lock (gate)
            {
                if (token == Guid.Empty || token != sessionId) return false;
                // A terminal session can only be cleared. Restart always receives a new token.
                if ((status == PlaybackActivityStatus.Stopped || status == PlaybackActivityStatus.Error) &&
                    value != PlaybackActivityStatus.Stopped && value != status) return false;
                string nextError = value == PlaybackActivityStatus.Error
                    ? (string.IsNullOrWhiteSpace(error) ? "Не удалось воспроизвести композицию" : error.Trim())
                    : string.Empty;
                changed = value != status || nextError != errorText;
                status = value;
                errorText = nextError;
                if (value == PlaybackActivityStatus.Stopped)
                {
                    changed = changed || origin.HasValue || compositionName.Length != 0;
                    origin = null;
                    compositionName = string.Empty;
                }
            }
            if (changed) RaiseChanged();
            return true;
        }

        private void RaiseChanged()
        {
            EventHandler handler = Changed;
            if (handler != null) handler(this, EventArgs.Empty);
        }
    }

    public sealed class NavigationPlaybackSnapshot
    {
        public Guid SessionId { get; private set; }
        public NavigationSection? Origin { get; private set; }
        public PlaybackActivityStatus Status { get; private set; }
        public string CompositionName { get; private set; }
        public string ErrorText { get; private set; }
        public string OriginTitle { get { return Origin.HasValue ? NavigationLabels.Title(Origin.Value) : string.Empty; } }
        public string StatusName { get { return Status.ToString(); } }
        public string StatusText { get { return NavigationLabels.Status(Status); } }
        public bool IsActive { get { return Status == PlaybackActivityStatus.Playing || Status == PlaybackActivityStatus.Paused || Status == PlaybackActivityStatus.WaitingForInput; } }
        public bool HasBadge { get { return Origin.HasValue && Status != PlaybackActivityStatus.Stopped; } }
        internal NavigationPlaybackSnapshot(Guid token, NavigationSection? source, PlaybackActivityStatus value, string title, string error)
        { SessionId = token; Origin = source; Status = value; CompositionName = title; ErrorText = error; }
    }

    public sealed class NavigationRowSnapshot
    {
        public string Section { get; set; }
        public string Title { get; set; }
        public Rectangle Bounds { get; set; }
        public bool Selected { get; set; }
        public bool PlaybackBadgeVisible { get; set; }
        public string StatusText { get; set; }
        public string AccessibleName { get; set; }
        public bool BackgroundTaskVisible { get; set; }
        public int? BackgroundProgress { get; set; }
        public string BackgroundStatus { get; set; }
    }

    public sealed class NavigationReviewSnapshot
    {
        public string SelectedSection { get; set; }
        public NavigationPlaybackSnapshot Activity { get; set; }
        public double DisplayedAnimationPhase { get; set; }
        public bool AnimationRunning { get; set; }
        public bool ReducedMotion { get; set; }
        public bool DeterministicFrame { get; set; }
        public Rectangle NavigationBounds { get; set; }
        public string PlaybackSourceText { get; set; }
        public NavigationRowSnapshot[] Rows { get; set; }
    }
}
