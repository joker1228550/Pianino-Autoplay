using System;
using System.Diagnostics;
using System.Threading;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;

namespace Tower_Unite_Instrument_Autoplayer
{
    static class Program
    {
        private static int reportingError;
        [STAThread]
        static void Main()
        {
            Application.EnableVisualStyles();
            Application.SetUnhandledExceptionMode(UnhandledExceptionMode.CatchException);
            Application.ThreadException += (s, e) => ShowFatalError(e.Exception);
            AppDomain.CurrentDomain.UnhandledException += (s, e) => ShowFatalError(e.ExceptionObject as Exception);
            try
            {
                Application.SetCompatibleTextRenderingDefault(false);
                if (!WorkspaceMigrationStartup3174.Initialize(Application.StartupPath)) return;
                if (Core.Updates.UpdateStartup.TryApplyPending(Application.StartupPath)) return;

                // This is the author's intentional usage warning, not a startup error.
                MessageBox.Show(
                    "Приложение дорабатывалось исключительно для игры на пианино! Если вы будете " +
                    "использовать приложение для обхода системы AFK и прочее — ваш аккаунт будет заблокирован!",
                    "Pianino Studio — предупреждение об использовании",
                    MessageBoxButtons.OK,
                    MessageBoxIcon.Warning);

                Application.Run(new GraphicalUserInterface());
            }
            catch (Exception ex)
            {
                ShowFatalError(ex);
            }
            finally
            {
                StopPlaybackForExit();
                WebBrowserFetcher.Shutdown();
            }
        }

        private static void ShowFatalError(Exception ex)
        {
            StopPlaybackForExit();
            FatalErrorReport report = FatalErrorLog.Create(ex, Application.StartupPath,
                Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData));
            // Simultaneous UI/background faults each get a log, but do not stack dialogs.
            if (Interlocked.CompareExchange(ref reportingError, 1, 0) != 0) return;
            try
            {
                MessageBox.Show(
                    "Не удалось завершить действие.\n\n" + report.Message,
                    "Pianino Studio — ошибка приложения",
                    MessageBoxButtons.OK,
                    MessageBoxIcon.Error);
            }
            catch (Exception reportingFailure) { Trace.TraceError(reportingFailure.ToString()); }
            finally { Interlocked.Exchange(ref reportingError, 0); }
        }

        private static void StopPlaybackForExit()
        {
            // The playback task does not wait for UI callbacks. Await its finally/release path
            // before Main can return and terminate the remaining background threads.
            try { Autoplayer.StopPlaybackAsync().GetAwaiter().GetResult(); }
            catch (Exception stoppingFailure) { Trace.TraceError(stoppingFailure.ToString()); }
        }
    }
}
