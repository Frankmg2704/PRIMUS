using System;
using System.Diagnostics;
using System.IO;
using System.Windows.Forms;

internal sealed partial class MainWindow
{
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
