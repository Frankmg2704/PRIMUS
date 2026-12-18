using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Text;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed class ResearchRequestsWindow : Form
{
    private readonly string core;
    private readonly ListBox list = new ListBox();
    private readonly TextBox detail = new TextBox();
    private readonly TextBox response = new TextBox();
    private readonly Label status = new Label();
    private bool busy;

    public ResearchRequestsWindow(string executable)
    {
        core = executable;
        Text = "PRIMUS · Solicitudes de investigación";
        MinimumSize = new Size(740, 540);
        Size = new Size(880, 640);
        StartPosition = FormStartPosition.CenterParent;
        BuildUi();
        Shown += async delegate { await RefreshList(); };
    }

    private void BuildUi()
    {
        var root = new TableLayoutPanel { Dock = DockStyle.Fill, Padding = new Padding(12), ColumnCount = 2, RowCount = 4 };
        root.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 42));
        root.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 58));
        root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
        root.RowStyles.Add(new RowStyle(SizeType.Percent, 55));
        root.RowStyles.Add(new RowStyle(SizeType.Percent, 45));
        root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
        Controls.Add(root);
        var heading = new Label { Text = "Solicitudes pendientes propuestas por PRIMUS", AutoSize = true, Font = new Font("Segoe UI", 10, FontStyle.Bold) };
        root.Controls.Add(heading, 0, 0);
        root.SetColumnSpan(heading, 2);
        list.Dock = DockStyle.Fill;
        list.SelectedIndexChanged += async delegate { await ShowSelected(); };
        root.Controls.Add(list, 0, 1);
        detail.Dock = DockStyle.Fill;
        detail.Multiline = true;
        detail.ReadOnly = true;
        detail.ScrollBars = ScrollBars.Vertical;
        root.Controls.Add(detail, 1, 1);
        var responsePanel = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 1, RowCount = 2 };
        responsePanel.RowStyles.Add(new RowStyle(SizeType.AutoSize));
        responsePanel.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
        responsePanel.Controls.Add(new Label { Text = "Respuesta del usuario (se conserva como NO VERIFICADA):", AutoSize = true }, 0, 0);
        response.Multiline = true;
        response.MaxLength = 5000;
        response.Dock = DockStyle.Fill;
        response.ScrollBars = ScrollBars.Vertical;
        responsePanel.Controls.Add(response, 0, 1);
        root.Controls.Add(responsePanel, 0, 2);
        root.SetColumnSpan(responsePanel, 2);
        var footer = new FlowLayoutPanel { Dock = DockStyle.Fill, AutoSize = true, WrapContents = true };
        var refresh = new Button { Text = "Actualizar", AutoSize = true };
        refresh.Click += async delegate { await RefreshList(); };
        footer.Controls.Add(refresh);
        var supply = new Button { Text = "Guardar respuesta", AutoSize = true };
        supply.Click += async delegate { await Supply(); };
        footer.Controls.Add(supply);
        var decline = new Button { Text = "Rechazar solicitud", AutoSize = true };
        decline.Click += async delegate { await Decline(); };
        footer.Controls.Add(decline);
        status.AutoSize = true;
        status.Margin = new Padding(10, 8, 3, 3);
        footer.Controls.Add(status);
        root.Controls.Add(footer, 0, 3);
        root.SetColumnSpan(footer, 2);
    }

    private static string Quote(string value)
    {
        var result = new StringBuilder();
        result.Append('"');
        int backslashes = 0;
        foreach (char character in value)
        {
            if (character == '\\') { backslashes++; continue; }
            if (character == '"') result.Append('\\', backslashes * 2 + 1);
            else result.Append('\\', backslashes);
            result.Append(character);
            backslashes = 0;
        }
        result.Append('\\', backslashes * 2);
        result.Append('"');
        return result.ToString();
    }
    private async Task<string> RunCore(string args)
    {
        if (!File.Exists(core)) throw new FileNotFoundException("No se encontró primus-core.exe.", core);
        return await Task.Run(() =>
        {
            var info = new ProcessStartInfo(core, args) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true };
            using (var process = new Process { StartInfo = info })
            {
                var output = new StringBuilder();
                var error = new StringBuilder();
                process.OutputDataReceived += delegate(object sender, DataReceivedEventArgs eventArgs)
                {
                    if (eventArgs.Data != null) lock (output) output.AppendLine(eventArgs.Data);
                };
                process.ErrorDataReceived += delegate(object sender, DataReceivedEventArgs eventArgs)
                {
                    if (eventArgs.Data != null) lock (error) error.AppendLine(eventArgs.Data);
                };
                process.Start();
                process.BeginOutputReadLine();
                process.BeginErrorReadLine();
                if (!process.WaitForExit(15000))
                {
                    try { process.Kill(); } catch (InvalidOperationException) { }
                    process.WaitForExit();
                    throw new TimeoutException("PRIMUS tardó demasiado.");
                }
                // The second wait lets asynchronous output/error handlers drain their final events.
                process.WaitForExit();
                string stdoutText;
                string stderrText;
                lock (output) stdoutText = output.ToString();
                lock (error) stderrText = error.ToString();
                if (process.ExitCode != 0)
                    throw new InvalidOperationException(String.IsNullOrWhiteSpace(stderrText) ? stdoutText : stderrText);
                return stdoutText;
            }
        });
    }

    private async Task RefreshList()
    {
        if (busy) return;
        busy = true;
        try
        {
            string previous = list.SelectedItem as string;
            string output = await RunCore("research-requests list --status pending --limit 100");
            list.Items.Clear();
            foreach (string line in output.Split(new[] { Environment.NewLine }, StringSplitOptions.RemoveEmptyEntries))
            {
                int bracket = line.IndexOf(" [", StringComparison.Ordinal);
                if (bracket > 0 && !line.StartsWith(" "))
                    list.Items.Add(line.Substring(0, bracket));
            }
            if (list.Items.Count == 0) detail.Text = "No hay solicitudes pendientes.";
            else if (previous != null && list.Items.Contains(previous)) list.SelectedItem = previous;
            else list.SelectedIndex = 0;
            status.Text = list.Items.Count + " solicitud(es) pendiente(s).";
        }
        catch (Exception error) { status.Text = error.Message; }
        finally { busy = false; }
        if (list.SelectedItem != null) await ShowSelected();
    }

    private async Task ShowSelected()
    {
        if (busy || list.SelectedItem == null) return;
        busy = true;
        try { detail.Text = await RunCore("research-requests show " + Quote(list.SelectedItem.ToString())); }
        catch (Exception error) { detail.Text = error.Message; }
        finally { busy = false; }
    }

    private async Task Supply()
    {
        if (busy || list.SelectedItem == null || String.IsNullOrWhiteSpace(response.Text))
        { status.Text = "Selecciona una solicitud y escribe una respuesta."; return; }
        busy = true;
        try
        {
            status.Text = await RunCore("research-requests supply " + Quote(list.SelectedItem.ToString()) + " " + Quote(response.Text.Trim()));
            response.Clear();
            busy = false;
            await RefreshList();
        }
        catch (Exception error) { status.Text = error.Message; }
        finally { busy = false; }
    }

    private async Task Decline()
    {
        if (busy || list.SelectedItem == null) return;
        if (MessageBox.Show("¿Rechazar esta solicitud? La decisión quedará registrada.", "PRIMUS", MessageBoxButtons.YesNo, MessageBoxIcon.Question) != DialogResult.Yes) return;
        busy = true;
        try
        {
            status.Text = await RunCore("research-requests decline " + Quote(list.SelectedItem.ToString()));
            busy = false;
            await RefreshList();
        }
        catch (Exception error) { status.Text = error.Message; }
        finally { busy = false; }
    }
}
