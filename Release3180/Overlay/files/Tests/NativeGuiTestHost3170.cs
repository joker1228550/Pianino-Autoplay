using System;
using System.Threading;
using System.Windows.Forms;

// A real outer native message loop keeps the WinForms synchronization context
// installed while existing fixtures pump nested DoEvents or modal dialogs.
// This host has no Form: the fixtures retain ownership of every visible window.
internal static class NativeGuiTestHost3170
{
    private static bool initialized;
    private static bool catchExceptions;
    private static int initializationThread;
    [ThreadStatic] private static HostedRun active;

    internal static bool ShouldHost(string[] args)
    {
        if (Environment.OSVersion.Platform != PlatformID.Win32NT || Type.GetType("Mono.Runtime") != null
            || args == null || args.Length == 0) return false;
        switch (args[0])
        {
            case "--neon-ui3180":
            case "--neon-catalog3180":
            case "--neon-overlay3180":
            case "--pause-ui31710":
            case "--manual-ui31710":
            case "--overlay-ui31710":
            case "--queue-ui3175":
            case "--playback-ui3175":
            case "--diagnostics-ui3174":
            case "--audio-ui3173":
            case "--song-ui3170":
            case "--sources-ui3170":
            case "--painting3163":
            case "--tempo-ui3162":
            case "--game-ui3161":
            case "--playlist-view311":
            case "--settings-preview311":
            case "--ui-performance3160":
            case "--notation-clipboard":
            case "--button-text3151":
            case "--offline-smoke3150":
            case "--usability3140":
            case "--studio-playback-layout3124":
            case "--layout-visible3122":
            case "--studio-convenience3130":
            case "--catalog-startup3121":
            case "--midi-track-picker3123":
            case "--ui-preview":
            case "--ui-suite3163":
                return true;
            // --visual3150 and --ui-live already own an Application.Run loop.
            // Managed gates and the real recognition CLI remain unhosted.
            default: return false;
        }
    }

    internal static void Initialize()
    {
        if (initialized) { RequireInitializationThread(); return; }
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        initializationThread = Thread.CurrentThread.ManagedThreadId;
        initialized = true;
    }

    internal static void CatchUiExceptions()
    {
        if (catchExceptions) { RequireInitializationThread(); return; }
        Application.SetUnhandledExceptionMode(UnhandledExceptionMode.CatchException);
        catchExceptions = true;
    }

    private static void RequireInitializationThread()
    {
        if (Thread.CurrentThread.ManagedThreadId != initializationThread)
            throw new InvalidOperationException("GUI fixture initialization belongs to its original STA thread.");
    }

    // Framework ThreadException accepts only the most recently added handler.
    // Keep that fixture behavior while retaining an independent host failure
    // observer. Outside this native host, preserve the original framework event.
    internal static event ThreadExceptionEventHandler ThreadException
    {
        add
        {
            if (active == null) Application.ThreadException += value;
            else active.FixtureException = value;
        }
        remove
        {
            if (active == null) Application.ThreadException -= value;
            else active.FixtureException -= value;
        }
    }

    internal static int Run(Func<int> entryPoint, Action countFailure)
    {
        if (entryPoint == null || countFailure == null) throw new ArgumentNullException();
        if (Environment.OSVersion.Platform != PlatformID.Win32NT || Type.GetType("Mono.Runtime") != null
            || Thread.CurrentThread.GetApartmentState() != ApartmentState.STA
            || Application.MessageLoop || active != null)
            throw new InvalidOperationException("Use one native Windows GUI host on the existing STA entry thread.");
        // Both policies must be set before Application.Run creates its hidden
        // marshaling HWND. Later fixture initialization calls are idempotent.
        Initialize();
        CatchUiExceptions();
        using (var context = new ApplicationContext())
        {
            var run = new HostedRun(countFailure);
            EventHandler begin = null;
            begin = (sender, args) =>
            {
                // Nested DoEvents can raise Idle: remove before invoking any
                // fixture code, so the original entry point executes once.
                Application.Idle -= begin;
                if (run.Started) return;
                run.Started = true;
                run.WriteState("Begin");
                try
                {
                    run.RequireUiContext();
                    run.ExitCode = entryPoint();
                    run.Completed = true;
                    run.RequireUiContext();
                }
                catch (Exception error) { run.Fail("entry point", error); }
                finally
                {
                    run.WriteState("End");
                    // The context has no MainForm and closes only after the
                    // existing synchronous fixture and its cleanup return.
                    context.ExitThread();
                }
            };
            active = run;
            Application.ThreadException += run.OnThreadException;
            Application.Idle += begin;
            try { Application.Run(context); }
            catch (Exception error) { run.Fail("message loop", error); }
            finally
            {
                Application.Idle -= begin;
                Application.ThreadException -= run.OnThreadException;
                run.FixtureException = null;
                active = null;
            }
            if (!run.Started || !run.Completed)
                run.Fail("incomplete fixture", new InvalidOperationException("The native GUI entry point did not complete."));
            return run.Errors == 0 ? run.ExitCode : 1;
        }
    }

    private sealed class HostedRun
    {
        private readonly Action countFailure;
        private readonly int thread = Thread.CurrentThread.ManagedThreadId;
        internal bool Started, Completed;
        internal int ExitCode = 1, Errors;
        internal ThreadExceptionEventHandler FixtureException;

        internal HostedRun(Action countFailure) { this.countFailure = countFailure; }

        internal void RequireUiContext()
        {
            if (Thread.CurrentThread.ManagedThreadId != thread
                || Thread.CurrentThread.GetApartmentState() != ApartmentState.STA || !Application.MessageLoop
                || !(SynchronizationContext.Current is WindowsFormsSynchronizationContext))
                throw new InvalidOperationException("The native GUI fixture lost its owning WinForms message-loop context.");
        }

        internal void OnThreadException(object sender, ThreadExceptionEventArgs args)
        {
            Fail("UI dispatch", args.Exception);
            try { FixtureException?.Invoke(sender, args); }
            catch (Exception error) { Fail("fixture exception observer", error); }
        }

        internal void Fail(string phase, Exception error)
        {
            Errors++;
            countFailure();
            Console.Error.WriteLine("FAIL native GUI " + phase + ": " + error);
            Console.Error.Flush();
        }

        internal void WriteState(string phase)
        {
            var current = SynchronizationContext.Current;
            Console.WriteLine("NATIVE_GUI_HOST3170 " + phase + " thread=" + Thread.CurrentThread.ManagedThreadId
                + " apartment=" + Thread.CurrentThread.GetApartmentState()
                + " context=" + (current == null ? "null" : current.GetType().FullName)
                + " message_loop=" + Application.MessageLoop + " started=" + Started
                + " completed=" + Completed + " errors=" + Errors + " entry_exit=" + ExitCode);
            Console.Out.Flush();
        }
    }
}
