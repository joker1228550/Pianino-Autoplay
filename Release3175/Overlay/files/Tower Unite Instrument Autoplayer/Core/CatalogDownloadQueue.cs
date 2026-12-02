using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal enum CatalogDownloadState { Waiting, Downloading, Complete, Failed, Canceled }
    internal sealed class CatalogDownloadJob
    {
        public string Id { get; set; }
        public string Url { get; set; }
        public string Title { get; set; }
        public string CollectionId { get; set; }
        public string CollectionName { get; set; }
        public CatalogDownloadState State { get; set; }
        public string Message { get; set; }
        public string EntryId { get; set; }
        public int Attempts { get; set; }
        public long CreatedUtcTicks { get; set; }
        public long UpdatedUtcTicks { get; set; }
        internal CatalogDownloadJob Copy() { return (CatalogDownloadJob)MemberwiseClone(); }
    }
    internal sealed class CatalogDownloadQueueData
    {
        public int Version { get; set; } = 1;
        public List<CatalogDownloadJob> Jobs { get; set; } = new List<CatalogDownloadJob>();
    }

    /// <summary>A durable single-worker queue. Every visible mutation is committed atomically first.</summary>
    internal sealed class CatalogDownloadQueue
    {
        private const int MaximumJobs = 500;
        private const int MaximumBytes = 2 * 1024 * 1024;
        private readonly object gate = new object();
        private readonly string path;
        private readonly Action beforeWrite;
        // Writers own a private clone until its atomic disk write succeeds.
        // Published data is never mutated, so UI readers must not wait for I/O.
        private CatalogDownloadQueueData committed;
        internal string Warning { get; private set; }
        internal CatalogDownloadQueue(string directory) : this(directory, null) { }
        internal CatalogDownloadQueue(string directory, Action beforeWrite)
        {
            path = Path.Combine(Path.GetFullPath(directory), "catalog-download-queue.json");
            this.beforeWrite = beforeWrite;
            committed = Load(path) ?? Load(path + ".bak") ?? new CatalogDownloadQueueData();
            bool recovered = false;
            foreach (var job in committed.Jobs.Where(job => job.State == CatalogDownloadState.Downloading))
            { job.State = CatalogDownloadState.Waiting; job.Message = "Продолжение после перезапуска"; recovered = true; }
            if (recovered) Save(committed, CancellationToken.None);
        }
        internal CatalogDownloadJob[] Snapshot
        { get { return Volatile.Read(ref committed).Jobs.Select(job => job.Copy()).ToArray(); } }
        internal int Enqueue(IEnumerable<OnlineSequencerCatalogItem> songs, string collectionId, string collectionName, CancellationToken token)
        {
            if (songs == null) throw new ArgumentNullException(nameof(songs));
            var selected = songs.Take(MaximumJobs + 1).ToArray();
            if (selected.Length > MaximumJobs) throw new InvalidOperationException("За один раз можно добавить не больше 500 композиций.");
            lock (gate)
            {
                token.ThrowIfCancellationRequested();
                if (selected.Length == 0) return 0;
                var next = Clone(); int added = 0;
                foreach (var song in selected)
                {
                    token.ThrowIfCancellationRequested();
                    if (song == null || song.Id <= 0 || song.Id > 999999999) throw new InvalidDataException("Некорректная композиция очереди.");
                    if (next.Jobs.Any(job => job.Url == song.Url && (job.CollectionId ?? "") == (collectionId ?? "")
                        && (job.State == CatalogDownloadState.Waiting || job.State == CatalogDownloadState.Downloading))) continue;
                    next.Jobs.Add(new CatalogDownloadJob { Id = Guid.NewGuid().ToString("N"), Url = song.Url,
                        Title = string.IsNullOrWhiteSpace(song.Title) ? "Композиция №" + song.Id : song.Title,
                        CollectionId = collectionId ?? "", CollectionName = collectionName ?? "Все композиции",
                        State = CatalogDownloadState.Waiting, Message = "Ожидает загрузки", CreatedUtcTicks = DateTime.UtcNow.Ticks, UpdatedUtcTicks = DateTime.UtcNow.Ticks });
                    added++;
                }
                if (added == 0) { token.ThrowIfCancellationRequested(); return 0; }
                while (next.Jobs.Count > MaximumJobs)
                {
                    int remove = next.Jobs.FindIndex(job => job.State == CatalogDownloadState.Complete || job.State == CatalogDownloadState.Canceled);
                    if (remove < 0) throw new InvalidOperationException("Очередь заполнена: максимум 500 заданий. Очистите завершённые записи.");
                    next.Jobs.RemoveAt(remove);
                }
                Commit(next, token); return added;
            }
        }
        internal CatalogDownloadJob TryStartNext(CancellationToken token)
        {
            lock (gate)
            {
                int waiting = -1;
                for (int index = 0; index < committed.Jobs.Count; index++)
                {
                    CatalogDownloadState state = committed.Jobs[index].State;
                    if (state == CatalogDownloadState.Downloading) return null;
                    if (waiting < 0 && state == CatalogDownloadState.Waiting) waiting = index;
                }
                // The idle timer also runs when the queue contains only history.
                // Do not allocate another copy of up to 500 jobs on every tick.
                if (waiting < 0) return null;
                var next = Clone(); var job = next.Jobs[waiting];
                job.State = CatalogDownloadState.Downloading; job.Attempts++; job.Message = "Загрузка композиции"; job.UpdatedUtcTicks = DateTime.UtcNow.Ticks;
                Commit(next, token); return job.Copy();
            }
        }
        internal bool Complete(string id, string entryId, CancellationToken token)
        { return Finish(id, CatalogDownloadState.Complete, "Готово", entryId, token); }
        internal bool Fail(string id, string message, CancellationToken token)
        { return Finish(id, CatalogDownloadState.Failed, message, null, token); }
        private bool Finish(string id, CatalogDownloadState state, string message, string entryId, CancellationToken token)
        {
            lock (gate)
            {
                var next = Clone(); var job = next.Jobs.FirstOrDefault(item => item.Id == id);
                if (job == null || job.State != CatalogDownloadState.Downloading) return false;
                job.State = state; job.Message = Limit(message, 4096); job.EntryId = entryId; job.UpdatedUtcTicks = DateTime.UtcNow.Ticks;
                Commit(next, token); return true;
            }
        }
        internal void Cancel(IEnumerable<string> ids, CancellationToken token)
        {
            var selected = new HashSet<string>(ids ?? new string[0], StringComparer.Ordinal);
            lock (gate)
            {
                token.ThrowIfCancellationRequested();
                if (!committed.Jobs.Any(item => selected.Contains(item.Id)
                    && (item.State == CatalogDownloadState.Waiting || item.State == CatalogDownloadState.Downloading))) return;
                var next = Clone();
                foreach (var job in next.Jobs.Where(item => selected.Contains(item.Id)
                    && (item.State == CatalogDownloadState.Waiting || item.State == CatalogDownloadState.Downloading)))
                { job.State = CatalogDownloadState.Canceled; job.Message = "Отменено"; job.UpdatedUtcTicks = DateTime.UtcNow.Ticks; }
                Commit(next, token);
            }
        }
        internal void Retry(IEnumerable<string> ids, CancellationToken token)
        {
            var selected = new HashSet<string>(ids ?? new string[0], StringComparer.Ordinal);
            lock (gate)
            {
                token.ThrowIfCancellationRequested();
                if (!committed.Jobs.Any(item => selected.Contains(item.Id)
                    && (item.State == CatalogDownloadState.Failed || item.State == CatalogDownloadState.Canceled))) return;
                var next = Clone();
                foreach (var job in next.Jobs.Where(item => selected.Contains(item.Id)
                    && (item.State == CatalogDownloadState.Failed || item.State == CatalogDownloadState.Canceled)))
                { job.State = CatalogDownloadState.Waiting; job.Message = "Ожидает повторной загрузки"; job.UpdatedUtcTicks = DateTime.UtcNow.Ticks; }
                Commit(next, token);
            }
        }
        internal void RemoveFinished(CancellationToken token)
        {
            lock (gate)
            {
                token.ThrowIfCancellationRequested();
                if (!committed.Jobs.Any(job => job.State == CatalogDownloadState.Complete || job.State == CatalogDownloadState.Canceled)) return;
                var next = Clone();
                next.Jobs.RemoveAll(job => job.State == CatalogDownloadState.Complete || job.State == CatalogDownloadState.Canceled);
                Commit(next, token);
            }
        }
        private CatalogDownloadQueueData Clone()
        { return new CatalogDownloadQueueData { Jobs = committed.Jobs.Select(job => job.Copy()).ToList() }; }
        private void Commit(CatalogDownloadQueueData next, CancellationToken token)
        { Save(next, token); Volatile.Write(ref committed, next); }
        private void Save(CatalogDownloadQueueData data, CancellationToken token)
        {
            Validate(data); token.ThrowIfCancellationRequested();
            byte[] bytes = new UTF8Encoding(false).GetBytes(Serializer().Serialize(data));
            if (bytes.Length > MaximumBytes) throw new InvalidDataException("Слишком большая очередь загрузки.");
            beforeWrite?.Invoke();
            token.ThrowIfCancellationRequested(); PlaylistWorkspace.AtomicWrite(path, bytes, token: token);
        }
        private CatalogDownloadQueueData Load(string source)
        {
            if (!File.Exists(source)) return null;
            try
            {
                if (new FileInfo(source).Length > MaximumBytes) throw new InvalidDataException();
                var data = Serializer().Deserialize<CatalogDownloadQueueData>(File.ReadAllText(source, Encoding.UTF8)); Validate(data); return data;
            }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException || error is InvalidOperationException || error is ArgumentException)
            { Warning = "Сохранённая очередь повреждена или недоступна; проверена резервная копия."; return null; }
        }
        private static void Validate(CatalogDownloadQueueData data)
        {
            if (data == null || data.Version != 1 || data.Jobs == null || data.Jobs.Count > MaximumJobs) throw new InvalidDataException("Некорректная очередь загрузки.");
            var ids = new HashSet<string>(StringComparer.Ordinal);
            foreach (var job in data.Jobs)
            {
                Uri address; bool catalog;
                if (job == null || string.IsNullOrWhiteSpace(job.Id) || job.Id.Length > 64 || !ids.Add(job.Id)
                    || !OnlineSequencerCatalog.TryReadAddress(job.Url, out address, out catalog) || catalog
                    || address.ToString() != job.Url || (job.Title ?? "").Length > 8192 || (job.CollectionId ?? "").Length > 128
                    || (job.CollectionName ?? "").Length > 512 || (job.Message ?? "").Length > 4096 || job.Attempts < 0
                    || !Enum.IsDefined(typeof(CatalogDownloadState), job.State)) throw new InvalidDataException("Некорректное задание очереди.");
            }
        }
        private static JavaScriptSerializer Serializer() { return new JavaScriptSerializer { MaxJsonLength = MaximumBytes, RecursionLimit = 12 }; }
        private static string Limit(string value, int length) { value = value ?? ""; return value.Length <= length ? value : value.Substring(0, length); }
    }
}
