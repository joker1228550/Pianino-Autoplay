# CI only. Drive the owned file chooser without global input or screen coordinates.
if (-not ('PianinoLibraryDialog' -as [type])) {
Add-Type -TypeDefinition @'
using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public sealed class PianinoLibraryDialog {
    private delegate bool Visit(IntPtr hwnd, IntPtr data);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr w, uint command);
    [DllImport("user32.dll")] static extern IntPtr GetParent(IntPtr w);
    [DllImport("user32.dll")] static extern bool IsChild(IntPtr parent, IntPtr child);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr w);
    [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr w);
    [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr w, int id);
    [DllImport("user32.dll")] static extern bool EnumThreadWindows(uint thread, Visit visit, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, Visit visit, IntPtr data);
    [DllImport("user32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)] static extern int GetClassNameW(IntPtr w, StringBuilder buf, int len);
    [DllImport("user32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)] static extern int GetWindowTextW(IntPtr w, StringBuilder buf, int len);
    [DllImport("user32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)] static extern IntPtr SendMessageTimeoutW(
        IntPtr w, uint msg, IntPtr wp, string lp, uint options, uint timeout, out IntPtr result);
    [DllImport("user32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)] static extern IntPtr SendMessageTimeoutW(
        IntPtr w, uint msg, IntPtr wp, [Out] StringBuilder lp, uint options, uint timeout, out IntPtr result);
    [DllImport("user32.dll", ExactSpelling=true)] static extern bool PostMessageW(
        IntPtr w, uint msg, IntPtr wp, IntPtr lp);

    readonly Process child;
    readonly IntPtr owner;
    readonly uint thread;
    readonly bool folder;
    readonly bool cover;
    readonly string title;
    bool Owned(IntPtr w) {
        uint pid;
        return w != IntPtr.Zero && !child.HasExited &&
            GetWindowThreadProcessId(w, out pid) != 0 && pid == child.Id;
    }
    static string ClassOf(IntPtr w) {
        var text = new StringBuilder(128);
        GetClassNameW(w, text, text.Capacity);
        return text.ToString();
    }
    bool Chooser(IntPtr w) {
        if (!Owned(owner) || !Owned(w) || GetWindow(w, 4) != owner ||
            ClassOf(w) != "#32770" || !IsWindowVisible(w)) return false;
        var buf = new StringBuilder(160);
        GetWindowTextW(w, buf, buf.Capacity);
        return buf.ToString() == title;
    }
    public PianinoLibraryDialog(Process process, IntPtr window, bool folder, bool cover)
        : this(process, window, folder, cover, false) {}
    public PianinoLibraryDialog(Process process, IntPtr window, bool folder, bool cover, bool skill)
        : this(process, window, folder, cover, skill, false) {}
    public PianinoLibraryDialog(Process process, IntPtr window, bool folder, bool cover, bool skill, bool vocal)
        : this(process, window, folder, cover, skill, vocal, false) {}
    public PianinoLibraryDialog(Process process, IntPtr window, bool folder, bool cover, bool skill, bool vocal, bool take) {
        this.folder = folder;
        this.cover = cover || skill || vocal || take;
        title = take ? "Выберите сохранённый MIDI-дубль" : vocal ? "Выберите вокальную дорожку" : skill ? "Выберите профиль навыков" : cover ? "Выберите обложку" :
            folder ? "Моя музыка · добавить папку" : "Моя музыка · добавить файлы";
        child = process;
        owner = window;
        uint pid;
        thread = GetWindowThreadProcessId(owner, out pid);
        if (!Owned(owner) || thread == 0 || pid != child.Id)
            throw new InvalidOperationException("Wrong Studio owner for file selection.");
    }
    IntPtr Locate() {
        // An Explorer dialog may be hosted by a second STA in the same process.
        // The modal, enabled popup still belongs to our specific Studio window.
        var popup = GetWindow(owner, 6); // GW_ENABLEDPOPUP
        if (popup != owner && Chooser(popup)) return popup;
        IntPtr found = IntPtr.Zero;
        EnumThreadWindows(thread, (w, data) => {
            if (Chooser(w)) found = w;
            return found == IntPtr.Zero;
        }, IntPtr.Zero);
        return found;
    }
    // Modern Explorer dialogs host the file name in a ComboBox. Older
    // implementations expose edt1. Never type into an address or search field.
    IntPtr FileName(IntPtr dlg) {
        IntPtr known = IntPtr.Zero, candidate = IntPtr.Zero;
        int alternatives = 0;
        EnumChildWindows(dlg, (w, data) => {
            if (!Owned(w) || !IsWindowVisible(w) || !IsWindowEnabled(w) || ClassOf(w) != "Edit")
                return true;
            if (GetDlgCtrlID(w) == 0x480) known = w; // edt1
            bool combo = false;
            for (IntPtr p=GetParent(w); p!=IntPtr.Zero && p!=dlg && IsChild(dlg,p); p=GetParent(p)) {
                if (GetDlgCtrlID(p) == 0x47c) known = w; // cmb13
                if (ClassOf(p).StartsWith("ComboBox", StringComparison.Ordinal)) combo = true;
            }
            if (combo) { candidate = w; alternatives++; }
            return known == IntPtr.Zero;
        }, IntPtr.Zero);
        return known != IntPtr.Zero ? known : alternatives == 1 ? candidate : IntPtr.Zero;
    }
    string Names(string[] paths) {
        if (paths == null || (cover ? paths.Length != 1 : paths.Length < 2))
            throw new ArgumentException("Unexpected number of files for this chooser.");
        string directory = Path.GetDirectoryName(paths[0]);
        foreach (string path in paths) {
            if (!Path.IsPathFullyQualified(path) || !File.Exists(path) ||
                !String.Equals(Path.GetDirectoryName(path), directory, StringComparison.OrdinalIgnoreCase))
                throw new ArgumentException("Expected existing files from the initial folder.");
        }
        if (cover) return paths[0];
        return String.Join(" ", paths.Select(path => "\"" + Path.GetFileName(path) + "\""));
    }
    public int Run(bool cancel, string[] paths) {
        string names = cancel || folder ? "" : Names(paths);
        var timer = Stopwatch.StartNew();
        IntPtr dlg = IntPtr.Zero, edit = IntPtr.Zero;
        while (timer.ElapsedMilliseconds < 10000) {
            if (!Owned(owner)) throw new InvalidOperationException("Studio closed during file selection.");
            dlg = Locate();
            if (dlg != IntPtr.Zero && IsWindowEnabled(dlg) && !IsWindowEnabled(owner)) {
                if (folder || cancel) break;
                edit = FileName(dlg);
                if (edit != IntPtr.Zero) break;
            }
            Thread.Sleep(40);
        }
        if (!Chooser(dlg) || (!folder && !cancel && (edit == IntPtr.Zero || !Owned(edit) || !IsChild(dlg,edit))))
            throw new TimeoutException(dlg == IntPtr.Zero ? "Library chooser not found." : "File name field not found.");
        // Let the initial shell folder finish populating before the first
        // input. Ownership is revalidated after the wait.
        Thread.Sleep(180);
        if (!Chooser(dlg)) throw new InvalidOperationException("Library chooser closed before input.");
        if (!cancel && !folder) {
            // WM_SETTEXT and WM_GETTEXT are marshalled by USER32 across the
            // process boundary. CDM_* messages with local pointers are not.
            const uint flags = 2 | 32; // SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT
            IntPtr result;
            if (!Owned(edit) || !IsChild(dlg,edit) ||
                SendMessageTimeoutW(edit, 0x0C, IntPtr.Zero, names, flags, 2000, out result) == IntPtr.Zero ||
                result == IntPtr.Zero) throw new InvalidOperationException("File name update failed.");
            var actual = new StringBuilder(names.Length + 2);
            if (!Chooser(dlg) || !Owned(edit) || !IsChild(dlg,edit) ||
                SendMessageTimeoutW(edit, 0x0D, new IntPtr(actual.Capacity), actual, flags, 2000, out result) == IntPtr.Zero ||
                actual.ToString() != names) throw new InvalidOperationException("File name readback mismatch.");
        }
        int cmd = cancel ? 2 : 1;
        var button = GetDlgItem(dlg, cmd);
        if (!Chooser(dlg) || !IsWindowEnabled(dlg) || IsWindowEnabled(owner) ||
            !PostMessageW(dlg, 0x0111, new IntPtr(cmd), button))
            throw new InvalidOperationException("Could not post library dialog command.");
        timer.Restart();
        while (timer.ElapsedMilliseconds < 10000) {
            if (!Owned(owner)) throw new InvalidOperationException("Studio exited while dismissing the chooser.");
            if (!Chooser(dlg) && IsWindowEnabled(owner)) return cmd;
            Thread.Sleep(35);
        }
        throw new TimeoutException("Library file selection did not return to Studio.");
    }
}
'@
}

function Invoke-PianinoLibraryDialog {
    [CmdletBinding(DefaultParameterSetName='Open')]
    param(
        [Parameter(Mandatory)][Diagnostics.Process]$Process,
        [Parameter(Mandatory)][IntPtr]$Owner,
        [Parameter(Mandatory,ParameterSetName='Cancel')]
        [Parameter(ParameterSetName='Folder')][switch]$Cancel,
        [Parameter(Mandatory,ParameterSetName='Folder')][switch]$Folder,
        [Parameter(ParameterSetName='Cancel')]
        [Parameter(ParameterSetName='Open')][switch]$Cover,
        [Parameter(ParameterSetName='Cancel')]
        [Parameter(ParameterSetName='Open')][switch]$Skill,
        [Parameter(ParameterSetName='Cancel')]
        [Parameter(ParameterSetName='Open')][switch]$Vocal,
        [Parameter(ParameterSetName='Cancel')]
        [Parameter(ParameterSetName='Open')][switch]$Take,
        [Parameter(Mandatory,ParameterSetName='Open')][string[]]$Paths
    )
    $probe = [PianinoLibraryDialog]::new($Process,$Owner,[bool]$Folder,[bool]$Cover,[bool]$Skill,[bool]$Vocal,[bool]$Take)
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $id = $probe.Run([bool]$Cancel, $Paths)
    [ordered]@{
        system_dialog = $true
        owner_verified = $true
        folder = [bool]$Folder
        command = $id
        cancelled = [bool]$Cancel
        file_count = if ($Cancel -or $Folder) { 0 } else { $Paths.Length }
        names_verified = !$Cancel -and !$Folder
        elapsed_ms = $watch.ElapsedMilliseconds
    }
}
