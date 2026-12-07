using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Text;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace Pianino.DesignReview
{
    // Private registrations serve GDI TextRenderer and GDI+; no system install or network.
    internal static class ReviewFonts
    {
        private sealed class Face { public IntPtr Buffer; public IntPtr GdiHandle; public PrivateFontCollection Collection; public FontFamily Family; }
        private static readonly Dictionary<string, Face> faces = new Dictionary<string, Face>();
        private static readonly List<string> report = new List<string>();
        private static bool ready;
        [DllImport("gdi32.dll", SetLastError=true)] private static extern IntPtr AddFontMemResourceEx(IntPtr data, uint length, IntPtr reserved, ref uint count);
        [DllImport("gdi32.dll")] private static extern bool RemoveFontMemResourceEx(IntPtr handle);
        static ReviewFonts()
        {
            string[] names={"Manrope-Regular.ttf","Manrope-SemiBold.ttf","Manrope-Bold.ttf","Unbounded-Medium.ttf"};
            foreach(string name in names)
            {
                var face=new Face();
                try
                {
                    byte[] data;
                    using(Stream stream=Assembly.GetExecutingAssembly().GetManifestResourceStream("Pianino.DesignReview.Assets."+name))
                    {if(stream==null)throw new InvalidOperationException("Missing embedded resource: "+name);using(var memory=new MemoryStream()){stream.CopyTo(memory);data=memory.ToArray();}}
                    face.Buffer=Marshal.AllocCoTaskMem(data.Length);Marshal.Copy(data,0,face.Buffer,data.Length);
                    uint count=0;face.GdiHandle=AddFontMemResourceEx(face.Buffer,(uint)data.Length,IntPtr.Zero,ref count);
                    if(face.GdiHandle==IntPtr.Zero || count==0)throw new InvalidOperationException("GDI font registration failed");
                    face.Collection=new PrivateFontCollection();face.Collection.AddMemoryFont(face.Buffer,data.Length);
                    if(face.Collection.Families.Length==0)throw new InvalidOperationException("GDI+ font registration failed");
                    face.Family=face.Collection.Families[0];faces.Add(name,face);report.Add(name+"="+face.Family.Name+"; GDI and GDI+ ready");
                }
                catch(Exception e)
                {report.Add(name+" failed: "+e.Message);if(face.Collection!=null)face.Collection.Dispose();if(face.GdiHandle!=IntPtr.Zero)RemoveFontMemResourceEx(face.GdiHandle);if(face.Buffer!=IntPtr.Zero)Marshal.FreeCoTaskMem(face.Buffer);}
            }
            ready=faces.Count==names.Length;
            Application.ApplicationExit+=delegate
            {foreach(var face in faces.Values){face.Collection.Dispose();RemoveFontMemResourceEx(face.GdiHandle);Marshal.FreeCoTaskMem(face.Buffer);}faces.Clear();ready=false;};
        }
        public static bool Ready { get { return ready; } }
        public static string Report { get { return string.Join(" | ",report.ToArray()); } }
        public static string RegularFamily { get { Face f;return faces.TryGetValue("Manrope-Regular.ttf",out f)?f.Family.Name:"Segoe UI (fallback)"; } }
        public static string DisplayFamily { get { Face f;return faces.TryGetValue("Unbounded-Medium.ttf",out f)?f.Family.Name:"Segoe UI (fallback)"; } }
        public static Font Create(string name,float px,FontStyle style)
        {Face face;if(faces.TryGetValue(name,out face)){if(!face.Family.IsStyleAvailable(style))style=FontStyle.Regular;return new Font(face.Family,px,style,GraphicsUnit.Pixel);}return new Font("Segoe UI",px,style,GraphicsUnit.Pixel);}
    }
}
