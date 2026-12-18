using System;
using System.Diagnostics;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class MainWindow
{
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
}
