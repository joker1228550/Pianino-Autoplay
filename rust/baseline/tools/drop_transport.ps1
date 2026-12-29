# Child-owned numeric fixtures only. There are two mutually exclusive native
# routes: registered OLE (legacy style off) and the original legacy style.
# An OLE refusal is never replaced by a legacy send.
Add-Type -TypeDefinition @'
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;
public static class PianinoDropProbe {
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
    [DllImport("user32.dll", ExactSpelling=true)] private static extern IntPtr GetWindowLongPtrW(IntPtr w, int index);
    [DllImport("user32.dll", ExactSpelling=true)] private static extern IntPtr SendMessageTimeoutW(
        IntPtr w, uint msg, IntPtr wp, IntPtr lp, uint flags, uint ms, out IntPtr result);

    public static string LastTransport { get; private set; }
    public static int LastEnter { get; private set; }
    public static int LastDrop { get; private set; }
    public static int LastRegistered { get; private set; }
    public static bool LastLegacyStyle { get; private set; }

    private static IntPtr Owned(Process child) {
        child.Refresh();
        IntPtr w = child.MainWindowHandle;
        uint pid;
        if (child.HasExited || w == IntPtr.Zero ||
            GetWindowThreadProcessId(w, out pid) == 0 || pid != child.Id)
            throw new InvalidOperationException("Expected an owned fixture window.");
        return w;
    }
    private static int Query(Process child, IntPtr w, uint msg, int wp, int lp) {
        if (Owned(child) != w) throw new InvalidOperationException("Fixture window changed owner.");
        IntPtr result;
        if (SendMessageTimeoutW(w, msg, new IntPtr(wp), new IntPtr(lp), 0x23, 5000, out result) == IntPtr.Zero)
            throw new TimeoutException("No reply to owned drop fixture " + msg + "/" + wp);
        return unchecked((int)result.ToInt64());
    }
    private static int WaitMode(Process child, IntPtr w, int expected) {
        // Registration/revocation is deliberately outside APP's dispatch
        // borrow. Wait for the actual stable native pair, not an arbitrary sleep.
        var watch = Stopwatch.StartNew();
        while (watch.ElapsedMilliseconds < 3500) {
            int registered = Query(child,w,0x83a1,8,0);
            int reportedStyle = Query(child,w,0x83a1,9,0);
            bool style = (GetWindowLongPtrW(w,-20).ToInt64() & 0x10) != 0;
            if ((registered == 0 || registered == 1) &&
                reportedStyle == (style ? 1 : 0) && (registered == 1) != style &&
                (expected < 0 || expected == registered)) {
                LastRegistered = registered;
                LastLegacyStyle = style;
                return registered;
            }
            Thread.Sleep(10);
        }
        throw new InvalidOperationException("Expected exclusive native drop route (OLE=" + expected + ").");
    }
    private static void Begin(int id) {
        if (id < 1 || id > 8) throw new ArgumentOutOfRangeException("id");
        LastTransport = "";
        LastEnter = LastDrop = LastRegistered = -1;
        LastLegacyStyle = false;
    }
    private static int Legacy(Process child, IntPtr w, int id) {
        LastTransport = "WM_DROPFILES";
        // Keep the existing local HDROP transport and its original admission
        // result, explicitly guarded by the actual legacy style.
        if (LastRegistered != 0 || !LastLegacyStyle)
            throw new InvalidOperationException("Legacy fallback is not active.");
        return Query(child,w,0x8157,id,0);
    }
    private static int Ole(Process child, IntPtr w, int id, int zone, bool strict) {
        LastTransport = zone == 1 ? "OLE-full-library" : zone == 2 ? "OLE-compact-library" : "OLE-document";
        if (LastRegistered != 1 || LastLegacyStyle)
            throw new InvalidOperationException("Registered OLE target is not exclusive.");
        int argument = (id << 8) | zone;
        // Actual registered IDropTarget callbacks with the same numeric ID,
        // not a replacement import method. Reject effects remain observable.
        LastEnter = Query(child,w,0x83a1,1,argument);
        if (LastEnter != 1) {
            if (LastEnter != 0) throw new InvalidOperationException("OLE DragEnter failed: " + LastEnter);
            if (Query(child,w,0x83a1,3,argument) != 0)
                throw new InvalidOperationException("Rejected OLE gesture did not leave.");
            if (strict) throw new InvalidOperationException("Registered OLE rejected library fixture " + id);
            return 0;
        }
        LastDrop = Query(child,w,0x83a1,4,argument);
        if (LastDrop != 1) {
            if (LastDrop != 0) throw new InvalidOperationException("OLE Drop failed: " + LastDrop);
            if (strict) throw new InvalidOperationException("Registered OLE rejected library Drop " + id);
            return 0;
        }
        // A callback posts the delivery, not an import success. Let that
        // exact queue reach the normal owner route before the pre-existing
        // worker-barrier assertions read/release it.
        var watch = Stopwatch.StartNew();
        while (Query(child,w,0x83a1,11,0) != 0) {
            if (watch.ElapsedMilliseconds >= 3500)
                throw new TimeoutException("Accepted OLE delivery did not reach the owner.");
            Thread.Sleep(10);
        }
        return 1;
    }
    public static int Send(Process child, int id) {
        Begin(id);
        IntPtr w = Owned(child);
        return WaitMode(child,w,-1) == 1 ? Ole(child,w,id,3,false) : Legacy(child,w,id);
    }
    public static int SendLegacy(Process child, int id) {
        Begin(id);
        IntPtr w = Owned(child);
        WaitMode(child,w,0);
        return Legacy(child,w,id);
    }
    public static int SendLibrary(Process child, int id) {
        Begin(id);
        IntPtr w = Owned(child);
        WaitMode(child,w,1);
        return Ole(child,w,id,1,true);
    }
    public static int SendCompact(Process child, int id) {
        Begin(id);
        IntPtr w = Owned(child);
        WaitMode(child,w,1);
        return Ole(child,w,id,2,true);
    }
}
'@
