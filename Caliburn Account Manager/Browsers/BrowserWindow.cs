using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace Caliburn.Browsers
{
    /// <summary>The frame around the built-in browser and CefSharp: back, reload and an address bar.</summary>
    internal sealed class BrowserWindow : Form
    {
        [DllImport("dwmapi.dll")] private static extern int DwmSetWindowAttribute(IntPtr window, int attribute, ref int value, int size);

        private static readonly Color Back = Color.FromArgb(24, 16, 25), Box = Color.FromArgb(17, 12, 20), Pink = Color.FromArgb(255, 149, 185);

        private readonly TextBox Address = new TextBox { BorderStyle = BorderStyle.None, BackColor = Box, ForeColor = Color.White, Font = new Font("Segoe UI", 10f), Dock = DockStyle.Fill };

        public event Action Backward, Reload;
        public event Action<string> Go;

        public BrowserWindow(Rectangle area, Control page)
        {
            Text = "Roblox";
            StartPosition = FormStartPosition.Manual;
            Bounds = area;
            BackColor = Back;
            AutoScaleMode = AutoScaleMode.Dpi;
            try { Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath); } catch { }

            var frame = new Panel { Dock = DockStyle.Fill, BackColor = Box, Padding = new Padding(10, 7, 10, 0), Margin = new Padding(4, 5, 8, 5) };
            frame.Controls.Add(Address);

            var bar = new TableLayoutPanel { Dock = DockStyle.Top, Height = 42, ColumnCount = 3, RowCount = 1, BackColor = Back };
            bar.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 40));
            bar.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 40));
            bar.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            bar.Controls.Add(Button("\uE72B", "Back", () => Backward?.Invoke()), 0, 0);
            bar.Controls.Add(Button("\uE72C", "Reload", () => Reload?.Invoke()), 1, 0);
            bar.Controls.Add(frame, 2, 0);

            page.Dock = DockStyle.Fill;
            Controls.Add(page);
            Controls.Add(bar);

            Address.KeyDown += (_, e) =>
            {
                if (e.KeyCode != Keys.Enter) return;
                e.SuppressKeyPress = true;

                string text = Address.Text.Trim();
                if (text.Length > 0) Go?.Invoke(text.Contains("://") ? text : $"https://{text}");
            };
        }

        private static Button Button(string symbol, string name, Action click)
        {
            var button = new Button { Text = symbol, AccessibleName = name, Dock = DockStyle.Fill, FlatStyle = FlatStyle.Flat, ForeColor = Pink, BackColor = Back, Font = new Font("Segoe MDL2 Assets", 10f), Margin = new Padding(4, 5, 0, 5), TabStop = false };
            button.FlatAppearance.BorderSize = 0;
            button.FlatAppearance.MouseOverBackColor = Color.FromArgb(60, 34, 48);
            button.Click += (_, __) => click();
            return button;
        }

        public void ShowAddress(string url, string title)
        {
            if (!Address.Focused) Address.Text = url;
            Text = string.IsNullOrWhiteSpace(title) ? "Roblox" : title;
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            int dark = 1;
            DwmSetWindowAttribute(Handle, 20, ref dark, 4);
        }
    }
}
