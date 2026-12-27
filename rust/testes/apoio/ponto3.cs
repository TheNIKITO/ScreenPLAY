// Pontinho de 2x2 px quase transparente (1/255) em cada monitor, mudando a 60 Hz: ninguém vê, mas o Windows
// passa a ter quadro novo a cada atualização. Assim dá para medir a captura de verdade. Fecha sozinho.
using System; using System.Drawing; using System.Runtime.InteropServices; using System.Windows.Forms; using System.Collections.Generic; using System.Diagnostics;
class P : Form {
  [DllImport("dwmapi.dll")] static extern int DwmFlush();
  [DllImport("user32.dll")] static extern bool SetLayeredWindowAttributes(IntPtr h, uint k, byte a, uint f);
  [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
  protected override bool ShowWithoutActivation { get { return true; } }
  protected override CreateParams CreateParams { get { var p = base.CreateParams; p.ExStyle |= 0x80000 | 0x20 | 0x80 | 0x08000000 | 0x8; return p; } }
  P(Rectangle b) { FormBorderStyle = FormBorderStyle.None; StartPosition = FormStartPosition.Manual; ShowInTaskbar = false; MinimumSize = new Size(1, 1); Bounds = new Rectangle(b.Right - 8, b.Bottom - 1, 8, 1); }
  protected override void OnHandleCreated(EventArgs e) { base.OnHandleCreated(e); SetLayeredWindowAttributes(Handle, 0, 1, 2); }
  static void Main(string[] a) {
    SetProcessDPIAware(); Process.GetCurrentProcess().PriorityClass = ProcessPriorityClass.High; double s = a.Length > 0 ? double.Parse(a[0]) : 20; var l = new List<P>();
    foreach (var m in Screen.AllScreens) { var f = new P(m.Bounds); f.Show(); f.Size = new Size(8, 1); l.Add(f); }
    var t = Stopwatch.StartNew(); long n = 0;
    while (t.Elapsed.TotalSeconds < s) { DwmFlush(); n++; foreach (var f in l) using (var g = f.CreateGraphics()) for (int k = 0; k < 8; k++) g.FillRectangle((n >> k) % 2 == 0 ? Brushes.White : Brushes.Black, k, 0, 1, 1); Application.DoEvents(); }
    Console.WriteLine("ponto: " + (n / t.Elapsed.TotalSeconds).ToString("F1") + " Hz em " + l.Count + " monitor(es)");
  }
}
