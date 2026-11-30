using System.Drawing;
using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    // WinForms revisits the focused descendant during parent layout. Repeating
    // that automatic scroll pulls a manually scrolled long report back to its
    // old focus. A newly focused control must still be revealed for Tab users.
    internal sealed class DiagnosticScrollPanel3174 : Panel
    {
        private Control lastFocusedControl;

        protected override Point ScrollToControl(Control activeControl)
        {
            if (activeControl != null && activeControl.ContainsFocus)
            {
                Control focused = activeControl;
                while (!focused.Focused)
                {
                    Control childWithFocus = null;
                    foreach (Control child in focused.Controls)
                        if (child.ContainsFocus) { childWithFocus = child; break; }
                    if (childWithFocus == null) break;
                    focused = childWithFocus;
                }
                if (ReferenceEquals(lastFocusedControl, focused)) return DisplayRectangle.Location;
                lastFocusedControl = focused;
                return base.ScrollToControl(focused);
            }
            // Explicit requests to reveal an unfocused descendant still use
            // the regular WinForms calculation, including nested coordinates.
            return base.ScrollToControl(activeControl);
        }

        protected override void OnLeave(System.EventArgs e)
        {
            lastFocusedControl = null;
            base.OnLeave(e);
        }
    }
}
