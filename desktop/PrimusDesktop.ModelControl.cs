using System;
using System.Diagnostics;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class MainWindow
{
    private void CancelResponse()
    {
        Process process = chat;
        if (process == null || process.HasExited || !cancelResponse.Enabled)
            return;
        try
        {
            WriteUtf8Line(process, "/cancelar");
            cancelResponse.Enabled = false;
            SetStatus("Cancelando la respuesta...", true);
        }
        catch (Exception error)
        {
            Append("No se pudo cancelar la respuesta: " + error.Message + Environment.NewLine);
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
                if (line.Contains("[PRIMUS_EVENT:GENERATION_SEGMENT]"))
                {
                    SetStatus("Entrega progresiva recibida.", false);
                    continue;
                }
                if (line.Contains("[PRIMUS_EVENT:GENERATION_CONTINUING]"))
                {
                    SetStatus("Preparando la siguiente entrega...", true);
                    continue;
                }
                if (line.Contains("[PRIMUS_EVENT:GENERATION_CANCELLED]"))
                {
                    SetStatus("Respuesta detenida. El modelo sigue disponible.", false);
                    continue;
                }
                if (line.Contains("[PRIMUS_EVENT:GENERATION_LIMIT_REACHED]"))
                {
                    SetStatus("Se alcanzó el límite de respuesta configurado.", false);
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
        cancelResponse.Enabled = modelReady && busy;
    }
    private void SetEngineRunning(bool active)
    {
        start.Enabled = !active;
        stop.Enabled = active;
        models.Enabled = !active;
        refresh.Enabled = !active;
        threads.Enabled = !active;
        context.Enabled = !active;
        deliveryWords.Enabled = !active;
        maxResponseWords.Enabled = !active;
        modelReady = false;
        SetGenerating(false);
    }
}
