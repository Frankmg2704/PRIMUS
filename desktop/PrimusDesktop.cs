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
internal sealed class MainWindow : Form
{
    private readonly string dataDir = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "PRIMUS");
    private string modelDir;
    private readonly ComboBox models = new ComboBox();
    private readonly NumericUpDown threads = new NumericUpDown();
    private readonly NumericUpDown context = new NumericUpDown();
    private readonly TextBox transcript = new TextBox();
    private readonly TextBox message = new TextBox();
    private readonly Button send = new Button();
    private readonly Button start = new Button();
    private readonly Button stop = new Button();
    private readonly Button refresh = new Button();
    private readonly Label status = new Label();
    private readonly ProgressBar activity = new ProgressBar();
    private Process chat;
    private bool closing;
    private bool modelReady;
    private bool engineRunning;
    public MainWindow()
    {
        modelDir = Path.Combine(dataDir, "models");
        Directory.CreateDirectory(dataDir);
        Directory.CreateDirectory(modelDir);
        Text = "PRIMUS";
        MinimumSize = new Size(720, 520);
        Size = new Size(900, 680);
        StartPosition = FormStartPosition.CenterScreen;
        BuildUi();
        LoadSettings();
        RefreshModels();
        FormClosing += OnClosing;
    }
    private void BuildUi()
    {
        var root = new TableLayoutPanel
        {
            Dock = DockStyle.Fill,
            Padding = new Padding(12),
            RowCount = 5,
            ColumnCount = 1
        };
        root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
        root.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
        root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
        root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
        root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
        Controls.Add(root);
        var toolbar = new FlowLayoutPanel
        {
            Dock = DockStyle.Fill,
            AutoSize = true,
            WrapContents = true
        };
        toolbar.Controls.Add(new Label
        {
            Text = "Modelo:",
            AutoSize = true,
            Margin = new Padding(3, 9, 3, 3)
        });
        models.Width = 300;
        models.DropDownStyle = ComboBoxStyle.DropDownList;
        toolbar.Controls.Add(models);
        var openFolder = new Button { Text = "Abrir modelos", AutoSize = true };
        openFolder.Click += delegate
        {
            Directory.CreateDirectory(modelDir);
            Process.Start("explorer.exe", modelDir);
        };
        toolbar.Controls.Add(openFolder);
        refresh.Text = "Actualizar";
        refresh.AutoSize = true;
        refresh.Click += delegate { RefreshModels(); };
        toolbar.Controls.Add(refresh);
        toolbar.Controls.Add(new Label
        {
            Text = "Hilos:",
            AutoSize = true,
            Margin = new Padding(8, 9, 2, 2)
        });
        threads.Minimum = 1;
        threads.Maximum = 4;
        threads.Width = 48;
        toolbar.Controls.Add(threads);
        toolbar.Controls.Add(new Label
        {
            Text = "Contexto:",
            AutoSize = true,
            Margin = new Padding(8, 9, 2, 2)
        });
        context.Minimum = 512;
        context.Maximum = 8192;
        context.Increment = 512;
        context.Width = 72;
        toolbar.Controls.Add(context);
        start.Text = "Iniciar modelo";
        start.AutoSize = true;
        start.Click += async delegate { await StartChat(); };
        toolbar.Controls.Add(start);
        stop.Text = "Detener modelo";
        stop.AutoSize = true;
        stop.Enabled = false;
        stop.Click += async delegate { await StopChat(); };
        toolbar.Controls.Add(stop);
        root.Controls.Add(toolbar, 0, 0);
        transcript.Dock = DockStyle.Fill;
        transcript.Multiline = true;
        transcript.ReadOnly = true;
        transcript.ScrollBars = ScrollBars.Vertical;
        transcript.Font = new Font("Segoe UI", 10);
        transcript.BackColor = Color.White;
        root.Controls.Add(transcript, 0, 1);
        var entry = new TableLayoutPanel
        {
            Dock = DockStyle.Fill,
            ColumnCount = 2,
            AutoSize = true
        };
        entry.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        entry.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
        message.Dock = DockStyle.Fill;
        message.Multiline = true;
        message.Height = 58;
        message.KeyDown += delegate(object sender, KeyEventArgs e)
        {
            if (e.KeyCode == Keys.Enter && !e.Shift)
            {
                e.SuppressKeyPress = true;
                SendMessage();
            }
        };
        entry.Controls.Add(message, 0, 0);
        send.Text = "Enviar";
        send.Width = 90;
        send.Height = 58;
        send.Click += delegate { SendMessage(); };
        entry.Controls.Add(send, 1, 0);
        root.Controls.Add(entry, 0, 2);
        var activityRow = new FlowLayoutPanel
        {
            Dock = DockStyle.Fill,
            AutoSize = true,
            WrapContents = false
        };
        status.Text = "Preparado. Selecciona un modelo GGUF para comenzar.";
        status.AutoSize = true;
        status.Margin = new Padding(2, 7, 12, 3);
        activityRow.Controls.Add(status);
        activity.Width = 170;
        activity.Height = 18;
        activity.Style = ProgressBarStyle.Marquee;
        activity.MarqueeAnimationSpeed = 28;
        activity.Visible = false;
        activityRow.Controls.Add(activity);
        root.Controls.Add(activityRow, 0, 3);
        root.Controls.Add(new Label
        {
            Text = "IA local · CPU · Tus conversaciones permanecen en este equipo.",
            AutoSize = true,
            ForeColor = Color.DimGray,
            Padding = new Padding(2, 8, 2, 0)
        }, 0, 4);
        SetEngineRunning(false);
        SetGenerating(false);
    }
    private void LoadSettings()
    {
        threads.Value = 2;
        context.Value = 2048;
        string file = Path.Combine(dataDir, "desktop.conf");
        if (!File.Exists(file))
            return;
        foreach (string line in File.ReadAllLines(file))
        {
            string[] parts = line.Split(new[] { '=' }, 2);
            decimal value;
            if (parts.Length != 2 || !Decimal.TryParse(parts[1], out value))
                continue;
            if (parts[0] == "threads")
                threads.Value = Math.Max(1, Math.Min(4, value));
            if (parts[0] == "context")
                context.Value = Math.Max(512, Math.Min(8192, value));
        }
    }
    private void SaveSettings()
    {
        File.WriteAllLines(Path.Combine(dataDir, "desktop.conf"), new[]
        {
            "threads=" + threads.Value,
            "context=" + context.Value
        });
    }
    private static string QuoteArgument(string value)
    {
        var result = new System.Text.StringBuilder();
        result.Append('"');
        int backslashes = 0;
        foreach (char character in value)
        {
            if (character == '\\')
            {
                backslashes++;
                continue;
            }
            if (character == '"')
                result.Append('\\', backslashes * 2 + 1);
            else
                result.Append('\\', backslashes);
            result.Append(character);
            backslashes = 0;
        }
        result.Append('\\', backslashes * 2);
        result.Append('"');
        return result.ToString();
    }
    private void RefreshModels()
    {
        string selected = models.SelectedItem as string;
        models.Items.Clear();
        foreach (string file in Directory.GetFiles(modelDir, "*.gguf"))
            models.Items.Add(file);
        if (selected != null && models.Items.Contains(selected))
            models.SelectedItem = selected;
        else if (models.Items.Count > 0)
            models.SelectedIndex = 0;
        if (models.Items.Count == 0)
        {
            Append("Copia el modelo .gguf en: " + modelDir + Environment.NewLine);
            SetStatus("Falta un modelo GGUF.", false);
        }
        else if (!modelReady)
        {
            SetStatus("Modelo detectado. Listo para iniciar.", false);
        }
    }
    private async Task StartChat()
    {
        if (chat != null && !chat.HasExited)
            return;
        RefreshModels();
        if (models.SelectedItem == null)
        {
            MessageBox.Show(
                "No hay un modelo GGUF. Pulsa Abrir modelos, copia allí el archivo y pulsa Actualizar.",
                "PRIMUS");
            return;
        }
        string appDir = AppDomain.CurrentDomain.BaseDirectory;
        string core = Path.Combine(appDir, "primus-core.exe");
        string server = Path.Combine(appDir, "llama-server.exe");
        if (!File.Exists(core) || !File.Exists(server))
        {
            MessageBox.Show("Faltan archivos del motor. Reinstala PRIMUS.", "PRIMUS");
            return;
        }
        SaveSettings();
        var info = new ProcessStartInfo(core)
        {
            WorkingDirectory = appDir,
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true
        };
        // Use explicit UTF-8 stream wrappers. ProcessStartInfo encoding properties
        // are unavailable on the .NET Framework 4.0 reference assemblies used here.
        info.Arguments =
            "chat --model " + QuoteArgument(models.SelectedItem.ToString()) +
            " --llama-server " + QuoteArgument(server) +
            " --threads " + threads.Value +
            " --context " + context.Value +
            " --max-tokens 384";
        info.EnvironmentVariables["PRIMUS_DESKTOP_EVENTS"] = "1";
        chat = new Process { StartInfo = info, EnableRaisingEvents = true };
        try
        {
            SetEngineRunning(true);
            SetGenerating(false);
            SetStatus("Iniciando motor y cargando el modelo...", true);
            chat.Start();
            Append("Iniciando PRIMUS y cargando el modelo..." + Environment.NewLine);
            ReadOutput(chat);
            ReadErrors(chat);
            await Task.Delay(150);
            message.Focus();
        }
        catch (Exception error)
        {
            SetStatus("No se pudo iniciar el motor.", false);
            Append("No se pudo iniciar PRIMUS: " + error.Message + Environment.NewLine);
            if (chat != null)
            {
                chat.Dispose();
                chat = null;
            }
            SetEngineRunning(false);
        }
    }
    private async Task StopChat()
    {
        Process process = chat;
        if (process == null || process.HasExited)
        {
            SetEngineRunning(false);
            return;
        }

        stop.Enabled = false;
        SetStatus("Deteniendo el modelo y liberando recursos...", true);
        try
        {
            // The CLI processes /salir after any current generation completes.
            WriteUtf8Line(process, "/salir");
            process.StandardInput.Close();
            bool exited = await Task.Run(() => process.WaitForExit(8000));
            if (!exited && !process.HasExited)
            {
                Append("La parada normal tardó demasiado; cerrando el árbol del motor..." + Environment.NewLine);
                using (var killer = Process.Start(new ProcessStartInfo
                {
                    FileName = "taskkill.exe",
                    Arguments = "/PID " + process.Id + " /T /F",
                    UseShellExecute = false,
                    CreateNoWindow = true
                }))
                {
                    if (killer != null)
                        await Task.Run(() => killer.WaitForExit(3000));
                }
                await Task.Run(() => process.WaitForExit(3000));
            }
        }
        catch (Exception error)
        {
            Append("Error al detener el modelo: " + error.Message + Environment.NewLine);
            try
            {
                if (!process.HasExited)
                    process.Kill();
            }
            catch (Exception) { }
        }
    }
    private async void ReadOutput(Process process)
    {
        try
        {
            string line;
            using (var output = new StreamReader(
                process.StandardOutput.BaseStream, new System.Text.UTF8Encoding(false)))
            while ((line = await output.ReadLineAsync()) != null)
            {
                if (closing || IsDisposed)
                    break;
                if (line.Contains("[PRIMUS_EVENT:MODEL_READY]"))
                {
                    modelReady = true;
                    SetGenerating(false);
                    SetStatus("Modelo listo. Ya puedes conversar.", false);
                    continue;
                }
                if (line.Contains("[PRIMUS_EVENT:GENERATION_STARTED]"))
                {
                    SetGenerating(true);
                    SetStatus("Generando respuesta...", true);
                    continue;
                }
                if (line.Contains("[PRIMUS_EVENT:GENERATION_FINISHED]"))
                {
                    SetGenerating(false);
                    SetStatus("Modelo listo. Ya puedes conversar.", false);
                    continue;
                }
                if (line.StartsWith("Tú> "))
                    line = line.Substring(4);
                if (line.StartsWith("PRIMUS> "))
                    line = line.Substring(8);
                Append(line + Environment.NewLine);
            }
        }
        catch (Exception error)
        {
            if (!closing && !IsDisposed)
                Append("Error leyendo salida: " + error.Message + Environment.NewLine);
        }
        if (!closing && !IsDisposed)
        {
            try { process.WaitForExit(2000); }
            catch (InvalidOperationException) { }
            SetEngineRunning(false);
            SetGenerating(false);
            SetStatus(process.HasExited && process.ExitCode == 0
                ? "Motor detenido."
                : "El motor terminó con un error.", false);
            Append(Environment.NewLine + "Sesión finalizada." + Environment.NewLine);
            if (Object.ReferenceEquals(chat, process))
            {
                chat.Dispose();
                chat = null;
            }
        }
    }
    private async void ReadErrors(Process process)
    {
        try
        {
            string line;
            using (var errors = new StreamReader(
                process.StandardError.BaseStream, new System.Text.UTF8Encoding(false)))
            {
                while ((line = await errors.ReadLineAsync()) != null)
                    Append(Environment.NewLine + "[Motor] " + line + Environment.NewLine);
            }
        }
        catch (Exception) { }
    }
    private void SendMessage()
    {
        if (!modelReady || chat == null || chat.HasExited ||
            String.IsNullOrWhiteSpace(message.Text))
            return;
        try
        {
            string prompt = message.Text.Trim();
            WriteUtf8Line(chat, prompt);
            Append(Environment.NewLine + "Tú> " + prompt + Environment.NewLine);
            message.Clear();
            SetGenerating(true);
            SetStatus("Generando respuesta...", true);
        }
        catch (Exception error)
        {
            SetGenerating(false);
            SetStatus("No se pudo enviar el mensaje.", false);
            Append("Error enviando mensaje: " + error.Message + Environment.NewLine);
        }
    }
    private static void WriteUtf8Line(Process process, string value)
    {
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(value + Environment.NewLine);
        process.StandardInput.BaseStream.Write(bytes, 0, bytes.Length);
        process.StandardInput.BaseStream.Flush();
    }
    private void Append(string value)
    {
        if (IsDisposed || !IsHandleCreated)
            return;
        if (InvokeRequired)
        {
            try { BeginInvoke((Action)(() => Append(value))); }
            catch (InvalidOperationException) { }
            return;
        }
        transcript.AppendText(value);
    }
    private void SetStatus(string value, bool busy)
    {
        if (IsDisposed)
            return;
        status.Text = value;
        activity.Visible = busy;
    }
    private void SetGenerating(bool busy)
    {
        send.Enabled = modelReady && !busy;
        message.Enabled = modelReady && !busy;
    }
    private void SetEngineRunning(bool active)
    {
        engineRunning = active;
        start.Enabled = !active;
        stop.Enabled = active;
        models.Enabled = !active;
        refresh.Enabled = !active;
        threads.Enabled = !active;
        context.Enabled = !active;
        modelReady = false;
        SetGenerating(false);
    }
    private void OnClosing(object sender, FormClosingEventArgs args)
    {
        closing = true;
        try
        {
            if (chat == null || chat.HasExited)
                return;
            WriteUtf8Line(chat, "/salir");
            chat.StandardInput.Close();
            if (!chat.WaitForExit(5000))
            {
                var killer = Process.Start(new ProcessStartInfo
                {
                    FileName = "taskkill.exe",
                    Arguments = "/PID " + chat.Id + " /T /F",
                    UseShellExecute = false,
                    CreateNoWindow = true
                });
                if (killer != null)
                    killer.Dispose();
                chat.WaitForExit(3000);
            }
        }
        catch (Exception)
        {
            try
            {
                if (chat != null && !chat.HasExited)
                    chat.Kill();
            }
            catch (Exception) { }
        }
    }
}
