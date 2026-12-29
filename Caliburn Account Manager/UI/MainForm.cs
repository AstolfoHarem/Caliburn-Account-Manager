using Caliburn.Browsers;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;
using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Windows.Forms;

namespace Caliburn
{
    /// <summary>
    /// A see-through window that only holds the web view. The page draws everything: the loading card, the window and the small pill.
    /// </summary>
    public sealed class MainForm : Form
    {
        [DllImport("user32.dll")] private static extern bool ReleaseCapture();
        [DllImport("user32.dll")] private static extern IntPtr SendMessage(IntPtr window, int message, IntPtr wParam, IntPtr lParam);
        [DllImport("user32.dll")] private static extern int GetDpiForWindow(IntPtr window);
        [DllImport("user32.dll")] private static extern short GetAsyncKeyState(int key);

        public const string Host = "caliburn.example", PhotoHost = "photos.example";

        /// <summary>Sizes include the room the page leaves around itself for shadows.</summary>
        private const int CardWidth = 560, CardHeight = 340, PillWidth = 247, PillHeight = 75;
        private static readonly Size Normal = new Size(1144, 804), Smallest = new Size(860, 640);

        public readonly WebView2 View = new WebView2 { Dock = DockStyle.Fill, DefaultBackgroundColor = Color.Transparent };

        private readonly Bridge Bridge;
        private bool Exiting, Asked;

        public string Mode { get; private set; } = "card";

        public MainForm()
        {
            Text = "Caliburn Account Manager";
            FormBorderStyle = FormBorderStyle.None;
            StartPosition = FormStartPosition.Manual;
            AutoScaleMode = AutoScaleMode.None;
            Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath);
            Controls.Add(View);

            Bridge = new Bridge(this);
            SetMode("card");
        }

        protected override CreateParams CreateParams
        {
            get
            {
                var values = base.CreateParams;
                values.Style |= 0x00020000 | 0x00080000; // minimize from the taskbar, system menu
                values.ExStyle |= 0x00200000;            // no own surface, so see-through parts really are
                return values;
            }
        }

        protected override void OnPaintBackground(PaintEventArgs e) { }

        /// <summary>Screen pixels per page pixel.</summary>
        private double Ratio => (IsHandleCreated ? GetDpiForWindow(Handle) / 96.0 : DpiOf(Screen.PrimaryScreen)) * PageScale;

        private static double PageScale => Settings.Number("General", "WindowScale", 0.5, 3);

        private static double DpiOf(Screen screen)
        {
            using var graphics = Graphics.FromHwnd(IntPtr.Zero);
            return graphics.DpiX / 96.0;
        }

        private Size Pixels(int width, int height) => new Size((int)Math.Round(width * Ratio), (int)Math.Round(height * Ratio));

        protected override async void OnShown(EventArgs e)
        {
            base.OnShown(e);

            try { await Open(); }
            catch (WebView2RuntimeNotFoundException)
            {
                if (MessageBox.Show(this, "The Microsoft Edge WebView2 Runtime is missing. Open its download page?", Text, MessageBoxButtons.YesNo, MessageBoxIcon.Warning) == DialogResult.Yes)
                    Process.Start(new ProcessStartInfo("https://developer.microsoft.com/microsoft-edge/webview2/") { UseShellExecute = true })?.Dispose();
                Exit();
            }
            catch (Exception error)
            {
                Log.Error("The window could not be opened", error);
                MessageBox.Show(this, $"The window could not be opened.\n\n{error.Message}\n\nDetails are in {Paths.Log}", Text, MessageBoxButtons.OK, MessageBoxIcon.Error);
                Exit();
            }
        }

        private async Task Open()
        {
            await View.EnsureCoreWebView2Async(await WebViewSession.Environment());

            var core = View.CoreWebView2;
            core.Settings.AreDefaultContextMenusEnabled = true;
            core.Settings.AreDevToolsEnabled = Settings.On("Developer", "DevMode");
            core.Settings.AreBrowserAcceleratorKeysEnabled = false;
            core.Settings.IsStatusBarEnabled = false;
            core.Settings.IsZoomControlEnabled = false;
            core.Settings.IsPinchZoomEnabled = false;
            core.Settings.IsSwipeNavigationEnabled = false;
            core.Settings.IsPasswordAutosaveEnabled = false;
            core.Settings.IsGeneralAutofillEnabled = false;
            core.Settings.AreHostObjectsAllowed = false;

            Directory.CreateDirectory(Paths.Photos);
            core.SetVirtualHostNameToFolderMapping(Host, Path.Combine(Paths.App, "Web"), CoreWebView2HostResourceAccessKind.DenyCors);
            core.SetVirtualHostNameToFolderMapping(PhotoHost, Paths.Photos, CoreWebView2HostResourceAccessKind.DenyCors);

            // The page is ours alone: nothing else may load in this window.
            core.NavigationStarting += (_, e) => e.Cancel = !Ours(e.Uri);
            core.NewWindowRequested += (_, e) => e.Handled = true;
            core.PermissionRequested += (_, e) => e.State = CoreWebView2PermissionState.Deny;
            core.ContextMenuRequested += (_, e) => e.Handled = !e.ContextMenuTarget.IsEditable;
            core.WebMessageReceived += (_, e) => { if (Ours(e.Source)) Bridge.Receive(e.WebMessageAsJson); };
            core.ProcessFailed += (_, e) =>
            {
                Log.Error($"The page stopped: {e.ProcessFailedKind} {e.Reason}");
                if (e.ProcessFailedKind == CoreWebView2ProcessFailedKind.RenderProcessExited) core.Reload();
            };

            View.ZoomFactor = PageScale;
            core.Navigate($"https://{Host}/index.html");
        }

        private static bool Ours(string url) => Uri.TryCreate(url, UriKind.Absolute, out var address) && address.Scheme == "https" && address.Host == Host;

        public void Post(string json)
        {
            if (IsDisposed || Disposing || !IsHandleCreated) return;

            try { BeginInvoke(new Action(() => View.CoreWebView2?.PostWebMessageAsJson(json))); }
            catch (InvalidOperationException) { } // closing
        }

        // Size and place

        public void SetMode(string mode)
        {
            if (mode == Mode && IsHandleCreated) return;

            Remember();
            Mode = mode;
            WindowState = FormWindowState.Normal;
            MinimumSize = Size.Empty;

            if (mode == "full")
            {
                Bounds = Saved("Bounds") is int[] saved && saved.Length == 4 ? OnScreen(new Rectangle(saved[0], saved[1], saved[2], saved[3])) : Centered(Pixels(Normal.Width, Normal.Height));
                MinimumSize = Pixels(Smallest.Width, Smallest.Height);
            }
            else if (mode == "pill")
            {
                var area = Screen.FromControl(this).WorkingArea;
                var size = Pixels(PillWidth, PillHeight);
                Bounds = OnScreen(Saved("PillPosition") is int[] at && at.Length == 2 ? new Rectangle(at[0], at[1], size.Width, size.Height) : new Rectangle(area.Right - size.Width, area.Bottom - size.Height, size.Width, size.Height));
            }
            else Bounds = Centered(Pixels(CardWidth, CardHeight));

            TopMost = mode == "pill" || Settings.On("Interface", "AlwaysOnTop");
        }

        private static int[] Saved(string name)
        {
            var parts = Settings.Get("Interface", name).Split(',');
            var values = parts.Select(part => int.TryParse(part, out int value) ? value : (int?)null).ToArray();
            return values.All(value => value.HasValue) ? values.Select(value => value.Value).ToArray() : null;
        }

        private void Remember()
        {
            if (!IsHandleCreated || WindowState != FormWindowState.Normal) return;
            if (Mode == "full") Settings.Set("Interface", "Bounds", $"{Left},{Top},{Width},{Height}");
            if (Mode == "pill") Settings.Set("Interface", "PillPosition", $"{Left},{Top}");
        }

        private Rectangle Centered(Size size)
        {
            var area = (IsHandleCreated ? Screen.FromControl(this) : Screen.FromPoint(Cursor.Position)).WorkingArea;
            size = new Size(Math.Min(size.Width, area.Width), Math.Min(size.Height, area.Height));
            return new Rectangle(area.Left + (area.Width - size.Width) / 2, area.Top + (area.Height - size.Height) / 2, size.Width, size.Height);
        }

        /// <summary>Brings a saved place back into view when screens have changed.</summary>
        private static Rectangle OnScreen(Rectangle bounds)
        {
            var area = Screen.FromRectangle(bounds).WorkingArea;
            bounds.Width = Math.Min(bounds.Width, area.Width);
            bounds.Height = Math.Min(bounds.Height, area.Height);
            bounds.X = Math.Max(area.Left, Math.Min(bounds.X, area.Right - bounds.Width));
            bounds.Y = Math.Max(area.Top, Math.Min(bounds.Y, area.Bottom - bounds.Height));
            return bounds;
        }

        public void ApplySettings()
        {
            if (Math.Abs(View.ZoomFactor - PageScale) > 0.001)
            {
                double change = PageScale / View.ZoomFactor;
                View.ZoomFactor = PageScale;

                if (Mode == "full" && WindowState == FormWindowState.Normal)
                {
                    MinimumSize = Size.Empty;
                    Bounds = OnScreen(new Rectangle(Left, Top, (int)(Width * change), (int)(Height * change)));
                    MinimumSize = Pixels(Smallest.Width, Smallest.Height);
                }
            }

            TopMost = Mode == "pill" || Settings.On("Interface", "AlwaysOnTop");
            if (View.CoreWebView2 != null) View.CoreWebView2.Settings.AreDevToolsEnabled = Settings.On("Developer", "DevMode");
        }

        /// <summary>Lets Windows move or resize the window from an edge the page reports.</summary>
        public void Grab(string edge)
        {
            int part = Array.IndexOf(new[] { "move", "", "", "", "", "", "", "", "w", "e", "n", "nw", "ne", "s", "sw", "se" }, edge);
            if (part < 0 || WindowState == FormWindowState.Maximized && edge != "move") return;

            // A quick flick may already be over. Without a pressed button the window would stick to the mouse.
            if (GetAsyncKeyState(SystemInformation.MouseButtonsSwapped ? 2 : 1) >= 0) return;

            ReleaseCapture();
            SendMessage(Handle, 0xA1, (IntPtr)(edge == "move" ? 2 : part + 2), IntPtr.Zero);
        }

        public void ToggleMaximized()
        {
            Remember();
            MaximizedBounds = new Rectangle(Point.Empty, Screen.FromControl(this).WorkingArea.Size);
            WindowState = WindowState == FormWindowState.Maximized ? FormWindowState.Normal : FormWindowState.Maximized;
        }

        private FormWindowState LastState;

        protected override void OnResize(EventArgs e)
        {
            base.OnResize(e);
            if (WindowState == LastState) return;
            LastState = WindowState;
            Ui.Push("window", new { maximized = WindowState == FormWindowState.Maximized });
        }

        protected override void WndProc(ref Message message)
        {
            // A double click on the header or the system menu can maximize it too, and must not cover the taskbar.
            if (message.Msg == 0x0112 && ((int)message.WParam & 0xFFF0) == 0xF030)
            {
                if (Mode == "full") ToggleMaximized();
                return;
            }

            if (message.Msg == Program.ShowMessage) { Reveal(); return; }

            base.WndProc(ref message);
        }

        /// <summary>Comes to the front, for example when the app is started a second time.</summary>
        public void Reveal()
        {
            if (WindowState == FormWindowState.Minimized) WindowState = FormWindowState.Normal;
            Activate();
            Ui.Push("reveal", null);
        }

        // Closing

        protected override void OnFormClosing(FormClosingEventArgs e)
        {
            if (!Exiting && !Asked && e.CloseReason == CloseReason.UserClosing && View.CoreWebView2 != null)
            {
                // The page plays its closing animation, then asks to exit. The timer covers a page that does not answer.
                e.Cancel = Asked = true;
                Ui.Push("exit", null);
                var timer = new Timer { Interval = 1200 };
                timer.Tick += (_, __) => { timer.Dispose(); Exit(); };
                timer.Start();
                return;
            }

            Remember();
            base.OnFormClosing(e);
        }

        public void Exit()
        {
            if (Exiting) return;
            Exiting = true;
            Close();
        }
    }
}
