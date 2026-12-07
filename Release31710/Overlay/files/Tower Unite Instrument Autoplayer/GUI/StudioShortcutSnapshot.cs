using System;
using System.Linq;
using System.Runtime.InteropServices;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    /// <summary>
    /// Immutable UI routing state. The hook may inspect these values and native
    /// window state, but never a WinForms Control or a synchronous UI invocation.
    /// A posted command must still be revalidated by the UI before it executes.
    /// </summary>
    internal sealed class StudioShortcutSnapshot
    {
        internal readonly int Generation;
        internal readonly StudioShortcutStopRequest3123 StopRequest;
        private readonly bool active, capturingTarget;
        private readonly Keys startKey, stopKey, pauseKey;
        private readonly bool allowStart, allowStop, allowShiftForManual;
        private readonly IntPtr ownerWindow, targetWindow;
        private readonly uint targetProcess, ownerProcess;
        private readonly IntPtr[] textWindows, bindingWindows;
        private readonly IPlaybackWindowEnvironment windows;
        private readonly IStudioShortcutNativeState native;

        internal StudioShortcutSnapshot(bool active, int generation, Keys startKey, Keys stopKey,
            IntPtr ownerWindow, IntPtr targetWindow, uint targetProcess, bool capturingTarget,
            IntPtr[] textWindows, IntPtr[] bindingWindows, IPlaybackWindowEnvironment windows,
            IStudioShortcutNativeState native, StudioShortcutStopRequest3123 stopRequest = null,
            Keys pauseKey = Keys.None, bool allowStart = true, bool allowStop = true, bool allowShiftForManual = false)
        {
            this.active = active; Generation = generation; this.startKey = startKey; this.stopKey = stopKey;
            this.pauseKey = pauseKey; this.allowStart = allowStart; this.allowStop = allowStop;
            this.allowShiftForManual = allowShiftForManual;
            this.ownerWindow = ownerWindow; this.targetWindow = targetWindow; this.targetProcess = targetProcess;
            this.capturingTarget = capturingTarget; this.windows = windows; this.native = native;
            StopRequest = stopRequest;
            ownerProcess = windows.CurrentProcessId;
            this.textWindows = (textWindows ?? new IntPtr[0]).ToArray();
            this.bindingWindows = (bindingWindows ?? new IntPtr[0]).ToArray();
        }

        internal bool IsStopKey(Keys key) { return key == stopKey; }

        internal bool TryRoute(Keys key, bool physicalModifiersDown, out IntPtr target, bool otherModifiersDown = true)
        {
            target = IntPtr.Zero;
            if (!active || ownerWindow == IntPtr.Zero
                || !(allowStart && key == startKey || allowStop && key == stopKey || pauseKey != Keys.None && key == pauseKey)
                || (physicalModifiersDown && !(allowShiftForManual && !otherModifiersDown && (key == pauseKey || key == stopKey)))
                || !native.IsEnabled(ownerWindow)) return false;
            IntPtr foreground = windows.ForegroundWindow;
            if (foreground == ownerWindow)
            {
                IntPtr focus;
                if (!native.TryGetFocusedWindow(ownerWindow, out focus)) return false;
                if (ContainsFocus(bindingWindows, focus)) return false;
                return key >= Keys.F1 && key <= Keys.F24 || !ContainsFocus(textWindows, focus);
            }
            if (key == stopKey && capturingTarget) return true;
            if (targetWindow == IntPtr.Zero || targetProcess == 0 || targetProcess == ownerProcess
                || foreground != targetWindow || !windows.IsUsableWindow(targetWindow)
                || windows.GetProcessId(targetWindow) != targetProcess || !native.IsEnabled(targetWindow)) return false;
            target = targetWindow;
            return true;
        }

        private bool ContainsFocus(IntPtr[] candidates, IntPtr focus)
        {
            if (focus == IntPtr.Zero) return false;
            for (int index = 0; index < candidates.Length; index++)
                if (candidates[index] != IntPtr.Zero && (focus == candidates[index] || native.IsDescendant(candidates[index], focus))) return true;
            return false;
        }
    }

    internal interface IStudioShortcutNativeState
    {
        bool IsEnabled(IntPtr window);
        bool TryGetFocusedWindow(IntPtr owner, out IntPtr focus);
        bool IsDescendant(IntPtr ancestor, IntPtr descendant);
    }

    internal sealed class NativeStudioShortcutState : IStudioShortcutNativeState
    {
        public bool IsEnabled(IntPtr window)
        { return Environment.OSVersion.Platform == PlatformID.Win32NT && window != IntPtr.Zero && IsWindowEnabled(window); }
        public bool IsDescendant(IntPtr ancestor, IntPtr descendant)
        { return Environment.OSVersion.Platform == PlatformID.Win32NT && IsChild(ancestor, descendant); }
        public bool TryGetFocusedWindow(IntPtr owner, out IntPtr focus)
        {
            focus = IntPtr.Zero;
            if (Environment.OSVersion.Platform != PlatformID.Win32NT) return false;
            uint process;
            uint thread = GetWindowThreadProcessId(owner, out process);
            if (thread == 0) return false;
            var state = new GuiThreadInfo { Size = (uint)Marshal.SizeOf(typeof(GuiThreadInfo)) };
            if (!GetGUIThreadInfo(thread, ref state)) return false;
            focus = state.Focus;
            return true;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct GuiThreadInfo
        {
            internal uint Size, Flags;
            internal IntPtr Active, Focus, Capture, MenuOwner, MoveSize, Caret;
            internal int Left, Top, Right, Bottom;
        }
        [DllImport("user32.dll")]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool IsWindowEnabled(IntPtr window);
        [DllImport("user32.dll")]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool IsChild(IntPtr ancestor, IntPtr child);
        [DllImport("user32.dll")]
        private static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);
        [DllImport("user32.dll", SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool GetGUIThreadInfo(uint threadId, ref GuiThreadInfo information);
    }
}
