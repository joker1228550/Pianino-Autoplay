using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal sealed class SongRecognitionProcessResult3170 { internal int ExitCode; internal string ErrorText; }

    internal static class SongRecognitionProcess3170
    {
        internal static string QuoteArgument(string value)
        {
            if (value == null || value.IndexOf('\0') >= 0) throw new ArgumentException("Некорректный аргумент процесса.");
            var text = new StringBuilder("\""); int slashes = 0;
            foreach (char c in value)
            {
                if (c == '\\') { slashes++; continue; }
                if (c == '"') { text.Append('\\', slashes * 2 + 1); text.Append(c); slashes = 0; continue; }
                text.Append('\\', slashes); slashes = 0; text.Append(c);
            }
            text.Append('\\', slashes * 2); text.Append('"'); return text.ToString();
        }
        internal static async Task<SongRecognitionProcessResult3170> RunAsync(string executable, IEnumerable<string> arguments,
            string directory, Action<string> output, CancellationToken token, TimeSpan timeout)
        {
            token.ThrowIfCancellationRequested();
            var args = new StringBuilder(); foreach (var argument in arguments) { if (args.Length > 0) args.Append(' '); args.Append(QuoteArgument(argument)); }
            var start = new ProcessStartInfo(executable, args.ToString()) { UseShellExecute = false, CreateNoWindow = true,
                RedirectStandardOutput = true, RedirectStandardError = true, WorkingDirectory = directory,
                StandardOutputEncoding = Encoding.UTF8, StandardErrorEncoding = Encoding.UTF8 };
            foreach (string variable in new[] { "OMP_NUM_THREADS", "OPENBLAS_NUM_THREADS", "MKL_NUM_THREADS", "NUMEXPR_NUM_THREADS" }) start.EnvironmentVariables[variable] = "2";
            start.EnvironmentVariables["PYTHONNOUSERSITE"] = "1"; start.EnvironmentVariables["PYTHONUTF8"] = "1";
            start.EnvironmentVariables["CUDA_VISIBLE_DEVICES"] = "";
            WorkspaceStorage.ConfigureOwnedProcessStorage3174(start);
            using (var process = new Process { StartInfo = start, EnableRaisingEvents = true })
            using (var deadline = new CancellationTokenSource(timeout))
            using (var cancellation = CancellationTokenSource.CreateLinkedTokenSource(token, deadline.Token))
            using (var job = new RecognitionProcessJob3170())
            {
                var exited = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
                process.Exited += (sender, args2) => exited.TrySetResult(true);
                if (!process.Start()) throw new IOException("Не удалось запустить компонент распознавания.");
                try
                {
                    job.Assign(process);
                    try { process.PriorityClass = ProcessPriorityClass.BelowNormal; } catch (System.ComponentModel.Win32Exception) { } catch (InvalidOperationException) { }
                    if (process.HasExited) exited.TrySetResult(true);
                    var error = new StringBuilder();
                    Task readOutput = ReadLinesAsync(process.StandardOutput, output, null);
                    Task readError = ReadLinesAsync(process.StandardError, null, error);
                    foreach (Task reader in new[] { readOutput, readError })
                        _ = reader.ContinueWith(failure => { job.Terminate(); TryKill(process); }, CancellationToken.None,
                            TaskContinuationOptions.OnlyOnFaulted | TaskContinuationOptions.ExecuteSynchronously, TaskScheduler.Default);
                    using (cancellation.Token.Register(() => { job.Terminate(); TryKill(process); }))
                    {
                        await exited.Task.ConfigureAwait(false);
                        await Task.WhenAll(readOutput, readError).ConfigureAwait(false);
                    }
                    token.ThrowIfCancellationRequested();
                    if (deadline.IsCancellationRequested) throw new TimeoutException("Компонент не завершил работу за отведённое время. Можно повторить задачу или выбрать фрагмент.");
                    return new SongRecognitionProcessResult3170 { ExitCode = process.ExitCode, ErrorText = error.ToString() };
                }
                finally { job.Terminate(); TryKill(process); }
            }
        }
        private static async Task ReadLinesAsync(StreamReader reader, Action<string> callback, StringBuilder tail)
        {
            string line;
            while ((line = await reader.ReadLineAsync().ConfigureAwait(false)) != null)
            {
                if (line.Length > 16384) line = line.Substring(0, 16384);
                if (tail != null)
                {
                    tail.AppendLine(line);
                    if (tail.Length > 8192) tail.Remove(0, tail.Length - 8192);
                }
                callback?.Invoke(line);
            }
        }
        private static void TryKill(Process process)
        { try { if (!process.HasExited) process.Kill(); } catch (InvalidOperationException) { } catch (System.ComponentModel.Win32Exception) { } }
    }

    /// <summary>Windows owns the entire worker tree; closing its job also closes ffmpeg/JS children.</summary>
    internal sealed class RecognitionProcessJob3170 : IDisposable
    {
        private IntPtr handle;
        internal RecognitionProcessJob3170()
        {
            if (Environment.OSVersion.Platform != PlatformID.Win32NT) return;
            handle = CreateJobObject(IntPtr.Zero, null);
            if (handle == IntPtr.Zero) throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
            var limits = new ExtendedLimit { Basic = new BasicLimit { LimitFlags = 0x2000 | 0x200 }, JobMemoryLimit = new UIntPtr(2147483648UL) };
            SetInfo(9, limits);
            // 25% of total CPU is a ceiling, not a promise of zero impact on playback.
            SetInfo(15, new CpuLimit { ControlFlags = 1 | 4, CpuRate = 2500 });
        }
        private void SetInfo<T>(int kind, T value) where T : struct
        {
            IntPtr data = Marshal.AllocHGlobal(Marshal.SizeOf(typeof(T)));
            try
            {
                Marshal.StructureToPtr(value, data, false);
                if (!SetInformationJobObject(handle, kind, data, (uint)Marshal.SizeOf(typeof(T))))
                    throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
            }
            catch { Dispose(); throw; }
            finally { Marshal.FreeHGlobal(data); }
        }
        internal void Assign(Process process)
        {
            if (handle != IntPtr.Zero && !AssignProcessToJobObject(handle, process.Handle))
            {
                if (process.HasExited) return;
                throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error(), "Не удалось ограничить ресурсы фонового процесса.");
            }
        }
        internal void Terminate() { if (handle != IntPtr.Zero) TerminateJobObject(handle, 130); }
        public void Dispose() { IntPtr owned = Interlocked.Exchange(ref handle, IntPtr.Zero); if (owned != IntPtr.Zero) CloseHandle(owned); }
        [StructLayout(LayoutKind.Sequential)] private struct BasicLimit
        { internal long ProcessTime, JobTime; internal uint LimitFlags; internal UIntPtr MinWorkingSet, MaxWorkingSet; internal uint ActiveProcessLimit; internal UIntPtr Affinity; internal uint PriorityClass, SchedulingClass; }
        [StructLayout(LayoutKind.Sequential)] private struct IoCounters { internal ulong ReadOperationCount, WriteOperationCount, OtherOperationCount, ReadTransferCount, WriteTransferCount, OtherTransferCount; }
        [StructLayout(LayoutKind.Sequential)] private struct ExtendedLimit
        { internal BasicLimit Basic; internal IoCounters Io; internal UIntPtr ProcessMemoryLimit, JobMemoryLimit, PeakProcessMemoryUsed, PeakJobMemoryUsed; }
        [StructLayout(LayoutKind.Sequential)] private struct CpuLimit { internal uint ControlFlags, CpuRate; }
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] private static extern IntPtr CreateJobObject(IntPtr attributes, string name);
        [DllImport("kernel32.dll", SetLastError = true)] private static extern bool SetInformationJobObject(IntPtr job, int infoClass, IntPtr info, uint length);
        [DllImport("kernel32.dll", SetLastError = true)] private static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
        [DllImport("kernel32.dll", SetLastError = true)] private static extern bool TerminateJobObject(IntPtr job, uint code);
        [DllImport("kernel32.dll")] private static extern bool CloseHandle(IntPtr handle);
    }
}
