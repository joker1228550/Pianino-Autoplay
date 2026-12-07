using System;
using System.Collections;
using System.Collections.Generic;
using System.ComponentModel;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

namespace Utilities
{
    /// <summary>Single-key global shortcuts. Synthetic keystrokes never trigger shortcuts.</summary>
    sealed class GlobalKeyboardHook : IDisposable
    {
        [StructLayout(LayoutKind.Sequential)]
        public struct KeyboardHookData
        {
            public uint VirtualKey;
            public uint ScanCode;
            public uint Flags;
            public uint Time;
            public UIntPtr ExtraInfo;
        }

        internal delegate IntPtr KeyboardHookCallback(int code, IntPtr message, ref KeyboardHookData data);
        private readonly KeyboardHookCallback callback;
        private readonly IHookPlatform platform;
        private readonly object lifecycle = new object();
        private readonly HashSet<Keys> heldKeys = new HashSet<Keys>();
        private readonly HashSet<Keys> swallowedKeys = new HashSet<Keys>();
        private HookSession session;
        private volatile bool disposed;
        private Exception lastFailure;
        private int physicalModifiersHeld;
        private int physicalOtherModifiersHeld31710;
        public readonly HookKeyCollection HookedKeys = new HookKeyCollection();
        public bool IsInstalled
        {
            get { var current = Volatile.Read(ref session); return !disposed && current != null && Interlocked.CompareExchange(ref current.Handle, IntPtr.Zero, IntPtr.Zero) != IntPtr.Zero; }
        }
        internal bool IsInitializing { get { var current = Volatile.Read(ref session); return !disposed && current != null && !current.Ready.IsSet; } }
        internal int CallbackThreadManagedId { get { var current = Volatile.Read(ref session); return current == null ? 0 : current.Thread.ManagedThreadId; } }
        internal Exception LastFailure { get { return Volatile.Read(ref lastFailure); } }
        internal bool PhysicalModifiersDown { get { return Volatile.Read(ref physicalModifiersHeld) != 0; } }
        internal bool PhysicalOtherModifiersDown { get { return Volatile.Read(ref physicalOtherModifiersHeld31710) != 0; } }
        public event KeyEventHandler KeyDown;
        public event KeyEventHandler KeyUp;
        // Passive observers cannot mark a key handled. Physical piano notes
        // always continue to the foreground app and never become injected input.
        internal event EventHandler<PhysicalKeyEventArgs31710> PhysicalKeyChanged31710;
        internal event EventHandler InstallationStateChanged;

        public GlobalKeyboardHook(bool install = true) : this(new Win32HookPlatform(), install) { }

        internal GlobalKeyboardHook(IHookPlatform platform, bool install = true)
        {
            this.platform = platform ?? throw new ArgumentNullException(nameof(platform));
            callback = HookProc;
            if (install) hook();
        }

        public void hook()
        {
            HookSession starting;
            lock (lifecycle)
            {
                if (disposed || session != null || !platform.IsSupported) return;
                Volatile.Write(ref lastFailure, null);
                starting = new HookSession();
                starting.Thread = new Thread(() => RunHookThread(starting))
                { IsBackground = true, Name = "Pianino keyboard shortcuts" };
                Volatile.Write(ref session, starting);
                starting.Thread.Start();
            }
            // Bound only the caller's wait. A slow cold start must not permanently
            // cancel a valid hook installation. The published session remains the
            // sole owner until it finishes or Dispose/unhook explicitly stops it.
            starting.Ready.Wait(1000);
        }

        public void unhook()
        {
            HookSession stopping = Volatile.Read(ref session);
            if (stopping == null) return;
            RequestStop(stopping);
            if (Thread.CurrentThread != stopping.Thread) stopping.Finished.Wait(500);
        }

        private void RequestStop(HookSession stopping)
        {
            stopping.StopRequested = true;
            uint thread = Volatile.Read(ref stopping.NativeThreadId);
            if (thread != 0) platform.RequestExit(thread);
        }

        private void RunHookThread(HookSession current)
        {
            try
            {
                platform.CreateMessageQueue();
                Volatile.Write(ref current.NativeThreadId, platform.CurrentThreadId);
                if (current.StopRequested || disposed) return;
                IntPtr handle = platform.Install(callback);
                if (handle == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error(), "Cannot install the keyboard shortcut hook.");
                Interlocked.Exchange(ref current.Handle, handle);
                // Seed modifiers held before application startup. Later state comes
                // exclusively from physical edges, never our injected Shift pulses.
                foreach (Keys key in platform.ReadInitialModifiers())
                    if (IsModifierKey(key)) heldKeys.Add(key);
                PublishPhysicalModifiers();
                Volatile.Write(ref lastFailure, null);
                current.Ready.Set();
                NotifyInstallationStateChanged();
                if (!current.StopRequested && !disposed) platform.RunMessageLoop();
            }
            catch (Exception error) { Volatile.Write(ref lastFailure, error); }
            finally
            {
                IntPtr handle = Interlocked.Exchange(ref current.Handle, IntPtr.Zero);
                try { if (handle != IntPtr.Zero) platform.Uninstall(handle); }
                catch (Exception error) { Volatile.Write(ref lastFailure, error); }
                // Physical edge state belongs exclusively to the callback owner.
                heldKeys.Clear(); swallowedKeys.Clear();
                Volatile.Write(ref physicalModifiersHeld, 0);
                Volatile.Write(ref physicalOtherModifiersHeld31710, 0);
                current.Ready.Set();
                Interlocked.CompareExchange(ref session, null, current);
                current.Finished.Set();
                NotifyInstallationStateChanged();
            }
        }

        private void NotifyInstallationStateChanged()
        {
            try { InstallationStateChanged?.Invoke(this, EventArgs.Empty); }
            catch (Exception error) { System.Diagnostics.Trace.TraceWarning("Keyboard shortcut status: " + error.Message); }
        }

        private IntPtr HookProc(int code, IntPtr message, ref KeyboardHookData data)
        {
            try
            {
                if (!disposed && code >= 0 && ProcessKeyMessage(unchecked((int)message.ToInt64()), data)) return new IntPtr(1);
            }
            catch (Exception error) { Volatile.Write(ref lastFailure, error); }
            var current = Volatile.Read(ref session);
            IntPtr handle = current == null ? IntPtr.Zero : Interlocked.CompareExchange(ref current.Handle, IntPtr.Zero, IntPtr.Zero);
            return platform.Forward(handle, code, message, ref data);
        }

        internal bool ProcessKeyMessage(int message, KeyboardHookData data)
        {
            // LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED; prevents recursive Play/Stop.
            if ((data.Flags & 0x12) != 0) return false;
            Keys key = (Keys)data.VirtualKey;
            Keys physicalKey = NormalizeModifier(key, data.ScanCode, data.Flags);
            bool down = message == 0x100 || message == 0x104;
            bool up = message == 0x101 || message == 0x105;
            if (!down && !up) return false;
            bool wasSwallowed = swallowedKeys.Contains(key);
            // Track physical edges even while a page has no active shortcuts.
            // Holding F2 while returning to Studio must not synthesize a new press.
            bool firstDown = down && heldKeys.Add(physicalKey);
            if (up) { heldKeys.Remove(physicalKey); swallowedKeys.Remove(key); }
            if (IsModifierKey(physicalKey)) PublishPhysicalModifiers();
            if (firstDown || up)
            {
                var observer = PhysicalKeyChanged31710;
                if (observer != null)
                {
                    bool shift = heldKeys.Contains(Keys.LShiftKey) || heldKeys.Contains(Keys.RShiftKey) || heldKeys.Contains(Keys.ShiftKey);
                    bool other = heldKeys.Any(held => IsModifierKey(held) && held != Keys.LShiftKey && held != Keys.RShiftKey && held != Keys.ShiftKey);
                    try { observer(this, new PhysicalKeyEventArgs31710(physicalKey, down, shift, other)); }
                    catch (Exception error) { System.Diagnostics.Trace.TraceWarning("Physical piano observer: " + error.Message); }
                }
            }
            if (HookedKeys.Contains(key))
            {
                var args = new ShortcutKeyEventArgs(key, PhysicalModifiersDown, PhysicalOtherModifiersDown);
                if (firstDown) KeyDown?.Invoke(this, args);
                else if (up) KeyUp?.Invoke(this, args);
                if (args.Handled)
                {
                    if (down) swallowedKeys.Add(key);
                    return true;
                }
            }
            // Finish the key pair accepted on the previous page; fresh presses
            // elsewhere remain entirely unhandled and go to the foreground app.
            return wasSwallowed;
        }

        private static bool IsModifierKey(Keys key)
        {
            return key == Keys.ShiftKey || key == Keys.LShiftKey || key == Keys.RShiftKey
                || key == Keys.ControlKey || key == Keys.LControlKey || key == Keys.RControlKey
                || key == Keys.Menu || key == Keys.LMenu || key == Keys.RMenu || key == Keys.LWin || key == Keys.RWin;
        }

        private static Keys NormalizeModifier(Keys key, uint scan, uint flags)
        {
            if (key == Keys.ShiftKey) return scan == 0x36 ? Keys.RShiftKey : Keys.LShiftKey;
            if (key == Keys.ControlKey) return (flags & 1) != 0 ? Keys.RControlKey : Keys.LControlKey;
            if (key == Keys.Menu) return (flags & 1) != 0 ? Keys.RMenu : Keys.LMenu;
            return key;
        }

        private void PublishPhysicalModifiers()
        {
            Volatile.Write(ref physicalModifiersHeld, heldKeys.Any(IsModifierKey) ? 1 : 0);
            Volatile.Write(ref physicalOtherModifiersHeld31710,
                heldKeys.Any(key => IsModifierKey(key) && key != Keys.ShiftKey && key != Keys.LShiftKey && key != Keys.RShiftKey) ? 1 : 0);
        }

        internal sealed class ShortcutKeyEventArgs : KeyEventArgs
        {
            internal readonly bool PhysicalModifiersDown, PhysicalOtherModifiersDown;
            internal ShortcutKeyEventArgs(Keys key, bool modifiers) : this(key, modifiers, modifiers) { }
            internal ShortcutKeyEventArgs(Keys key, bool modifiers, bool otherModifiers) : base(key)
            { PhysicalModifiersDown = modifiers; PhysicalOtherModifiersDown = otherModifiers; }
        }

        internal sealed class PhysicalKeyEventArgs31710 : EventArgs
        {
            internal readonly Keys Key;
            internal readonly bool IsDown, Shift, OtherModifier;
            internal PhysicalKeyEventArgs31710(Keys key, bool down, bool shift, bool otherModifier)
            { Key = key; IsDown = down; Shift = shift; OtherModifier = otherModifier; }
        }

        public void Dispose()
        {
            if (disposed) return;
            disposed = true;
            unhook();
            GC.SuppressFinalize(this);
        }

        // Copy-on-write publication keeps callbacks independent of UI collection writes.
        public sealed class HookKeyCollection : IEnumerable<Keys>
        {
            private Keys[] keys = new Keys[0];
            public int Count { get { return Volatile.Read(ref keys).Length; } }
            public bool IsReadOnly { get { return false; } }
            public void Replace(IEnumerable<Keys> values)
            { Interlocked.Exchange(ref keys, values == null ? new Keys[0] : values.Distinct().ToArray()); }
            public void Clear() { Interlocked.Exchange(ref keys, new Keys[0]); }
            public bool Contains(Keys key) { return Array.IndexOf(Volatile.Read(ref keys), key) >= 0; }
            public void Add(Keys key)
            {
                while (true)
                {
                    Keys[] before = Volatile.Read(ref keys);
                    if (Array.IndexOf(before, key) >= 0) return;
                    var after = new Keys[before.Length + 1]; Array.Copy(before, after, before.Length); after[before.Length] = key;
                    if (ReferenceEquals(Interlocked.CompareExchange(ref keys, after, before), before)) return;
                }
            }
            public bool Remove(Keys key)
            {
                while (true)
                {
                    Keys[] before = Volatile.Read(ref keys);
                    int index = Array.IndexOf(before, key); if (index < 0) return false;
                    var after = new Keys[before.Length - 1];
                    Array.Copy(before, 0, after, 0, index); Array.Copy(before, index + 1, after, index, after.Length - index);
                    if (ReferenceEquals(Interlocked.CompareExchange(ref keys, after, before), before)) return true;
                }
            }
            public void CopyTo(Keys[] array, int index) { Volatile.Read(ref keys).CopyTo(array, index); }
            public IEnumerator<Keys> GetEnumerator() { return ((IEnumerable<Keys>)Volatile.Read(ref keys)).GetEnumerator(); }
            IEnumerator IEnumerable.GetEnumerator() { return GetEnumerator(); }
        }

        private sealed class HookSession
        {
            internal Thread Thread;
            internal IntPtr Handle;
            internal uint NativeThreadId;
            internal volatile bool StopRequested;
            internal readonly ManualResetEventSlim Ready = new ManualResetEventSlim(false);
            internal readonly ManualResetEventSlim Finished = new ManualResetEventSlim(false);
        }

        // A test adapter supplies a real independent managed message queue without
        // installing a system hook or generating keyboard input.
        internal interface IHookPlatform
        {
            bool IsSupported { get; }
            uint CurrentThreadId { get; }
            void CreateMessageQueue();
            IntPtr Install(KeyboardHookCallback callback);
            Keys[] ReadInitialModifiers();
            void Uninstall(IntPtr handle);
            void RunMessageLoop();
            void RequestExit(uint threadId);
            IntPtr Forward(IntPtr handle, int code, IntPtr message, ref KeyboardHookData data);
        }

        private sealed class Win32HookPlatform : IHookPlatform
        {
            public bool IsSupported { get { return Environment.OSVersion.Platform == PlatformID.Win32NT; } }
            public uint CurrentThreadId { get { return GetCurrentThreadId(); } }
            public void CreateMessageQueue() { NativeMessage message; PeekMessage(out message, IntPtr.Zero, 0, 0, 0); }
            public IntPtr Install(KeyboardHookCallback proc) { return SetWindowsHookEx(13, proc, GetModuleHandle(null), 0); }
            public Keys[] ReadInitialModifiers()
            {
                return new[] { Keys.LShiftKey, Keys.RShiftKey, Keys.LControlKey, Keys.RControlKey, Keys.LMenu, Keys.RMenu, Keys.LWin, Keys.RWin }
                    .Where(key => (GetAsyncKeyState((int)key) & 0x8000) != 0).ToArray();
            }
            public void Uninstall(IntPtr handle) { UnhookWindowsHookEx(handle); }
            public void RunMessageLoop()
            {
                NativeMessage message; int result;
                while ((result = GetMessage(out message, IntPtr.Zero, 0, 0)) > 0)
                { TranslateMessage(ref message); DispatchMessage(ref message); }
                if (result < 0) throw new Win32Exception(Marshal.GetLastWin32Error());
            }
            public void RequestExit(uint threadId) { PostThreadMessage(threadId, 0x12, UIntPtr.Zero, IntPtr.Zero); }
            public IntPtr Forward(IntPtr handle, int code, IntPtr message, ref KeyboardHookData data)
            { return CallNextHookEx(handle, code, message, ref data); }

            [StructLayout(LayoutKind.Sequential)]
            private struct NativeMessage
            { internal IntPtr Window; internal uint Message; internal UIntPtr WParam; internal IntPtr LParam; internal uint Time; internal int X, Y; internal uint Private; }
            [DllImport("user32.dll", SetLastError = true)]
            private static extern IntPtr SetWindowsHookEx(int hookType, KeyboardHookCallback proc, IntPtr module, uint threadId);
            [DllImport("user32.dll", SetLastError = true)]
            [return: MarshalAs(UnmanagedType.Bool)]
            private static extern bool UnhookWindowsHookEx(IntPtr hook);
            [DllImport("user32.dll")]
            private static extern IntPtr CallNextHookEx(IntPtr hook, int code, IntPtr message, ref KeyboardHookData data);
            [DllImport("user32.dll", SetLastError = true)]
            private static extern int GetMessage(out NativeMessage message, IntPtr window, uint minimum, uint maximum);
            [DllImport("user32.dll")]
            [return: MarshalAs(UnmanagedType.Bool)]
            private static extern bool PeekMessage(out NativeMessage message, IntPtr window, uint minimum, uint maximum, uint remove);
            [DllImport("user32.dll", SetLastError = true)]
            [return: MarshalAs(UnmanagedType.Bool)]
            private static extern bool PostThreadMessage(uint threadId, uint message, UIntPtr wParam, IntPtr lParam);
            [DllImport("user32.dll")]
            private static extern IntPtr DispatchMessage(ref NativeMessage message);
            [DllImport("user32.dll")]
            [return: MarshalAs(UnmanagedType.Bool)]
            private static extern bool TranslateMessage(ref NativeMessage message);
            [DllImport("user32.dll")]
            private static extern short GetAsyncKeyState(int key);
            [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
            private static extern IntPtr GetModuleHandle(string moduleName);
            [DllImport("kernel32.dll")]
            private static extern uint GetCurrentThreadId();
        }
    }
}
