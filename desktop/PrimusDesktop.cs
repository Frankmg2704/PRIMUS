using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Forms;

internal static class Program {
 [STAThread] private static int Main(string[] args) {
  if (Array.Exists(args, a => String.Equals(a, "--smoke-test", StringComparison.OrdinalIgnoreCase))) {
   try {
    Application.EnableVisualStyles();
    Application.SetCompatibleTextRenderingDefault(false);
    using (var window = new MainWindow()) {
     window.ShowInTaskbar = false;
     window.Show();
     Application.DoEvents();
     return window.IsHandleCreated ? 0 : 2;
    }
   } catch (Exception ex) {
    // A nonzero exit code is consumed by the Windows CI smoke test.
    return ex is OutOfMemoryException ? 3 : 1;
   }
  }
  Application.EnableVisualStyles(); Application.SetCompatibleTextRenderingDefault(false); Application.Run(new MainWindow()); return 0;
 }
}
internal sealed class MainWindow : Form {
 readonly string appDir=AppDomain.CurrentDomain.BaseDirectory;
 readonly string dataDir=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"PRIMUS");
 readonly string modelDir;
 readonly ComboBox models=new ComboBox();
 readonly NumericUpDown threads=new NumericUpDown(), context=new NumericUpDown();
 readonly TextBox transcript=new TextBox(), message=new TextBox();
 readonly Button send=new Button(), start=new Button();
 Process chat; bool closing;
 public MainWindow() {
  modelDir=Path.Combine(dataDir,"models"); Directory.CreateDirectory(modelDir); Directory.CreateDirectory(dataDir);
  Text="PRIMUS"; MinimumSize=new Size(720,520); Size=new Size(900,680); StartPosition=FormStartPosition.CenterScreen;
  BuildUi(); LoadSettings(); RefreshModels(); FormClosing+=OnClosing;
 }
 void BuildUi() {
  var root=new TableLayoutPanel{Dock=DockStyle.Fill,Padding=new Padding(12),RowCount=4,ColumnCount=1};
  root.RowStyles.Add(new RowStyle(SizeType.AutoSize)); root.RowStyles.Add(new RowStyle(SizeType.Percent,100)); root.RowStyles.Add(new RowStyle(SizeType.AutoSize)); root.RowStyles.Add(new RowStyle(SizeType.AutoSize)); Controls.Add(root);
  var bar=new FlowLayoutPanel{Dock=DockStyle.Fill,AutoSize=true,WrapContents=true};
  bar.Controls.Add(new Label{Text="Modelo:",AutoSize=true,Margin=new Padding(3,9,3,3)});
  models.Width=310; models.DropDownStyle=ComboBoxStyle.DropDownList; bar.Controls.Add(models);
  var browse=new Button{Text="Abrir modelos",AutoSize=true}; browse.Click+=(s,e)=>{Directory.CreateDirectory(modelDir);Process.Start("explorer.exe",modelDir);}; bar.Controls.Add(browse);
  bar.Controls.Add(new Label{Text="Hilos:",AutoSize=true,Margin=new Padding(8,9,2,2)}); threads.Minimum=1;threads.Maximum=4;threads.Width=48;bar.Controls.Add(threads);
  bar.Controls.Add(new Label{Text="Contexto:",AutoSize=true,Margin=new Padding(8,9,2,2)});context.Minimum=512;context.Maximum=8192;context.Increment=512;context.Width=72;bar.Controls.Add(context);
  start.Text="Iniciar modelo";start.AutoSize=true;start.Click+=async(s,e)=>await StartChat();bar.Controls.Add(start);root.Controls.Add(bar,0,0);
  transcript.Dock=DockStyle.Fill;transcript.Multiline=true;transcript.ReadOnly=true;transcript.ScrollBars=ScrollBars.Vertical;transcript.Font=new Font("Segoe UI",10);transcript.BackColor=Color.White;root.Controls.Add(transcript,0,1);
  var entry=new TableLayoutPanel{Dock=DockStyle.Fill,ColumnCount=2,AutoSize=true};entry.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));entry.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
  message.Dock=DockStyle.Fill;message.Multiline=true;message.Height=58;message.KeyDown+=(s,e)=>{if(e.KeyCode==Keys.Enter&&!e.Shift){e.SuppressKeyPress=true;SendMessage();}};entry.Controls.Add(message,0,0);
  send.Text="Enviar";send.Width=90;send.Height=58;send.Click+=(s,e)=>SendMessage();entry.Controls.Add(send,1,0);root.Controls.Add(entry,0,2);
  root.Controls.Add(new Label{Text="IA local · CPU · Tus conversaciones permanecen en este equipo.",AutoSize=true,ForeColor=Color.DimGray,Padding=new Padding(2,8,2,0)},0,3);SetChatEnabled(false);
 }
 void LoadSettings(){threads.Value=2;context.Value=2048;string f=Path.Combine(dataDir,"desktop.conf");if(!File.Exists(f))return;foreach(string l in File.ReadAllLines(f)){string[]p=l.Split(new[]{'='},2);decimal n;if(p.Length==2&&decimal.TryParse(p[1],out n)){if(p[0]=="threads")threads.Value=Math.Max(1,Math.Min(4,n));if(p[0]=="context")context.Value=Math.Max(512,Math.Min(8192,n));}}}
 static string QuoteArg(string value) { return "\"" + value.Replace("\"", "\\\"") + "\""; }
 void SaveSettings(){File.WriteAllLines(Path.Combine(dataDir,"desktop.conf"),new[]{"threads="+threads.Value,"context="+context.Value});}
 void RefreshModels(){string selected=models.SelectedItem as string;models.Items.Clear();foreach(string f in Directory.GetFiles(modelDir,"*.gguf"))models.Items.Add(f);if(models.Items.Count>0)models.SelectedIndex=0;if(selected!=null&&models.Items.Contains(selected))models.SelectedItem=selected;if(models.Items.Count==0)Append("Copia el modelo .gguf en: "+modelDir+Environment.NewLine+"Luego pulsa Iniciar modelo."+Environment.NewLine);}
 async Task StartChat(){
  if(chat!=null&&!chat.HasExited)return;RefreshModels();if(models.SelectedItem==null){MessageBox.Show("No hay un modelo GGUF. Pulsa Abrir modelos y copia allí el archivo.","PRIMUS");return;}
  string exe=Path.Combine(appDir,"primus.exe"),server=Path.Combine(appDir,"llama-server.exe");if(!File.Exists(exe)||!File.Exists(server)){MessageBox.Show("Faltan archivos del motor. Reinstala PRIMUS.","PRIMUS");return;}SaveSettings();
  var psi=new ProcessStartInfo(exe){WorkingDirectory=appDir,UseShellExecute=false,CreateNoWindow=true,RedirectStandardInput=true,RedirectStandardOutput=true,RedirectStandardError=true};
  psi.Arguments = "chat --model " + QuoteArg(models.SelectedItem.ToString()) + " --llama-server " + QuoteArg(server) + " --threads " + threads.Value.ToString() + " --context " + context.Value.ToString();
  chat=new Process{StartInfo=psi,EnableRaisingEvents=true};try{chat.Start();SetChatEnabled(true);Append("Iniciando PRIMUS y cargando el modelo..."+Environment.NewLine);ReadOutput(chat);ReadErrors(chat);await Task.Delay(250);message.Focus();}catch(Exception ex){Append("No se pudo iniciar PRIMUS: "+ex.Message+Environment.NewLine);SetChatEnabled(false);}
 }
 async void ReadOutput(Process p){char[]b=new char[512];try{int n;while((n=await p.StandardOutput.ReadAsync(b,0,b.Length))>0)Append(new string(b,0,n));}catch(Exception){}if(!closing&&!IsDisposed)BeginInvoke((Action)(()=>{SetChatEnabled(false);Append(Environment.NewLine+"Sesión finalizada."+Environment.NewLine);}));}
 async void ReadErrors(Process p){try{string l;while((l=await p.StandardError.ReadLineAsync())!=null)Append(Environment.NewLine+"[Motor] "+l+Environment.NewLine);}catch(Exception){}}
 void SendMessage(){if(chat==null||chat.HasExited||String.IsNullOrWhiteSpace(message.Text))return;try{chat.StandardInput.WriteLine(message.Text.Trim());chat.StandardInput.Flush();message.Clear();}catch(Exception ex){Append(Environment.NewLine+"Error enviando mensaje: "+ex.Message+Environment.NewLine);}}
 void Append(string s){if(IsDisposed||!IsHandleCreated)return;if(InvokeRequired){try{BeginInvoke((Action)(()=>Append(s)));}catch(InvalidOperationException){}return;}transcript.AppendText(s);}
 void SetChatEnabled(bool active){send.Enabled=active;message.Enabled=active;start.Enabled=!active;models.Enabled=!active;threads.Enabled=!active;context.Enabled=!active;}
 void OnClosing(object sender,FormClosingEventArgs e){closing=true;try{if(chat!=null&&!chat.HasExited){chat.StandardInput.WriteLine("/salir");chat.StandardInput.Close();if(!chat.WaitForExit(4000))chat.Kill();}}catch(Exception){try{if(chat!=null&&!chat.HasExited)chat.Kill();}catch(Exception){}}}
}