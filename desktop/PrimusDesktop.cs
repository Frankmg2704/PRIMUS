using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Forms;
internal static class Program
{
    [STAThread]
    private static int Main(string[] args)
    {
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        if (Array.Exists(args, a => String.Equals(
            a, "--smoke-test", StringComparison.OrdinalIgnoreCase)))
        {
            try
            {
                using (var window = new MainWindow())
                {
                    window.ShowInTaskbar = false;
                    window.Show();
                    Application.DoEvents();
                }
                return 0;
            }
            catch (Exception)
            {
                return 1;
            }
        }
        Application.Run(new MainWindow());
        return 0;
    }
}
