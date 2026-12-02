using System;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Threading;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class RecognitionRuntimeSize3175RegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        string root = Path.Combine(Path.GetTempPath(), "pianino-runtime-size3175-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(root);
        try
        {
            string zip = Path.Combine(root, "synthetic.zip");
            using (var archive = ZipFile.Open(zip, ZipArchiveMode.Create))
            {
                Entry(archive, "torch/lib/_C.lib", "synthetic linker archive");
                Entry(archive, "torch/lib/torch_cpu.dll", "runtime dll");
                Entry(archive, "torch/lib/unlisted.lib", "unknown library");
                Entry(archive, "other/_C.lib", "unrelated path");
                Entry(archive, "torch/include/header.h", "header");
                Entry(archive, "torch/__init__.py", "module");
                Entry(archive, "torch-2.5.1.dist-info/LICENSE", "license");
            }
            // Synthetic entries exercise extraction policy after the separately
            // tested download verification boundary; these are not model files.
            string output = Path.Combine(root, "new-runtime");
            var package = Pinned();
            SongRecognitionRuntime3170.ExtractPackageZip3175(zip, output, package, CancellationToken.None);
            check(!File.Exists(Path.Combine(output, "torch/lib/_C.lib"))
                && Directory.GetFiles(output, "*", SearchOption.AllDirectories).Length == 6
                && File.ReadAllText(Path.Combine(output, "torch/lib/torch_cpu.dll")) == "runtime dll"
                && File.ReadAllText(Path.Combine(output, "torch/__init__.py")) == "module"
                && File.ReadAllText(Path.Combine(output, "torch-2.5.1.dist-info/LICENSE")) == "license",
                "3175 fresh pinned CPU extraction omits only named link archives and preserves runtime code and licenses");
            string normal = Path.Combine(root, "ordinary-zip");
            SongRecognitionRuntime3170.ExtractZip(zip, normal, CancellationToken.None);
            check(File.Exists(Path.Combine(normal, "torch/lib/_C.lib")),
                "3175 ordinary ZIP extraction retains its complete original behavior");
            foreach (string change in new[] { "hash", "id", "bytes", "target" })
            {
                var other = Pinned();
                if (change == "hash") other.sha256 = new string('a', 64);
                if (change == "id") other.id = "torch-future";
                if (change == "bytes") other.bytes++;
                if (change == "target") other.zipTarget = "other";
                string retained = Path.Combine(root, change);
                SongRecognitionRuntime3170.ExtractPackageZip3175(zip, retained, other, CancellationToken.None);
                check(File.Exists(Path.Combine(retained, "torch/lib/_C.lib")),
                    "3175 a different package " + change + " cannot activate the pinned runtime reduction");
            }
            package.maxExpandedBytes = 10; package.maxEntryBytes = 10;
            check(Rejects(() => SongRecognitionRuntime3170.ExtractPackageZip3175(zip, Path.Combine(root, "bounded"), package, CancellationToken.None)),
                "3175 omitted link archives still count toward expansion and individual file limits");
            string duplicate = Path.Combine(root, "duplicate.zip");
            using (var archive = ZipFile.Open(duplicate, ZipArchiveMode.Create))
            { Entry(archive, "torch/lib/_C.lib", "one"); Entry(archive, "TORCH/LIB/_C.LIB", "two"); }
            check(Rejects(() => SongRecognitionRuntime3170.ExtractPackageZip3175(duplicate, Path.Combine(root, "duplicate"), Pinned(), CancellationToken.None)),
                "3175 Windows-equivalent duplicates are rejected even when the first link archive was omitted");
            string traversal = Path.Combine(root, "traversal.zip");
            using (var archive = ZipFile.Open(traversal, ZipArchiveMode.Create)) Entry(archive, "../_C.lib", "outside");
            check(Rejects(() => SongRecognitionRuntime3170.ExtractPackageZip3175(traversal, Path.Combine(root, "traversal"), Pinned(), CancellationToken.None))
                && !File.Exists(Path.Combine(root, "_C.lib")),
                "3175 runtime reduction preserves traversal protection");
            using (var cancellation = new CancellationTokenSource())
            {
                cancellation.Cancel(); bool cancelled = false;
                try { SongRecognitionRuntime3170.ExtractPackageZip3175(zip, Path.Combine(root, "cancelled"), Pinned(), cancellation.Token); }
                catch (OperationCanceledException) { cancelled = true; }
                check(cancelled, "3175 cancellation remains observable before processing omitted entries");
            }
            check(File.ReadAllText(Path.Combine(normal, "torch/lib/_C.lib")) == "synthetic linker archive" && File.Exists(zip),
                "3175 a new extraction leaves the source package and a pre-existing complete runtime untouched");
        }
        finally { if (Directory.Exists(root)) Directory.Delete(root, true); }
    }
    private static RecognitionPackage3170 Pinned()
    {
        return new RecognitionPackage3170 { id = "torch-2.5.1-cpu", archive = "zip", zipTarget = "Lib/site-packages",
            bytes = 205462169, sha256 = "81531d4d5ca74163dc9574b87396531e546a60cceb6253303c7db6a21e867fdf" };
    }
    private static void Entry(ZipArchive archive, string name, string text)
    { using (var writer = new StreamWriter(archive.CreateEntry(name).Open())) writer.Write(text); }
    private static bool Rejects(Action action)
    { try { action(); return false; } catch (InvalidDataException) { return true; } }
}
