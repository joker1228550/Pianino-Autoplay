using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Text;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Security.Cryptography;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    // The approved R2 font bytes are private to this process. GDI registration is
    // required by TextRenderer/native controls; GDI+ registration serves drawing.
    // No font installation, download or modification of the original TTF occurs.
    internal static class StudioFonts3180
    {
        private sealed class Face
        {
            internal IntPtr Buffer;
            internal IntPtr GdiHandle;
            internal PrivateFontCollection Collection;
            internal FontFamily Family;
        }

        private static readonly Dictionary<string, Face> faces = new Dictionary<string, Face>(StringComparer.Ordinal);
        private static readonly List<string> report = new List<string>();
        private static readonly bool windows = Environment.OSVersion.Platform == PlatformID.Win32NT;
        private static bool released;

        [DllImport("gdi32.dll", SetLastError = true)]
        private static extern IntPtr AddFontMemResourceEx(IntPtr data, uint length, IntPtr reserved, ref uint count);
        [DllImport("gdi32.dll")]
        private static extern bool RemoveFontMemResourceEx(IntPtr handle);

        static StudioFonts3180()
        {
            Load("Manrope-Regular.ttf", "Manrope", "d23d6eedf51dd495138aa1a83588027d4a63549cdfcc2fa5e0d8e84e09cf4cb1");
            Load("Manrope-SemiBold.ttf", "Manrope SemiBold", "f43edb46a08e1538413ea2383ef01ed93cdab191a2c57d2489d9590985858cf7");
            Load("Manrope-Bold.ttf", "Manrope", "484d10f0683e9e9f588de978f70cd3ad17cb3522bc0ca6efc4491c83429d323c");
            Load("Unbounded-Medium.ttf", "Unbounded Medium", "8ace04d59ab94e4dee1013a7ff336c1fc50bf14eaa0dac6dc4517ff591a56831");
            // Keep the registrations alive until all controls and their cached
            // Font objects have been disposed at application shutdown.
            AppDomain.CurrentDomain.ProcessExit += (sender, args) => Release();
        }

        internal static bool Ready { get { return !released && faces.Count == 4; } }
        internal static bool NativeWindowsReady { get { return windows && Ready && faces.Values.All(face => face.GdiHandle != IntPtr.Zero); } }
        internal static string Report { get { return string.Join(" | ", report.ToArray()); } }
        internal static string RegularFamily { get { return FamilyName("Manrope-Regular.ttf"); } }
        internal static string DisplayFamily { get { return FamilyName("Unbounded-Medium.ttf"); } }

        internal static Font Regular(float px) { return Create("Manrope-Regular.ttf", px, FontStyle.Regular); }
        internal static Font Medium(float px) { return Create("Manrope-SemiBold.ttf", px, FontStyle.Regular); }
        internal static Font Bold(float px) { return Create("Manrope-Bold.ttf", px, FontStyle.Bold); }
        internal static Font Display(float px) { return Create("Unbounded-Medium.ttf", px, FontStyle.Regular); }

        private static string FamilyName(string file)
        {
            Face face;
            return faces.TryGetValue(file, out face) ? face.Family.Name : "Embedded font unavailable";
        }

        private static void Load(string file, string expectedFamily, string expectedHash)
        {
            var face = new Face();
            try
            {
                byte[] bytes;
                using (Stream source = typeof(StudioFonts3180).Assembly.GetManifestResourceStream("Pianino.Fonts3180." + file))
                {
                    if (source == null) throw new InvalidOperationException("Missing embedded font: " + file);
                    using (var memory = new MemoryStream()) { source.CopyTo(memory); bytes = memory.ToArray(); }
                }
                using (var sha = SHA256.Create())
                {
                    string actual = BitConverter.ToString(sha.ComputeHash(bytes)).Replace("-", "").ToLowerInvariant();
                    if (!string.Equals(actual, expectedHash, StringComparison.Ordinal))
                        throw new InvalidOperationException("Embedded font checksum mismatch: " + file);
                }
                face.Buffer = Marshal.AllocCoTaskMem(bytes.Length);
                Marshal.Copy(bytes, 0, face.Buffer, bytes.Length);
                if (windows)
                {
                    uint count = 0;
                    face.GdiHandle = AddFontMemResourceEx(face.Buffer, (uint)bytes.Length, IntPtr.Zero, ref count);
                    if (face.GdiHandle == IntPtr.Zero || count == 0)
                        throw new InvalidOperationException("GDI font registration failed: " + Marshal.GetLastWin32Error());
                }
                face.Collection = new PrivateFontCollection();
                face.Collection.AddMemoryFont(face.Buffer, bytes.Length);
                if (face.Collection.Families.Length == 0) throw new InvalidOperationException("GDI+ font registration failed");
                face.Family = face.Collection.Families[0];
                if (!string.Equals(face.Family.Name, expectedFamily, StringComparison.OrdinalIgnoreCase))
                    throw new InvalidOperationException("Unexpected embedded family: " + face.Family.Name);
                faces.Add(file, face);
                report.Add(file + "=" + face.Family.Name + "; SHA256 verified; " + (windows ? "GDI and GDI+ ready" : "GDI+ only, non-Windows diagnostic host"));
            }
            catch (Exception error)
            {
                DisposeFace(face);
                report.Add(file + " failed: " + error.Message);
            }
        }

        private static Font Create(string file, float px, FontStyle style)
        {
            if (float.IsNaN(px) || float.IsInfinity(px) || px <= 0) throw new ArgumentOutOfRangeException(nameof(px));
            Face face;
            if (!released && faces.TryGetValue(file, out face))
            {
                if (!face.Family.IsStyleAvailable(style)) style = FontStyle.Regular;
                return new Font(face.Family, px, style, GraphicsUnit.Pixel);
            }
            // A production Windows build must never quietly substitute another
            // font. A non-Windows diagnostic host may still run model/layout work.
            if (windows) throw new InvalidOperationException("Не удалось загрузить встроенные шрифты Pianino Studio. " + Report);
            return new Font(FontFamily.GenericSansSerif, px, style, GraphicsUnit.Pixel);
        }

        private static void DisposeFace(Face face)
        {
            if (face.Family != null) face.Family.Dispose();
            if (face.Collection != null) face.Collection.Dispose();
            if (face.GdiHandle != IntPtr.Zero) RemoveFontMemResourceEx(face.GdiHandle);
            if (face.Buffer != IntPtr.Zero) Marshal.FreeCoTaskMem(face.Buffer);
        }

        private static void Release()
        {
            if (released) return;
            released = true;
            foreach (Face face in faces.Values) DisposeFace(face);
            faces.Clear();
        }
    }
}
