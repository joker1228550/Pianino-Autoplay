using System;
using System.Threading;
using System.Threading.Tasks;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    /// <summary>User pauses are removed from every deadline, not just the displayed position.</summary>
    internal sealed class PausablePlaybackClock31710 : IPrecisePlaybackClock, IDisposable
    {
        private readonly IPlaybackClock source;
        private readonly object gate = new object();
        private double excluded, pausedAt;
        private bool paused;
        private int alignmentHolds;
        private bool Frozen { get { return paused || alignmentHolds != 0; } }
        internal PausablePlaybackClock31710(IPlaybackClock source) { this.source = source; }
        public double ElapsedMilliseconds
        { get { lock (gate) return (Frozen ? pausedAt : source.ElapsedMilliseconds) - excluded; } }
        public bool SupportsPreciseDelays
        { get { var precise = source as IPrecisePlaybackClock; return precise != null && precise.SupportsPreciseDelays; } }
        public void Restart()
        { lock (gate) { source.Restart(); excluded = 0; pausedAt = 0; paused = false; alignmentHolds = 0; } }
        internal void Pause()
        { lock (gate) { if (paused) return; if (!Frozen) pausedAt = source.ElapsedMilliseconds; paused = true; } }
        internal void Resume()
        { lock (gate) { if (!paused) return; paused = false; if (!Frozen) excluded += source.ElapsedMilliseconds - pausedAt; } }
        internal void BeginModifierAlignment()
        { lock (gate) { if (!Frozen) pausedAt = source.ElapsedMilliseconds; alignmentHolds++; } }
        internal void EndModifierAlignment()
        { lock (gate) { if (--alignmentHolds < 0) throw new InvalidOperationException("Unbalanced modifier alignment.");
                if (!Frozen) excluded += source.ElapsedMilliseconds - pausedAt; } }
        public Task DelayAsync(int milliseconds, CancellationToken token) { return source.DelayAsync(milliseconds, token); }
        public Task DelayPreciselyAsync(double milliseconds, CancellationToken token)
        {
            var precise = source as IPrecisePlaybackClock;
            return precise != null ? precise.DelayPreciselyAsync(milliseconds, token)
                : source.DelayAsync((int)Math.Ceiling(milliseconds), token);
        }
        public void Dispose() { var disposable = source as IDisposable; if (disposable != null) disposable.Dispose(); }
    }
}
