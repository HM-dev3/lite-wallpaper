using System;
using System.Collections;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Text;
using System.IO;
using System.IO.Compression;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
using System.Security.Cryptography;
using System.Security.Principal;
using System.Text;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Microsoft.Win32;

[assembly: AssemblyTitle("Lite Wallpaper Setup")]
[assembly: AssemblyProduct("Lite Wallpaper")]
[assembly: AssemblyCompany("Hasib (@HM-dev3)")]
[assembly: AssemblyDescription("Lite Wallpaper per-user setup wizard")]
[assembly: AssemblyCopyright("Copyright (c) 2026 Hasib (HM-dev3)")]
[assembly: AssemblyVersion("@PACKAGE_ASSEMBLY_VERSION@")]
[assembly: AssemblyFileVersion("@PACKAGE_ASSEMBLY_VERSION@")]
[assembly: AssemblyInformationalVersion("@PACKAGE_VERSION@ setup; runtime @PACKAGE_COMMIT@")]

internal static class SetupTheme
{
    public static readonly Color Bg = Color.FromArgb(5, 5, 5);
    public static readonly Color SidebarBg = Color.FromArgb(8, 8, 8);
    public static readonly Color Surface = Color.FromArgb(17, 17, 17);
    public static readonly Color SurfaceHi = Color.FromArgb(28, 28, 28);
    public static readonly Color Well = Color.FromArgb(10, 10, 10);
    public static readonly Color Border = Color.FromArgb(42, 42, 42);
    public static readonly Color BorderSoft = Color.FromArgb(26, 26, 26);
    public static readonly Color Text = Color.FromArgb(245, 245, 245);
    public static readonly Color TextSub = Color.FromArgb(166, 166, 166);
    public static readonly Color Muted = Color.FromArgb(114, 114, 114);
    public static readonly Color Accent = Color.FromArgb(255, 255, 255);
    public static readonly Color AccentHi = Color.FromArgb(232, 232, 232);
    public static readonly Color AccentPress = Color.FromArgb(204, 204, 204);
    public static readonly Color AccentSoft = Color.FromArgb(28, 28, 28);
    public static readonly Color AccentLine = Color.FromArgb(86, 86, 86);
    public static readonly Color InkDark = Color.FromArgb(8, 8, 8);
    public static readonly Color ErrorBg = Color.FromArgb(26, 26, 26);
    public static readonly Color ErrorLine = Color.FromArgb(235, 235, 235);
    public static readonly Color ErrorText = Color.FromArgb(255, 255, 255);

    public static GraphicsPath RoundedRect(Rectangle bounds, int radius)
    {
        var path = new GraphicsPath();
        if (radius <= 0) {
            path.AddRectangle(bounds);
            return path;
        }
        int d = Math.Min(radius * 2, Math.Min(bounds.Width, bounds.Height));
        if (d <= 0) {
            path.AddRectangle(bounds);
            return path;
        }
        var arc = new Rectangle(bounds.Location, new Size(d, d));
        path.AddArc(arc, 180, 90);
        arc.X = bounds.Right - d;
        path.AddArc(arc, 270, 90);
        arc.Y = bounds.Bottom - d;
        path.AddArc(arc, 0, 90);
        arc.X = bounds.Left;
        path.AddArc(arc, 90, 90);
        path.CloseFigure();
        return path;
    }

    public static void DrawSunlitBorder(Graphics g, GraphicsPath path, Rectangle rect, float width)
    {
        using (var grad = new LinearGradientBrush(
            new Point(rect.Left, rect.Top),
            new Point(rect.Right, rect.Bottom),
            Color.FromArgb(68, 255, 255, 255),
            Color.FromArgb(16, 255, 255, 255)))
        using (var pen = new Pen(grad, width)) {
            g.DrawPath(pen, path);
        }
    }

    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int attrValue, int attrSize);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr GetModuleHandle(string lpModuleName);

    [DllImport("user32.dll", SetLastError = true)]
    private static extern IntPtr LoadImage(IntPtr hInst, IntPtr lpszName, uint uType, int cx, int cy, uint fuLoad);

    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool DestroyIcon(IntPtr hIcon);

    [DllImport("user32.dll", CharSet = CharSet.Auto)]
    private static extern IntPtr SendMessage(IntPtr hWnd, int msg, IntPtr wParam, IntPtr lParam);

    [DllImport("user32.dll")]
    private static extern int GetSystemMetrics(int nIndex);

    public static Icon LoadEmbeddedIcon(int px)
    {
        try {
            IntPtr hMod = GetModuleHandle(null);
            if (hMod != IntPtr.Zero) {
                int cx = px > 0 ? px : GetSystemMetrics(px < 0 ? 49 : 11);
                int cy = px > 0 ? px : GetSystemMetrics(px < 0 ? 50 : 12);
                if (cx <= 0) cx = px < 0 ? 16 : 32;
                if (cy <= 0) cy = px < 0 ? 16 : 32;
                IntPtr hIcon = LoadImage(hMod, (IntPtr)32512, 1, cx, cy, 0);
                if (hIcon != IntPtr.Zero) {
                    try {
                        using (var wrapped = Icon.FromHandle(hIcon)) {
                            return (Icon)wrapped.Clone();
                        }
                    } finally {
                        DestroyIcon(hIcon);
                    }
                }
            }
        } catch { }
        try {
            return Icon.ExtractAssociatedIcon(Assembly.GetExecutingAssembly().Location);
        } catch {
            return null;
        }
    }

    public static void ApplyWindowIcons(IntPtr hwnd, Icon bigIcon, Icon smallIcon)
    {
        if (hwnd == IntPtr.Zero) return;
        const int WM_SETICON = 0x0080;
        if (bigIcon != null) SendMessage(hwnd, WM_SETICON, (IntPtr)1, bigIcon.Handle);
        if (smallIcon != null) SendMessage(hwnd, WM_SETICON, (IntPtr)0, smallIcon.Handle);
    }

    public static void ApplyDarkChrome(IntPtr hwnd)
    {
        if (hwnd == IntPtr.Zero) return;
        int dark = 1;
        if (DwmSetWindowAttribute(hwnd, 20, ref dark, sizeof(int)) != 0) {
            DwmSetWindowAttribute(hwnd, 19, ref dark, sizeof(int));
        }
        int corner = 2;
        DwmSetWindowAttribute(hwnd, 33, ref corner, sizeof(int));
        int border = 0x00262626;
        DwmSetWindowAttribute(hwnd, 34, ref border, sizeof(int));
        int caption = 0x00050505;
        DwmSetWindowAttribute(hwnd, 35, ref caption, sizeof(int));
        int text = 0x00F5F5F5;
        DwmSetWindowAttribute(hwnd, 36, ref text, sizeof(int));
    }
}

internal enum ModernButtonRole
{
    Primary,
    Secondary,
    Ghost
}

internal sealed class ModernButton : Control, IButtonControl
{
    private readonly ModernButtonRole _role;
    private bool _hovered;
    private bool _pressed;
    private bool _isDefault;
    private DialogResult _dialogResult = DialogResult.None;
    private int _radius;

    public DialogResult DialogResult
    {
        get { return _dialogResult; }
        set { _dialogResult = value; }
    }

    public void NotifyDefault(bool value)
    {
        if (_isDefault != value) {
            _isDefault = value;
            Invalidate();
        }
    }

    public void PerformClick()
    {
        if (CanSelect && Enabled) OnClick(EventArgs.Empty);
    }

    public ModernButton(string text, ModernButtonRole role, float scale)
    {
        Text = text;
        _role = role;
        _radius = (int)Math.Round(7 * scale);
        SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw | ControlStyles.UserPaint | ControlStyles.Selectable, true);
        Cursor = Cursors.Hand;
        Font = new Font("Segoe UI", 9.75f, role == ModernButtonRole.Primary ? FontStyle.Bold : FontStyle.Regular);
        TabStop = true;
    }

    protected override void OnMouseEnter(EventArgs e) { _hovered = true; Invalidate(); base.OnMouseEnter(e); }
    protected override void OnMouseLeave(EventArgs e) { _hovered = false; _pressed = false; Invalidate(); base.OnMouseLeave(e); }
    protected override void OnMouseDown(MouseEventArgs e) { if (e.Button == MouseButtons.Left) { _pressed = true; Invalidate(); } base.OnMouseDown(e); }
    protected override void OnMouseUp(MouseEventArgs e) { _pressed = false; Invalidate(); base.OnMouseUp(e); }
    protected override void OnGotFocus(EventArgs e) { Invalidate(); base.OnGotFocus(e); }
    protected override void OnLostFocus(EventArgs e) { Invalidate(); base.OnLostFocus(e); }
    protected override void OnEnabledChanged(EventArgs e) { Cursor = Enabled ? Cursors.Hand : Cursors.Default; Invalidate(); base.OnEnabledChanged(e); }

    protected override void OnKeyDown(KeyEventArgs e)
    {
        if ((e.KeyCode == Keys.Space || e.KeyCode == Keys.Enter) && Enabled) {
            OnClick(EventArgs.Empty);
            e.Handled = true;
        }
        base.OnKeyDown(e);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        g.TextRenderingHint = TextRenderingHint.ClearTypeGridFit;
        g.Clear(Parent != null ? Parent.BackColor : SetupTheme.Bg);

        var rect = new Rectangle(1, 1, Math.Max(4, Width - 3), Math.Max(4, Height - 3));
        Color fill;
        Color border;
        Color fg;

        if (!Enabled) {
            fill = SetupTheme.Surface;
            border = SetupTheme.BorderSoft;
            fg = SetupTheme.Muted;
        } else if (_role == ModernButtonRole.Primary) {
            fill = _pressed ? SetupTheme.AccentPress : (_hovered ? SetupTheme.AccentHi : SetupTheme.Accent);
            border = _hovered ? Color.FromArgb(255, 255, 255) : SetupTheme.Accent;
            fg = SetupTheme.InkDark;
        } else if (_role == ModernButtonRole.Secondary) {
            fill = _pressed ? SetupTheme.Well : (_hovered ? SetupTheme.SurfaceHi : SetupTheme.Surface);
            border = _hovered ? Color.FromArgb(90, 90, 90) : SetupTheme.Border;
            fg = SetupTheme.Text;
        } else {
            fill = _pressed ? SetupTheme.Surface : (_hovered ? Color.FromArgb(22, 22, 22) : SetupTheme.Bg);
            border = _hovered ? SetupTheme.Border : Color.Transparent;
            fg = _hovered ? SetupTheme.Text : SetupTheme.TextSub;
        }

        using (var path = SetupTheme.RoundedRect(rect, _radius))
        using (var bgBrush = new SolidBrush(fill)) {
            g.FillPath(bgBrush, path);
            if (border != Color.Transparent) {
                Color ring = (Focused && Enabled)
                    ? (_role == ModernButtonRole.Primary ? SetupTheme.AccentLine : SetupTheme.Accent)
                    : border;
                using (var pen = new Pen(ring, 1.2f))
                    g.DrawPath(pen, path);
            }
        }

        TextRenderer.DrawText(g, Text, Font, new Rectangle(0, 0, Width, Height), fg, TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
    }
}

internal sealed class ModernCheckBox : Control
{
    private bool _checked;
    private bool _hovered;
    private readonly float _scale;
    private readonly string _subtext;

    public bool Checked
    {
        get { return _checked; }
        set { if (_checked != value) { _checked = value; Invalidate(); if (CheckedChanged != null) CheckedChanged(this, EventArgs.Empty); } }
    }

    public event EventHandler CheckedChanged;

    public ModernCheckBox(string title, string subtext, bool initial, float scale)
    {
        Text = title;
        _subtext = subtext;
        _checked = initial;
        _scale = scale;
        SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw | ControlStyles.UserPaint | ControlStyles.Selectable, true);
        Cursor = Cursors.Hand;
        Font = new Font("Segoe UI", 9.5f, FontStyle.Regular);
        TabStop = true;
    }

    protected override void OnMouseEnter(EventArgs e) { _hovered = true; Invalidate(); base.OnMouseEnter(e); }
    protected override void OnMouseLeave(EventArgs e) { _hovered = false; Invalidate(); base.OnMouseLeave(e); }
    protected override void OnGotFocus(EventArgs e) { Invalidate(); base.OnGotFocus(e); }
    protected override void OnLostFocus(EventArgs e) { Invalidate(); base.OnLostFocus(e); }
    protected override void OnClick(EventArgs e) { Focus(); Checked = !Checked; base.OnClick(e); }

    protected override void OnKeyDown(KeyEventArgs e)
    {
        if (e.KeyCode == Keys.Space || e.KeyCode == Keys.Enter) {
            Checked = !Checked;
            e.Handled = true;
        }
        base.OnKeyDown(e);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        g.TextRenderingHint = TextRenderingHint.ClearTypeGridFit;
        g.Clear(Parent != null ? Parent.BackColor : SetupTheme.Surface);

        if (_hovered || Focused) {
            var bgRect = new Rectangle(0, 0, Width - 1, Height - 1);
            using (var bgPath = SetupTheme.RoundedRect(bgRect, (int)Math.Round(6 * _scale)))
            using (var hoverBrush = new SolidBrush(Color.FromArgb(24, 24, 24))) {
                g.FillPath(hoverBrush, bgPath);
            }
        }

        int boxSize = (int)Math.Round(18 * _scale);
        int boxX = (int)Math.Round(8 * _scale);
        int boxY = string.IsNullOrEmpty(_subtext) ? (Height - boxSize) / 2 : (int)Math.Round(8 * _scale);
        var boxRect = new Rectangle(boxX, boxY, boxSize, boxSize);

        using (var path = SetupTheme.RoundedRect(boxRect, (int)Math.Round(5 * _scale)))
        using (var fill = new SolidBrush(_checked ? SetupTheme.Accent : SetupTheme.Well))
        using (var pen = new Pen(_checked ? SetupTheme.Accent : (Focused ? SetupTheme.Accent : (_hovered ? SetupTheme.TextSub : SetupTheme.Border)), 1.3f)) {
            g.FillPath(fill, path);
            g.DrawPath(pen, path);
        }

        if (_checked) {
            using (var checkPen = new Pen(SetupTheme.InkDark, Math.Max(1.8f, 2.0f * _scale))) {
                checkPen.StartCap = LineCap.Round;
                checkPen.EndCap = LineCap.Round;
                checkPen.LineJoin = LineJoin.Round;
                var p1 = new PointF(boxRect.Left + boxSize * 0.24f, boxRect.Top + boxSize * 0.54f);
                var p2 = new PointF(boxRect.Left + boxSize * 0.44f, boxRect.Top + boxSize * 0.74f);
                var p3 = new PointF(boxRect.Left + boxSize * 0.78f, boxRect.Top + boxSize * 0.30f);
                g.DrawLines(checkPen, new[] { p1, p2, p3 });
            }
        }

        int textLeft = boxRect.Right + (int)Math.Round(10 * _scale);
        int textWidth = Math.Max(40, Width - textLeft - (int)Math.Round(8 * _scale));
        if (string.IsNullOrEmpty(_subtext)) {
            TextRenderer.DrawText(g, Text, Font, new Rectangle(textLeft, 0, textWidth, Height), SetupTheme.Text, TextFormatFlags.Left | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
        } else {
            int titleH = (int)Math.Round(20 * _scale);
            TextRenderer.DrawText(g, Text, Font, new Rectangle(textLeft, (int)Math.Round(5 * _scale), textWidth, titleH), SetupTheme.Text, TextFormatFlags.Left | TextFormatFlags.Top | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
            using (var subFont = new Font("Segoe UI", 8.25f, FontStyle.Regular)) {
                TextRenderer.DrawText(g, _subtext, subFont, new Rectangle(textLeft, (int)Math.Round(24 * _scale), textWidth, Height - (int)Math.Round(26 * _scale)), SetupTheme.Muted, TextFormatFlags.Left | TextFormatFlags.Top | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
            }
        }
    }
}

internal sealed class ModernProgressBar : Control
{
    private double _fraction;
    private readonly float _scale;

    public double Fraction
    {
        get { return _fraction; }
        set
        {
            double clamped = Math.Max(0.0, Math.Min(1.0, value));
            if (Math.Abs(_fraction - clamped) > 0.002) {
                _fraction = clamped;
                Invalidate();
            }
        }
    }

    public ModernProgressBar(float scale)
    {
        _scale = scale;
        SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw | ControlStyles.UserPaint, true);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        g.Clear(Parent != null ? Parent.BackColor : SetupTheme.Surface);

        var track = new Rectangle(0, 0, Math.Max(8, Width - 1), Math.Max(6, Height - 1));
        int rad = Math.Max(4, track.Height / 2);

        using (var path = SetupTheme.RoundedRect(track, rad))
        using (var trackBrush = new SolidBrush(SetupTheme.Well))
        using (var borderPen = new Pen(SetupTheme.Border, 1f)) {
            g.FillPath(trackBrush, path);
            g.DrawPath(borderPen, path);
        }

        int fillW = (int)Math.Round(track.Width * _fraction);
        if (fillW > 2) {
            fillW = Math.Max(track.Height, Math.Min(track.Width, fillW));
            var fillRect = new Rectangle(track.X + 1, track.Y + 1, Math.Max(2, fillW - 2), Math.Max(2, track.Height - 2));
            using (var fillPath = SetupTheme.RoundedRect(fillRect, Math.Max(3, rad - 1)))
            using (var grad = new LinearGradientBrush(fillRect, SetupTheme.Accent, SetupTheme.AccentPress, LinearGradientMode.Vertical)) {
                g.FillPath(grad, fillPath);
            }
        }
    }
}

internal sealed class RoundedCard : Panel
{
    private readonly float _scale;
    private readonly Color _fill;
    private readonly Color _border;

    public RoundedCard(Color fill, Color border, float scale)
    {
        _fill = fill;
        _border = border;
        _scale = scale;
        BackColor = fill;
        SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw | ControlStyles.UserPaint, true);
    }

    protected override void OnPaintBackground(PaintEventArgs e)
    {
        e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
        e.Graphics.Clear(Parent != null ? Parent.BackColor : SetupTheme.Bg);
        var rect = new Rectangle(0, 0, Math.Max(4, Width - 1), Math.Max(4, Height - 1));
        using (var path = SetupTheme.RoundedRect(rect, (int)Math.Round(10 * _scale)))
        using (var brush = new SolidBrush(_fill)) {
            e.Graphics.FillPath(brush, path);
            SetupTheme.DrawSunlitBorder(e.Graphics, path, rect, 1f);
        }
    }
}

internal sealed class FeatureCard : Panel
{
    private readonly string _title;
    private readonly string _desc;
    private readonly float _scale;

    public FeatureCard(string title, string desc, float scale)
    {
        _title = title;
        _desc = desc;
        _scale = scale;
        BackColor = SetupTheme.Surface;
        SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw | ControlStyles.UserPaint, true);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        g.TextRenderingHint = TextRenderingHint.ClearTypeGridFit;
        g.Clear(Parent != null ? Parent.BackColor : SetupTheme.Bg);

        var rect = new Rectangle(0, 0, Width - 1, Height - 1);
        using (var path = SetupTheme.RoundedRect(rect, (int)Math.Round(9 * _scale)))
        using (var fill = new SolidBrush(SetupTheme.Surface)) {
            g.FillPath(fill, path);
            SetupTheme.DrawSunlitBorder(g, path, rect, 1f);
        }

        int barW = Math.Max(3, (int)Math.Round(3 * _scale));
        int barPad = (int)Math.Round(12 * _scale);
        var accentBar = new Rectangle((int)Math.Round(12 * _scale), barPad, barW, Height - barPad * 2);
        using (var barPath = SetupTheme.RoundedRect(accentBar, 2))
        using (var accentBrush = new SolidBrush(Color.FromArgb(236, 236, 236))) {
            g.FillPath(accentBrush, barPath);
        }

        int left = accentBar.Right + (int)Math.Round(12 * _scale);
        int textW = Math.Max(60, Width - left - (int)Math.Round(14 * _scale));
        using (var titleFont = new Font("Segoe UI", 9.75f, FontStyle.Bold))
        using (var descFont = new Font("Segoe UI", 8.75f, FontStyle.Regular)) {
            TextRenderer.DrawText(g, _title, titleFont, new Rectangle(left, (int)Math.Round(10 * _scale), textW, (int)Math.Round(22 * _scale)), SetupTheme.Text, TextFormatFlags.Left | TextFormatFlags.Top | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
            TextRenderer.DrawText(g, _desc, descFont, new Rectangle(left, (int)Math.Round(31 * _scale), textW, Height - (int)Math.Round(36 * _scale)), SetupTheme.TextSub, TextFormatFlags.Left | TextFormatFlags.Top | TextFormatFlags.WordBreak | TextFormatFlags.NoPrefix);
        }
    }
}

internal sealed class PathInputBox : Panel
{
    public readonly TextBox Inner = new TextBox();
    private readonly float _scale;
    private bool _focused;
    private bool _invalid;

    public bool Invalid
    {
        get { return _invalid; }
        set { if (_invalid != value) { _invalid = value; Invalidate(); } }
    }

    public PathInputBox(float scale)
    {
        _scale = scale;
        BackColor = SetupTheme.Well;
        SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw | ControlStyles.UserPaint, true);
        Inner.BorderStyle = BorderStyle.None;
        Inner.BackColor = SetupTheme.Well;
        Inner.ForeColor = SetupTheme.Text;
        Inner.Font = new Font("Segoe UI", 9.5f, FontStyle.Regular);
        Inner.GotFocus += delegate { _focused = true; Invalidate(); };
        Inner.LostFocus += delegate { _focused = false; Invalidate(); };
        Controls.Add(Inner);
    }

    protected override void OnResize(EventArgs e)
    {
        base.OnResize(e);
        int padX = (int)Math.Round(11 * _scale);
        int top = Math.Max(2, (Height - Inner.PreferredHeight) / 2);
        Inner.SetBounds(padX, top, Math.Max(40, Width - padX * 2), Inner.PreferredHeight);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        g.Clear(Parent != null ? Parent.BackColor : SetupTheme.Surface);
        var rect = new Rectangle(0, 0, Math.Max(4, Width - 1), Math.Max(4, Height - 1));
        Color b = _invalid ? SetupTheme.ErrorLine : (_focused ? SetupTheme.AccentHi : SetupTheme.Border);
        using (var path = SetupTheme.RoundedRect(rect, (int)Math.Round(7 * _scale)))
        using (var brush = new SolidBrush(SetupTheme.Well))
        using (var pen = new Pen(b, _focused ? 1.4f : 1f)) {
            g.FillPath(brush, path);
            g.DrawPath(pen, path);
        }
    }
}

internal sealed class SidebarRail : Panel
{
    private readonly float _scale;
    private readonly Image _appBitmap;
    private readonly string _version;
    private int _step;

    public int Step
    {
        get { return _step; }
        set { if (_step != value) { _step = value; Invalidate(); } }
    }

    public SidebarRail(Icon appIcon, string version, float scale)
    {
        _scale = scale;
        _version = version;
        if (appIcon != null) {
            try { _appBitmap = appIcon.ToBitmap(); } catch { _appBitmap = null; }
        }
        BackColor = SetupTheme.SidebarBg;
        SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw | ControlStyles.UserPaint, true);
    }

    private int S(int px) { return (int)Math.Round(px * _scale); }

    protected override void Dispose(bool disposing)
    {
        if (disposing && _appBitmap != null) _appBitmap.Dispose();
        base.Dispose(disposing);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        g.InterpolationMode = InterpolationMode.HighQualityBicubic;
        g.TextRenderingHint = TextRenderingHint.ClearTypeGridFit;
        g.Clear(SetupTheme.SidebarBg);

        // Subtle top-left directional white sunlight radiance
        using (var glowPath = new GraphicsPath()) {
            glowPath.AddEllipse(-S(70), -S(70), S(300), S(280));
            using (var pgb = new PathGradientBrush(glowPath)) {
                pgb.CenterColor = Color.FromArgb(30, 255, 255, 255);
                pgb.SurroundColors = new[] { Color.FromArgb(0, 8, 8, 8) };
                g.FillPath(pgb, glowPath);
            }
        }

        // Right vertical separator hairline
        using (var sep = new Pen(SetupTheme.BorderSoft, 1f)) {
            g.DrawLine(sep, Width - 1, 0, Width - 1, Height);
        }

        // Brand badge
        int pad = S(24);
        int iconBox = S(42);
        var badgeRect = new Rectangle(pad, S(28), iconBox, iconBox);
        if (_appBitmap != null) {
            g.DrawImage(_appBitmap, badgeRect);
        } else {
            using (var bp = SetupTheme.RoundedRect(badgeRect, S(10)))
            using (var bb = new SolidBrush(SetupTheme.Surface)) {
                g.FillPath(bb, bp);
                SetupTheme.DrawSunlitBorder(g, bp, badgeRect, 1f);
            }
        }

        using (var brandFont = new Font("Segoe UI", 10.5f, FontStyle.Bold))
        using (var verFont = new Font("Segoe UI", 8f, FontStyle.Bold)) {
            int textX = badgeRect.Right + S(12);
            TextRenderer.DrawText(g, "LITE WALLPAPER", brandFont, new Rectangle(textX, badgeRect.Top + S(2), Width - textX - S(12), S(20)), SetupTheme.Text, TextFormatFlags.Left | TextFormatFlags.Top);
            string verText = "v" + _version;
            var sz = TextRenderer.MeasureText(g, verText, verFont, new Size(S(90), S(20)), TextFormatFlags.NoPadding);
            var pill = new Rectangle(textX, badgeRect.Top + S(24), sz.Width + S(14), S(18));
            using (var pp = SetupTheme.RoundedRect(pill, S(9)))
            using (var pb = new SolidBrush(SetupTheme.AccentSoft))
            using (var pl = new Pen(SetupTheme.AccentLine, 1f)) {
                g.FillPath(pb, pp);
                g.DrawPath(pl, pp);
            }
            TextRenderer.DrawText(g, verText, verFont, pill, Color.FromArgb(228, 228, 228), TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPadding);
        }

        // Step list
        string[] steps = { "Welcome", "Location & Options", "Installing", "Complete" };
        int startY = S(120);
        int rowGap = S(52);
        int dotSize = S(24);
        int dotX = pad + S(2);

        for (int i = 0; i < steps.Length; i++) {
            int y = startY + i * rowGap;
            bool done = i < _step;
            bool active = i == _step;

            if (i < steps.Length - 1) {
                using (var linePen = new Pen(done ? SetupTheme.Accent : SetupTheme.Border, 1.5f)) {
                    int cx = dotX + dotSize / 2;
                    g.DrawLine(linePen, cx, y + dotSize + S(3), cx, y + rowGap - S(3));
                }
            }

            if (active) {
                var rowCard = new Rectangle(pad - S(8), y - S(8), Width - (pad - S(8)) * 2, dotSize + S(16));
                using (var rc = SetupTheme.RoundedRect(rowCard, S(8)))
                using (var rb = new SolidBrush(SetupTheme.AccentSoft)) {
                    g.FillPath(rb, rc);
                    SetupTheme.DrawSunlitBorder(g, rc, rowCard, 1f);
                }
            }

            var dotRect = new Rectangle(dotX, y, dotSize, dotSize);
            Color dotFill = (done || active) ? SetupTheme.Accent : SetupTheme.Well;
            Color dotBorder = (done || active) ? SetupTheme.Accent : SetupTheme.Border;
            using (var db = new SolidBrush(dotFill))
            using (var dp = new Pen(dotBorder, 1.3f)) {
                g.FillEllipse(db, dotRect);
                g.DrawEllipse(dp, dotRect);
            }

            if (done) {
                using (var chkPen = new Pen(SetupTheme.InkDark, Math.Max(1.8f, 1.8f * _scale))) {
                    chkPen.StartCap = LineCap.Round;
                    chkPen.EndCap = LineCap.Round;
                    chkPen.LineJoin = LineJoin.Round;
                    g.DrawLines(chkPen, new[] {
                        new PointF(dotRect.Left + dotSize * 0.27f, dotRect.Top + dotSize * 0.53f),
                        new PointF(dotRect.Left + dotSize * 0.44f, dotRect.Top + dotSize * 0.70f),
                        new PointF(dotRect.Left + dotSize * 0.75f, dotRect.Top + dotSize * 0.33f)
                    });
                }
            } else {
                using (var numFont = new Font("Segoe UI", 8.5f, FontStyle.Bold)) {
                    TextRenderer.DrawText(g, (i + 1).ToString(), numFont, dotRect, active ? SetupTheme.InkDark : SetupTheme.Muted, TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPadding);
                }
            }

            using (var stepFont = new Font("Segoe UI", 9.5f, active ? FontStyle.Bold : FontStyle.Regular)) {
                Color labelColor = active ? SetupTheme.Text : (done ? SetupTheme.TextSub : SetupTheme.Muted);
                TextRenderer.DrawText(g, steps[i], stepFont, new Rectangle(dotRect.Right + S(12), y, Width - dotRect.Right - S(20), dotSize), labelColor, TextFormatFlags.Left | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
            }
        }

        // Bottom info
        using (var footFont = new Font("Segoe UI", 8.25f, FontStyle.Regular)) {
            TextRenderer.DrawText(g, "Windows x64  ·  Static CRT\nDirect3D 11 · Media Foundation", footFont, new Rectangle(pad, Height - S(58), Width - pad * 2, S(42)), SetupTheme.Muted, TextFormatFlags.Left | TextFormatFlags.Bottom);
        }
    }
}

internal static class VistaFolderPicker
{
    [ComImport, Guid("DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7")]
    private class FileOpenDialogRCW { }

    [ComImport, Guid("42f85136-db7e-439c-85f1-e4075d135fc8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IFileOpenDialog
    {
        [PreserveSig] int Show(IntPtr parent);
        void SetFileTypes(uint cFileTypes, IntPtr rgFilterSpec);
        void SetFileTypeIndex(uint iFileType);
        void GetFileTypeIndex(out uint piFileType);
        void Advise(IntPtr pfde, out uint pdwCookie);
        void Unadvise(uint dwCookie);
        void SetOptions(uint fos);
        void GetOptions(out uint pfos);
        void SetDefaultFolder(IShellItem psi);
        void SetFolder(IShellItem psi);
        void GetFolder(out IShellItem ppsi);
        void GetCurrentSelection(out IShellItem ppsi);
        void SetFileName([MarshalAs(UnmanagedType.LPWStr)] string pszName);
        void GetFileName([MarshalAs(UnmanagedType.LPWStr)] out string pszName);
        void SetTitle([MarshalAs(UnmanagedType.LPWStr)] string pszTitle);
        void SetOkButtonLabel([MarshalAs(UnmanagedType.LPWStr)] string pszText);
        void SetFileNameLabel([MarshalAs(UnmanagedType.LPWStr)] string pszLabel);
        void GetResult(out IShellItem ppsi);
        void AddPlace(IShellItem psi, int alignment);
        void SetDefaultExtension([MarshalAs(UnmanagedType.LPWStr)] string pszDefaultExtension);
        void Close(int hr);
        void SetClientGuid(ref Guid guid);
        void ClearClientData();
        void SetFilter(IntPtr pFilter);
        void GetResults(out IntPtr ppenum);
        void GetSelectedItems(out IntPtr ppsai);
    }

    [ComImport, Guid("43826d1e-e718-42ee-bc55-a1e261c37bfe"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IShellItem
    {
        void BindToHandler(IntPtr pbc, ref Guid bhid, ref Guid riid, out IntPtr ppv);
        void GetParent(out IShellItem ppsi);
        void GetDisplayName(uint sigdnName, [MarshalAs(UnmanagedType.LPWStr)] out string ppszName);
        void GetAttributes(uint sfgaoMask, out uint psfgaoAttribs);
        void Compare(IShellItem psi, uint hint, out int piOrder);
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = true)]
    private static extern int SHCreateItemFromParsingName(string pszPath, IntPtr pbc, ref Guid riid, out IShellItem ppv);

    public static string PickFolder(IntPtr owner, string initialPath, string title)
    {
        try {
            var dialog = (IFileOpenDialog)new FileOpenDialogRCW();
            try {
                uint opts;
                dialog.GetOptions(out opts);
                opts |= 0x00000020 | 0x00000040 | 0x00000800 | 0x00001000;
                dialog.SetOptions(opts);
                dialog.SetTitle(title);
                dialog.SetOkButtonLabel("Select Folder");

                string seed = initialPath;
                while (!string.IsNullOrEmpty(seed) && !Directory.Exists(seed)) {
                    seed = Path.GetDirectoryName(seed);
                }
                if (!string.IsNullOrEmpty(seed)) {
                    IShellItem item;
                    Guid iid = typeof(IShellItem).GUID;
                    if (SHCreateItemFromParsingName(seed, IntPtr.Zero, ref iid, out item) == 0 && item != null) {
                        dialog.SetFolder(item);
                        Marshal.ReleaseComObject(item);
                    }
                }
                int hr = dialog.Show(owner);
                if (hr == 0) {
                    IShellItem res;
                    dialog.GetResult(out res);
                    if (res != null) {
                        string path;
                        res.GetDisplayName(0x80058000, out path);
                        Marshal.ReleaseComObject(res);
                        return path;
                    }
                }
                return null;
            } finally {
                Marshal.ReleaseComObject(dialog);
            }
        } catch {
            using (var fbd = new FolderBrowserDialog()) {
                fbd.Description = title;
                fbd.ShowNewFolderButton = true;
                if (Directory.Exists(initialPath)) fbd.SelectedPath = initialPath;
                return fbd.ShowDialog() == DialogResult.OK ? fbd.SelectedPath : null;
            }
        }
    }
}

internal sealed class SetupWizard : Form
{
    const string PayloadHash = "@PACKAGE_SHA256@";
    const string Commit = "@PACKAGE_COMMIT@";
    const string Version = "@PACKAGE_VERSION@";
    const string PayloadRoot = "@PAYLOAD_ROOT@";

    private readonly float _scale;
    private int S(int px) { return (int)Math.Round(px * _scale); }

    private readonly SidebarRail _sidebar;
    private readonly Panel _contentHost = new Panel();
    private readonly Panel _footerBar = new Panel();
    private readonly Label _footerMeta = MakeLabel();
    private readonly ModernButton _backBtn;
    private readonly ModernButton _nextBtn;
    private readonly ModernButton _cancelBtn;

    // Pages
    private readonly Panel[] _pages = new Panel[4];

    // Page 0
    private readonly Panel _welcomeBadge = new Panel();

    static Label MakeLabel()
    {
        var l = new Label();
        l.UseMnemonic = false;
        return l;
    }

    // Page 1
    private PathInputBox _pathBox;
    private Label _spaceInfoLabel;
    private Panel _pathErrorBanner;
    private Label _pathErrorLabel;
    private ModernCheckBox _chkStartMenu;
    private ModernCheckBox _chkDesktop;
    private ModernCheckBox _chkStartup;

    // Page 2
    private Label _progressStageLabel;
    private Label _progressPctLabel;
    private Label _progressDestLabel;
    private ModernProgressBar _progressBar;
    private readonly Timer _progressAnimTimer = new Timer();
    private double _targetProgress;

    // Page 3
    private Label _donePathValue;
    private ModernCheckBox _chkLaunch;
    private ModernButton _openFolderBtn;

    private int _page;
    private bool _working;
    private readonly long _requiredBytes;
    private readonly string _priorInstallPath;
    private string _selectedDestination;

    static string DefaultDestination
    {
        get { return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Programs", "LiteWallpaper"); }
    }

    [STAThread]
    static int Main(string[] args)
    {
        try {
            if (args.Length == 1 && args[0] == "--verify-payload") {
                string rootName = VerifyPayloadInMemory();
                Console.WriteLine("Verified embedded ZIP, payload root '" + PayloadRoot + "' (" + rootName + "), all manifest files and runtime commit " + Commit + " for version " + Version + ".");
                return 0;
            }
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            using (var wizard = new SetupWizard()) {
                if (args.Length == 2 && args[0] == "--layout-smoke") {
                    Directory.CreateDirectory(args[1]);
                    wizard.Show();
                    foreach (int step in new[] { 0, 1, 2, 3 }) {
                        if (step == 2) {
                            wizard._progressBar.Fraction = 0.64;
                            wizard._progressPctLabel.Text = "64%";
                            wizard._progressStageLabel.Text = "3/4 · Installing binaries & shortcuts...";
                            wizard._progressDestLabel.Text = "Target: " + wizard._selectedDestination;
                        }
                        wizard.SetPage(step);
                        Application.DoEvents();
                        using (var bitmap = new Bitmap(wizard.Width, wizard.Height)) {
                            wizard.DrawToBitmap(bitmap, new Rectangle(Point.Empty, bitmap.Size));
                            bitmap.Save(Path.Combine(args[1], "setup-step-" + step + ".png"));
                        }
                    }
                    wizard.Close();
                    return 0;
                }
                Application.Run(wizard);
            }
            return 0;
        } catch (Exception error) {
            if (args.Length > 0) Console.Error.WriteLine(error.ToString());
            else MessageBox.Show(error.Message, "Lite Wallpaper Setup", MessageBoxButtons.OK, MessageBoxIcon.Error);
            return 1;
        }
    }

    SetupWizard()
    {
        using (var g = CreateGraphics()) {
            _scale = Math.Max(1.0f, g.DpiX / 96.0f);
        }

        _priorInstallPath = ReadRegisteredInstallPath();
        _selectedDestination = !string.IsNullOrEmpty(_priorInstallPath) ? _priorInstallPath : DefaultDestination;
        _requiredBytes = MeasureRequiredBytes();

        Text = "Lite Wallpaper Setup";
        AutoScaleMode = AutoScaleMode.None;
        FormBorderStyle = FormBorderStyle.FixedSingle;
        MaximizeBox = false;
        MinimizeBox = true;
        StartPosition = FormStartPosition.CenterScreen;
        BackColor = SetupTheme.Bg;
        ForeColor = SetupTheme.Text;
        Font = new Font("Segoe UI", 9.5f);
        ClientSize = new Size(S(780), S(520));
        Icon bigIcon = SetupTheme.LoadEmbeddedIcon(0);
        Icon smallIcon = SetupTheme.LoadEmbeddedIcon(-1);
        if (bigIcon != null) Icon = bigIcon;

        HandleCreated += delegate {
            SetupTheme.ApplyDarkChrome(Handle);
            SetupTheme.ApplyWindowIcons(Handle, bigIcon, smallIcon);
        };
        Disposed += delegate {
            if (bigIcon != null) {
                if (ReferenceEquals(Icon, bigIcon)) Icon = null;
                bigIcon.Dispose();
            }
            if (smallIcon != null) smallIcon.Dispose();
        };

        int sideW = S(232);
        int footH = S(68);
        int mainW = ClientSize.Width - sideW;
        int mainH = ClientSize.Height - footH;

        using (var sideIcon = SetupTheme.LoadEmbeddedIcon(64)) {
            _sidebar = new SidebarRail(sideIcon, Version, _scale);
        }
        _sidebar.SetBounds(0, 0, sideW, ClientSize.Height);
        Controls.Add(_sidebar);

        _contentHost.BackColor = SetupTheme.Bg;
        _contentHost.SetBounds(sideW, 0, mainW, mainH);
        Controls.Add(_contentHost);

        _footerBar.BackColor = SetupTheme.Bg;
        _footerBar.SetBounds(sideW, mainH, mainW, footH);
        _footerBar.Paint += delegate(object s, PaintEventArgs pe) {
            using (var pen = new Pen(SetupTheme.BorderSoft, 1f)) {
                pe.Graphics.DrawLine(pen, S(24), 0, _footerBar.Width - S(24), 0);
            }
        };
        Controls.Add(_footerBar);

        _backBtn = new ModernButton("Back", ModernButtonRole.Secondary, _scale);
        _nextBtn = new ModernButton("Get Started", ModernButtonRole.Primary, _scale);
        _cancelBtn = new ModernButton("Cancel", ModernButtonRole.Ghost, _scale);
        _openFolderBtn = new ModernButton("Open Folder", ModernButtonRole.Secondary, _scale);

        int btnH = S(36);
        int btnY = (footH - btnH) / 2;
        int rightMargin = S(28);
        _nextBtn.SetBounds(mainW - rightMargin - S(132), btnY, S(132), btnH);
        _backBtn.SetBounds(_nextBtn.Left - S(96) - S(10), btnY, S(96), btnH);
        _cancelBtn.SetBounds(_backBtn.Left - S(86) - S(10), btnY, S(86), btnH);
        _openFolderBtn.SetBounds(_nextBtn.Left - S(118) - S(10), btnY, S(118), btnH);
        _openFolderBtn.Visible = false;

        _footerMeta.ForeColor = SetupTheme.Muted;
        _footerMeta.Font = new Font("Segoe UI", 8.25f);
        _footerMeta.SetBounds(S(28), btnY, S(180), btnH);
        _footerMeta.TextAlign = ContentAlignment.MiddleLeft;
        string shortCommit = Commit.Length >= 8 ? Commit.Substring(0, 8) : Commit;
        _footerMeta.Text = "Unsigned · " + shortCommit;

        _footerBar.Controls.AddRange(new Control[] { _footerMeta, _cancelBtn, _openFolderBtn, _backBtn, _nextBtn });

        BuildPage0(mainW, mainH);
        BuildPage1(mainW, mainH);
        BuildPage2(mainW, mainH);
        BuildPage3(mainW, mainH);

        _backBtn.Click += delegate { if (!_working && _page == 1) SetPage(0); };
        _cancelBtn.Click += delegate { if (!_working) Close(); };
        _openFolderBtn.Click += delegate {
            try {
                if (Directory.Exists(_selectedDestination))
                    Process.Start(new ProcessStartInfo("explorer.exe", "\"" + _selectedDestination + "\"") { UseShellExecute = true });
            } catch { }
        };
        _nextBtn.Click += async delegate {
            if (_page == 0) {
                SetPage(1);
            } else if (_page == 1) {
                if (ValidateDestination()) await RunInstall();
            } else if (_page == 3) {
                if (_chkLaunch.Checked) {
                    try {
                        string exe = Path.Combine(_selectedDestination, "LiteWallpaper.exe");
                        Process.Start(new ProcessStartInfo(exe) { UseShellExecute = true, WorkingDirectory = _selectedDestination });
                    } catch (Exception error) {
                        MessageBox.Show(this, "Installed successfully, but could not open Lite Wallpaper automatically.\n\n" + error.Message, "Lite Wallpaper Setup", MessageBoxButtons.OK, MessageBoxIcon.Warning);
                    }
                }
                Close();
            }
        };

        _progressAnimTimer.Interval = 40;
        _progressAnimTimer.Tick += delegate {
            if (_progressBar.Fraction < _targetProgress) {
                double step = Math.Max(0.004, (_targetProgress - _progressBar.Fraction) * 0.14);
                _progressBar.Fraction = Math.Min(_targetProgress, _progressBar.Fraction + step);
                _progressPctLabel.Text = ((int)Math.Round(_progressBar.Fraction * 100)).ToString() + "%";
            }
        };

        FormClosing += delegate(object sender, FormClosingEventArgs e) { if (_working) e.Cancel = true; };
        SetPage(0);
    }

    private Panel CreatePagePanel(int w, int h)
    {
        var p = new Panel();
        p.BackColor = SetupTheme.Bg;
        p.SetBounds(0, 0, w, h);
        p.Visible = false;
        _contentHost.Controls.Add(p);
        return p;
    }

    private void BuildPage0(int w, int h)
    {
        var p = CreatePagePanel(w, h);
        _pages[0] = p;
        int pad = S(30);
        int innerW = w - pad * 2;

        bool isUpgrade = !string.IsNullOrEmpty(_priorInstallPath);
        Color badgeFill = isUpgrade ? SetupTheme.AccentSoft : SetupTheme.Surface;
        Color badgeBorder = isUpgrade ? SetupTheme.AccentLine : SetupTheme.Border;
        Color badgeFg = isUpgrade ? Color.FromArgb(245, 245, 245) : SetupTheme.TextSub;
        string badgeText = isUpgrade
            ? "UPGRADE READY  ·  Updating " + _priorInstallPath
            : "PER-USER INSTALL  ·  No administrator rights required";

        _welcomeBadge.BackColor = SetupTheme.Bg;
        _welcomeBadge.Font = new Font("Segoe UI", 8.5f, FontStyle.Bold);
        _welcomeBadge.SetBounds(pad, S(28), innerW, S(28));
        _welcomeBadge.Paint += delegate(object s, PaintEventArgs pe) {
            var g = pe.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.TextRenderingHint = TextRenderingHint.ClearTypeGridFit;
            g.Clear(SetupTheme.Bg);
            var rect = new Rectangle(0, 0, Math.Max(4, _welcomeBadge.Width - 1), Math.Max(4, _welcomeBadge.Height - 1));
            using (var path = SetupTheme.RoundedRect(rect, S(6)))
            using (var fill = new SolidBrush(badgeFill))
            using (var pen = new Pen(badgeBorder, 1f)) {
                g.FillPath(fill, path);
                g.DrawPath(pen, path);
            }
            int inset = S(12);
            var textRect = new Rectangle(inset, 0, Math.Max(20, _welcomeBadge.Width - inset * 2), _welcomeBadge.Height);
            TextRenderer.DrawText(g, badgeText, _welcomeBadge.Font, textRect, badgeFg, TextFormatFlags.Left | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
        };

        var title = MakeLabel();
        title.Font = new Font("Segoe UI", 19.5f, FontStyle.Bold);
        title.ForeColor = SetupTheme.Text;
        title.Text = "Install Lite Wallpaper";
        title.SetBounds(pad - S(2), S(68), innerW, S(38));

        var sub = MakeLabel();
        sub.Font = new Font("Segoe UI", 10f, FontStyle.Regular);
        sub.ForeColor = SetupTheme.TextSub;
        sub.Text = "Native hardware live wallpapers for Windows 10 & 11 powered by Rust, Direct3D 11, and Media Foundation.";
        sub.SetBounds(pad, S(108), innerW, S(48));

        var card1 = new FeatureCard("Hardware NV12, GIF & 8K Image Engine", "Smooth GPU presentation with instant occlusion pause, zero leaks, and per-display frame caps.", _scale);
        var card2 = new FeatureCard("Customizable Folder & Minimal Footprint", "Install to any folder on any drive with self-contained static-CRT binaries and zero runtime dependencies.", _scale);
        var card3 = new FeatureCard("Safe Upgrades & Non-Destructive Removal", "Preserves your library, playlists, and settings in AppData while cleanly replacing executables.", _scale);

        int cardH = S(68);
        card1.SetBounds(pad, S(168), innerW, cardH);
        card2.SetBounds(pad, S(168) + cardH + S(12), innerW, cardH);
        card3.SetBounds(pad, S(168) + (cardH + S(12)) * 2, innerW, cardH);

        p.Controls.AddRange(new Control[] { _welcomeBadge, title, sub, card1, card2, card3 });
    }

    private void BuildPage1(int w, int h)
    {
        var p = CreatePagePanel(w, h);
        _pages[1] = p;
        int pad = S(30);
        int innerW = w - pad * 2;

        var title = MakeLabel();
        title.Font = new Font("Segoe UI", 17f, FontStyle.Bold);
        title.ForeColor = SetupTheme.Text;
        title.Text = "Location & Install Options";
        title.SetBounds(pad - S(2), S(26), innerW, S(34));

        var sub = MakeLabel();
        sub.Font = new Font("Segoe UI", 9.5f);
        sub.ForeColor = SetupTheme.TextSub;
        sub.Text = "Choose where to install Lite Wallpaper and customize shortcuts and logon behavior.";
        sub.SetBounds(pad, S(64), innerW, S(24));

        // Destination card
        var destCard = new RoundedCard(SetupTheme.Surface, SetupTheme.BorderSoft, _scale);
        destCard.SetBounds(pad, S(100), innerW, S(134));

        var destHeader = MakeLabel();
        destHeader.Font = new Font("Segoe UI", 8.25f, FontStyle.Bold);
        destHeader.ForeColor = SetupTheme.Muted;
        destHeader.Text = "DESTINATION FOLDER";
        destHeader.SetBounds(S(16), S(14), S(220), S(18));

        var resetLink = MakeLabel();
        resetLink.Font = new Font("Segoe UI", 8.5f, FontStyle.Regular);
        resetLink.ForeColor = Color.FromArgb(220, 220, 220);
        resetLink.Text = "Reset to Default";
        resetLink.Cursor = Cursors.Hand;
        resetLink.TextAlign = ContentAlignment.MiddleRight;
        resetLink.SetBounds(innerW - S(136), S(12), S(120), S(20));
        resetLink.Click += delegate { _pathBox.Inner.Text = DefaultDestination; };

        var browseBtn = new ModernButton("Browse...", ModernButtonRole.Secondary, _scale);
        int browseW = S(96);
        int inputH = S(36);
        browseBtn.SetBounds(innerW - S(16) - browseW, S(40), browseW, inputH);

        _pathBox = new PathInputBox(_scale);
        _pathBox.SetBounds(S(16), S(40), innerW - S(16) * 2 - browseW - S(10), inputH);
        _pathBox.Inner.Text = _selectedDestination;
        _pathBox.Inner.TextChanged += delegate { ValidateDestination(); };

        browseBtn.Click += delegate {
            string picked = VistaFolderPicker.PickFolder(Handle, _pathBox.Inner.Text, "Select Lite Wallpaper installation folder");
            if (!string.IsNullOrEmpty(picked)) {
                string trimmed = picked.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
                if (trimmed.Length == 2 && char.IsLetter(trimmed[0]) && trimmed[1] == ':') {
                    _pathBox.Inner.Text = trimmed + Path.DirectorySeparatorChar + "LiteWallpaper";
                    return;
                }
                string leaf = Path.GetFileName(trimmed);
                bool hasOtherContent = false;
                try {
                    if (Directory.Exists(trimmed) && !string.Equals(leaf, "LiteWallpaper", StringComparison.OrdinalIgnoreCase)) {
                        hasOtherContent = Directory.GetFileSystemEntries(trimmed).Length > 0;
                    }
                } catch { }
                _pathBox.Inner.Text = hasOtherContent ? Path.Combine(trimmed, "LiteWallpaper") : trimmed;
            }
        };

        _spaceInfoLabel = MakeLabel();
        _spaceInfoLabel.Font = new Font("Segoe UI", 8.75f);
        _spaceInfoLabel.UseCompatibleTextRendering = true;
        _spaceInfoLabel.ForeColor = SetupTheme.TextSub;
        _spaceInfoLabel.SetBounds(S(16), S(86), innerW - S(32), S(20));

        _pathErrorBanner = new Panel();
        _pathErrorBanner.BackColor = SetupTheme.ErrorBg;
        _pathErrorBanner.SetBounds(S(16), S(104), innerW - S(32), S(22));
        _pathErrorBanner.Visible = false;
        _pathErrorLabel = MakeLabel();
        _pathErrorLabel.Font = new Font("Segoe UI", 8.25f, FontStyle.Bold);
        _pathErrorLabel.ForeColor = SetupTheme.ErrorText;
        _pathErrorLabel.Dock = DockStyle.Fill;
        _pathErrorLabel.TextAlign = ContentAlignment.MiddleLeft;
        _pathErrorBanner.Controls.Add(_pathErrorLabel);

        destCard.Controls.AddRange(new Control[] { destHeader, resetLink, _pathBox, browseBtn, _spaceInfoLabel, _pathErrorBanner });

        // Options card
        var optsCard = new RoundedCard(SetupTheme.Surface, SetupTheme.BorderSoft, _scale);
        optsCard.SetBounds(pad, S(248), innerW, S(182));

        var optsHeader = MakeLabel();
        optsHeader.Font = new Font("Segoe UI", 8.25f, FontStyle.Bold);
        optsHeader.ForeColor = SetupTheme.Muted;
        optsHeader.Text = "SHORTCUTS & STARTUP";
        optsHeader.SetBounds(S(16), S(14), innerW - S(32), S(18));

        _chkStartMenu = new ModernCheckBox("Create Start Menu shortcut", "Adds Lite Wallpaper to your Windows Start menu", true, _scale);
        _chkDesktop = new ModernCheckBox("Create Desktop shortcut", "Quick access shortcut on your Desktop", true, _scale);
        bool fresh = string.IsNullOrEmpty(_priorInstallPath) && !HasUserStore();
        bool startupInitial = fresh || IsStartupRegistered();
        _chkStartup = new ModernCheckBox("Start Lite Wallpaper runtime on logon", "Runs lightweight background engine automatically (recommended)", startupInitial, _scale);

        int chkH = S(44);
        _chkStartMenu.SetBounds(S(8), S(38), innerW - S(16), chkH);
        _chkDesktop.SetBounds(S(8), S(38) + chkH, innerW - S(16), chkH);
        _chkStartup.SetBounds(S(8), S(38) + chkH * 2, innerW - S(16), chkH);

        optsCard.Controls.AddRange(new Control[] { optsHeader, _chkStartMenu, _chkDesktop, _chkStartup });
        p.Controls.AddRange(new Control[] { title, sub, destCard, optsCard });
        ValidateDestination();
    }

    private void BuildPage2(int w, int h)
    {
        var p = CreatePagePanel(w, h);
        _pages[2] = p;
        int pad = S(30);
        int innerW = w - pad * 2;

        var title = MakeLabel();
        title.Font = new Font("Segoe UI", 17f, FontStyle.Bold);
        title.ForeColor = SetupTheme.Text;
        title.Text = "Installing Lite Wallpaper";
        title.SetBounds(pad - S(2), S(28), innerW, S(34));

        var sub = MakeLabel();
        sub.Font = new Font("Segoe UI", 9.75f);
        sub.ForeColor = SetupTheme.TextSub;
        sub.Text = "Verifying package checksums, copying static-CRT binaries, and configuring shortcuts.";
        sub.SetBounds(pad, S(68), innerW, S(48));

        var progCard = new RoundedCard(SetupTheme.Surface, SetupTheme.BorderSoft, _scale);
        progCard.SetBounds(pad, S(132), innerW, S(148));

        _progressStageLabel = MakeLabel();
        _progressStageLabel.Font = new Font("Segoe UI", 9.5f, FontStyle.Bold);
        _progressStageLabel.ForeColor = SetupTheme.Text;
        _progressStageLabel.Text = "Preparing verified package...";
        _progressStageLabel.SetBounds(S(18), S(20), innerW - S(90), S(24));

        _progressPctLabel = MakeLabel();
        _progressPctLabel.Font = new Font("Segoe UI", 10.5f, FontStyle.Bold);
        _progressPctLabel.ForeColor = Color.FromArgb(245, 245, 245);
        _progressPctLabel.Text = "0%";
        _progressPctLabel.TextAlign = ContentAlignment.MiddleRight;
        _progressPctLabel.SetBounds(innerW - S(72), S(18), S(54), S(26));

        _progressBar = new ModernProgressBar(_scale);
        _progressBar.SetBounds(S(18), S(56), innerW - S(36), S(14));

        _progressDestLabel = MakeLabel();
        _progressDestLabel.AutoEllipsis = true;
        _progressDestLabel.Font = new Font("Segoe UI", 8.5f);
        _progressDestLabel.ForeColor = SetupTheme.Muted;
        _progressDestLabel.SetBounds(S(18), S(88), innerW - S(36), S(40));

        progCard.Controls.AddRange(new Control[] { _progressStageLabel, _progressPctLabel, _progressBar, _progressDestLabel });

        var note = new FeatureCard("Non-Destructive Installation", "Your existing playlists, settings, and library metadata stay safe under %LOCALAPPDATA%\\LiteWallpaper.", _scale);
        note.SetBounds(pad, S(300), innerW, S(68));

        p.Controls.AddRange(new Control[] { title, sub, progCard, note });
    }

    private void BuildPage3(int w, int h)
    {
        var p = CreatePagePanel(w, h);
        _pages[3] = p;
        int pad = S(30);
        int innerW = w - pad * 2;

        var checkBadge = new Panel();
        checkBadge.BackColor = SetupTheme.Bg;
        checkBadge.SetBounds(pad, S(30), S(46), S(46));
        checkBadge.Paint += delegate(object s, PaintEventArgs pe) {
            var g = pe.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            var r = new Rectangle(1, 1, checkBadge.Width - 3, checkBadge.Height - 3);
            using (var fill = new SolidBrush(SetupTheme.Accent))
            using (var pen = new Pen(SetupTheme.Accent, 1.5f)) {
                g.FillEllipse(fill, r);
                g.DrawEllipse(pen, r);
            }
            using (var cp = new Pen(SetupTheme.InkDark, Math.Max(2.2f, 2.4f * _scale))) {
                cp.StartCap = LineCap.Round;
                cp.EndCap = LineCap.Round;
                cp.LineJoin = LineJoin.Round;
                g.DrawLines(cp, new[] {
                    new PointF(r.Width * 0.28f, r.Height * 0.54f),
                    new PointF(r.Width * 0.45f, r.Height * 0.72f),
                    new PointF(r.Width * 0.75f, r.Height * 0.34f)
                });
            }
        };

        var title = MakeLabel();
        title.Font = new Font("Segoe UI", 18.5f, FontStyle.Bold);
        title.ForeColor = SetupTheme.Text;
        title.Text = "Lite Wallpaper is Ready";
        title.SetBounds(pad + S(58), S(28), innerW - S(58), S(34));

        var sub = MakeLabel();
        sub.Font = new Font("Segoe UI", 9.75f);
        sub.ForeColor = SetupTheme.TextSub;
        sub.Text = "Setup completed and verified the installed build.";
        sub.SetBounds(pad + S(60), S(62), innerW - S(60), S(24));

        var summary = new RoundedCard(SetupTheme.Surface, SetupTheme.BorderSoft, _scale);
        summary.SetBounds(pad, S(108), innerW, S(156));

        var verLbl = MakeLabel();
        verLbl.Font = new Font("Segoe UI", 8.25f, FontStyle.Bold);
        verLbl.ForeColor = SetupTheme.Muted;
        verLbl.Text = "VERSION";
        verLbl.SetBounds(S(18), S(16), innerW - S(36), S(16));

        var verVal = MakeLabel();
        verVal.Font = new Font("Segoe UI", 9.75f, FontStyle.Bold);
        verVal.ForeColor = SetupTheme.Text;
        string shortCommit = Commit.Length >= 10 ? Commit.Substring(0, 10) : Commit;
        verVal.Text = "Lite Wallpaper " + Version + "  (" + shortCommit + ")";
        verVal.SetBounds(S(18), S(34), innerW - S(36), S(22));

        var locLbl = MakeLabel();
        locLbl.Font = new Font("Segoe UI", 8.25f, FontStyle.Bold);
        locLbl.ForeColor = SetupTheme.Muted;
        locLbl.Text = "INSTALLED FOLDER";
        locLbl.SetBounds(S(18), S(68), innerW - S(36), S(16));

        _donePathValue = MakeLabel();
        _donePathValue.AutoEllipsis = true;
        _donePathValue.Font = new Font("Segoe UI", 9.25f);
        _donePathValue.ForeColor = SetupTheme.TextSub;
        _donePathValue.SetBounds(S(18), S(86), innerW - S(36), S(22));

        var dataLbl = MakeLabel();
        dataLbl.Font = new Font("Segoe UI", 8.5f);
        dataLbl.ForeColor = SetupTheme.Muted;
        dataLbl.Text = "Settings & Library: %LOCALAPPDATA%\\LiteWallpaper";
        dataLbl.SetBounds(S(18), S(118), innerW - S(36), S(20));

        summary.Controls.AddRange(new Control[] { verLbl, verVal, locLbl, _donePathValue, dataLbl });

        var launchCard = new RoundedCard(SetupTheme.Surface, SetupTheme.BorderSoft, _scale);
        launchCard.SetBounds(pad, S(282), innerW, S(64));
        _chkLaunch = new ModernCheckBox("Open Lite Wallpaper now", "Launch the control panel to pick or customize a wallpaper", true, _scale);
        _chkLaunch.SetBounds(S(8), S(8), innerW - S(16), S(48));
        launchCard.Controls.Add(_chkLaunch);

        p.Controls.AddRange(new Control[] { checkBadge, title, sub, summary, launchCard });
    }

    private bool ValidateDestination()
    {
        string raw = _pathBox != null ? _pathBox.Inner.Text.Trim() : "";
        string err = null;
        string resolved = raw;

        if (string.IsNullOrEmpty(raw)) {
            err = "Enter an installation folder path.";
        } else if (raw.StartsWith("\\\\")) {
            err = "Network UNC paths are not supported; choose a local drive folder.";
        } else if (raw.Length < 2 || !char.IsLetter(raw[0]) || raw[1] != ':') {
            err = "Enter a full folder path starting with a drive letter (for example, D:\\LiteWallpaper).";
        } else {
            string clean = raw.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
            if (clean.Length == 2 && clean[1] == ':') {
                err = "Choose a subfolder inside the drive rather than the drive root.";
            } else if (raw.Length < 3 || (raw[2] != '\\' && raw[2] != '/')) {
                err = "Enter a full folder path starting with a drive letter (for example, D:\\LiteWallpaper).";
            } else {
                string remainder = clean.Substring(3);
                char[] invalidNameChars = Path.GetInvalidFileNameChars();
                string[] segments = remainder.Split(new[] { Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar }, StringSplitOptions.None);
                foreach (string seg in segments) {
                    if (string.IsNullOrEmpty(seg) || seg == "." || seg == ".." || seg.IndexOfAny(invalidNameChars) >= 0) {
                        err = "The folder path contains invalid characters or relative segments.";
                        break;
                    }
                }
                if (err == null) {
                    try {
                        resolved = Path.GetFullPath(clean);
                        string root = Path.GetPathRoot(resolved).TrimEnd(Path.DirectorySeparatorChar);
                        string winDir = Path.GetFullPath(Environment.GetFolderPath(Environment.SpecialFolder.Windows)).TrimEnd(Path.DirectorySeparatorChar);
                        if (string.Equals(resolved, root, StringComparison.OrdinalIgnoreCase)) {
                            err = "Choose a dedicated subfolder rather than a drive root.";
                        } else if (string.Equals(resolved, winDir, StringComparison.OrdinalIgnoreCase) || resolved.StartsWith(winDir + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase)) {
                            err = "Choose a folder outside the Windows system directory.";
                        }
                    } catch {
                        err = "The folder path contains invalid characters.";
                    }
                }
            }
        }

        double reqMb = Math.Max(0.1, _requiredBytes / (1024.0 * 1024.0));
        string availText = "";
        if (err == null && resolved.Length >= 2 && resolved[1] == ':') {
            try {
                var di = new DriveInfo(resolved.Substring(0, 2));
                if (!di.IsReady) {
                    err = "Drive " + char.ToUpperInvariant(resolved[0]) + ": is not available.";
                } else {
                    double freeGb = di.AvailableFreeSpace / (1024.0 * 1024.0 * 1024.0);
                    availText = string.Format(System.Globalization.CultureInfo.InvariantCulture, "  ·  Free on {0}: {1:F1} GB", di.Name.TrimEnd('\\', ':'), freeGb);
                    if (di.AvailableFreeSpace < _requiredBytes + (10L * 1024 * 1024)) {
                        err = "Not enough free space on drive " + char.ToUpperInvariant(resolved[0]) + ":.";
                    }
                }
            } catch {
                err = "Drive " + char.ToUpperInvariant(resolved[0]) + ": is not available.";
            }
        }

        if (_spaceInfoLabel != null) {
            _spaceInfoLabel.Text = string.Format(System.Globalization.CultureInfo.InvariantCulture, "Required space: {0:F1} MB{1}", reqMb, availText);
        }

        if (err != null) {
            if (_pathBox != null) _pathBox.Invalid = true;
            if (_pathErrorBanner != null) { _pathErrorLabel.Text = " " + err; _pathErrorBanner.Visible = true; }
            if (_page == 1 && _nextBtn != null) _nextBtn.Enabled = false;
            return false;
        }

        _selectedDestination = resolved;
        if (_pathBox != null) _pathBox.Invalid = false;
        if (_pathErrorBanner != null) _pathErrorBanner.Visible = false;
        if (_page == 1 && _nextBtn != null) _nextBtn.Enabled = true;
        return true;
    }

    private void SetPage(int idx)
    {
        _page = idx;
        for (int i = 0; i < _pages.Length; i++) {
            if (_pages[i] != null) _pages[i].Visible = (i == idx);
        }
        _sidebar.Step = idx;
        _backBtn.Visible = (idx == 1);
        _cancelBtn.Visible = (idx < 2);
        _cancelBtn.Enabled = !_working;
        _openFolderBtn.Visible = (idx == 3);
        _nextBtn.Enabled = !_working;

        if (idx == 0) {
            _nextBtn.Text = "Get Started";
        } else if (idx == 1) {
            _nextBtn.Text = "Install Now";
            ValidateDestination();
        } else if (idx == 2) {
            _nextBtn.Text = "Installing...";
            _nextBtn.Enabled = false;
        } else {
            _donePathValue.Text = _selectedDestination;
            _nextBtn.Text = "Finish";
        }
        AcceptButton = _nextBtn;
        CancelButton = _working ? null : _cancelBtn;
    }

    private void SetStage(double progressTarget, string stageText)
    {
        if (InvokeRequired) {
            BeginInvoke((Action)(delegate { SetStage(progressTarget, stageText); }));
            return;
        }
        _targetProgress = progressTarget;
        _progressStageLabel.Text = stageText;
        _progressDestLabel.Text = "Target folder: " + _selectedDestination;
    }

    [ComImport, Guid("00021401-0000-0000-C000-000000000046")]
    private class ShellLinkCom { }

    [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("000214F9-0000-0000-C000-000000000046")]
    private interface IShellLinkW
    {
        void GetPath([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszFile, int cchMaxPath, IntPtr pfd, uint fFlags);
        void GetIDList(out IntPtr ppidl);
        void SetIDList(IntPtr pidl);
        void GetDescription([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszName, int cchMaxName);
        void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string pszName);
        void GetWorkingDirectory([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszDir, int cchMaxPath);
        void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string pszDir);
        void GetArguments([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszArgs, int cchMaxArgs);
        void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string pszArgs);
        void GetHotkey(out ushort pwHotkey);
        void SetHotkey(ushort wHotkey);
        void GetShowCmd(out int piShowCmd);
        void SetShowCmd(int iShowCmd);
        void GetIconLocation([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszIconPath, int cchIconPath, out int piIcon);
        void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string pszIconPath, int iIcon);
        void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string pszPathRel, uint dwReserved);
        void Resolve(IntPtr hwnd, uint fFlags);
        void SetPath([MarshalAs(UnmanagedType.LPWStr)] string pszFile);
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetCurrentPackageFullName(ref uint length, StringBuilder name);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern IntPtr CreateFileW(string path, uint access, uint share, IntPtr security, uint disposition, uint flags, IntPtr template);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern uint GetFinalPathNameByHandleW(IntPtr handle, StringBuilder path, uint length, uint flags);

    [DllImport("kernel32.dll")]
    private static extern bool CloseHandle(IntPtr handle);

    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    private static extern void SHChangeNotify(int wEventId, uint uFlags, string dwItem1, string dwItem2);

    [DllImport("shell32.dll")]
    private static extern void SHChangeNotify(int wEventId, uint uFlags, IntPtr dwItem1, IntPtr dwItem2);

    private const string StartupTaskName = "Lite Wallpaper Startup";
    private const string StartupTaskSource = "LiteWallpaper/Startup/v1";

    private async Task RunInstall()
    {
        _working = true;
        _progressBar.Fraction = 0.05;
        _progressPctLabel.Text = "5%";
        _targetProgress = 0.12;
        SetPage(2);
        _progressAnimTimer.Start();

        string dest = _selectedDestination;
        bool desktop = _chkDesktop.Checked;
        bool startMenu = _chkStartMenu.Checked;
        bool startup = _chkStartup.Checked;

        try {
            await Task.Run(delegate {
                InstallNative(dest, desktop, startMenu, startup);
            });

            _progressAnimTimer.Stop();
            _progressBar.Fraction = 1.0;
            _progressPctLabel.Text = "100%";
            _working = false;
            SetPage(3);
        } catch (Exception error) {
            _progressAnimTimer.Stop();
            _working = false;
            SetPage(1);
            MessageBox.Show(this, error.Message, "Setup could not finish", MessageBoxButtons.OK, MessageBoxIcon.Error);
        }
    }

    private void InstallNative(string dest, bool desktopShortcut, bool startMenuShortcut, bool startupRequested)
    {
        SetStage(0.22, "1/4 · Verifying environment and embedded package checksums...");
        uint pkgLen = 0;
        if (GetCurrentPackageFullName(ref pkgLen, null) != 15700) {
            throw new InvalidOperationException("Run Setup directly from Windows File Explorer. This packaged context redirects AppData.");
        }

        string destFull = Path.GetFullPath(dest).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
        string localAppData = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        string storeDir = Path.Combine(localAppData, "LiteWallpaper");
        VerifyRealDirectory(localAppData);
        VerifyRealDirectory(storeDir);
        string appDataFull = Path.GetFullPath(localAppData).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
        if (destFull.StartsWith(appDataFull + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase)) {
            VerifyRealDirectory(Path.Combine(localAppData, "Programs"));
            Directory.CreateDirectory(destFull);
            VerifyRealDirectory(destFull);
        } else {
            VerifyWritableDirectory(destFull);
        }

        using (var resource = Assembly.GetExecutingAssembly().GetManifestResourceStream("WallpaperPackage")) {
            if (resource == null) throw new InvalidOperationException("Setup payload is missing.");
            if (!string.Equals(Hash(resource), PayloadHash, StringComparison.OrdinalIgnoreCase))
                throw new InvalidOperationException("Setup payload checksum failed.");
            resource.Position = 0;
            using (var zip = new ZipArchive(resource, ZipArchiveMode.Read)) {
                string prefix;
                Dictionary<string, object> manifest = VerifyZipArchive(zip, out prefix);

                SetStage(0.45, "2/4 · Checking running processes & restoring active state...");
                foreach (var p in Process.GetProcessesByName("LiteWallpaper")) {
                    p.Dispose();
                    throw new InvalidOperationException("Close the Lite Wallpaper window, then run Setup again.");
                }

                bool emptyStore = !File.Exists(Path.Combine(storeDir, "config.json"))
                    && !File.Exists(Path.Combine(storeDir, "selection.json"))
                    && !File.Exists(Path.Combine(storeDir, "Library", "library.json"))
                    && !File.Exists(Path.Combine(storeDir, "playlists.json"))
                    && !File.Exists(Path.Combine(localAppData, "QuietWall", "config.json"));

                string configFile = Path.Combine(storeDir, "config.json");
                bool wasActive = false;
                if (File.Exists(configFile)) {
                    try {
                        var priorCfg = ReadManifest(configFile);
                        object act;
                        if (priorCfg != null && priorCfg.TryGetValue("active", out act) && act is bool && (bool)act) {
                            wasActive = true;
                        }
                    } catch { }
                }

                StopRunningRuntime(destFull);

                SetStage(0.72, "3/4 · Extracting verified files, shortcuts & registry metadata...");
                Directory.CreateDirectory(destFull);
                foreach (Dictionary<string, object> file in (IEnumerable)manifest["files"]) {
                    string name = (string)file["name"];
                    ZipArchiveEntry entry = zip.GetEntry(prefix + name);
                    if (entry == null) throw new InvalidOperationException("Payload entry missing: " + name);
                    string targetPath = Path.Combine(destFull, name);
                    using (var src = entry.Open())
                    using (var dst = File.Create(targetPath)) {
                        src.CopyTo(dst);
                    }
                    using (var check = File.OpenRead(targetPath)) {
                        if (!string.Equals(Hash(check), (string)file["sha256"], StringComparison.OrdinalIgnoreCase))
                            throw new InvalidOperationException("Extracted file checksum mismatch: " + name);
                    }
                }
                ZipArchiveEntry manifestEntry = zip.GetEntry(prefix + "package.json");
                if (manifestEntry != null) {
                    using (var src = manifestEntry.Open())
                    using (var dst = File.Create(Path.Combine(destFull, "package.json"))) {
                        src.CopyTo(dst);
                    }
                }

                string installedUi = Path.Combine(destFull, "LiteWallpaper.exe");
                string installedRuntime = Path.Combine(destFull, "LiteWallpaper.Runtime.exe");
                WriteInstallRegistry(destFull, installedUi, manifest);

                var refreshTargets = new List<string> { destFull, installedUi, installedRuntime };
                if (startMenuShortcut) {
                    string programsDir = Environment.GetFolderPath(Environment.SpecialFolder.Programs);
                    Directory.CreateDirectory(programsDir);
                    string lnk = Path.Combine(programsDir, "Lite Wallpaper.lnk");
                    CreateShortcut(lnk, installedUi, destFull, "Lite Wallpaper native controls");
                    refreshTargets.Add(lnk);
                }
                if (desktopShortcut) {
                    string desktopDir = Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
                    string lnk = Path.Combine(desktopDir, "Lite Wallpaper.lnk");
                    CreateShortcut(lnk, installedUi, destFull, "Lite Wallpaper native controls");
                    refreshTargets.Add(lnk);
                }
                RefreshShellIcons(refreshTargets);

                SetStage(0.92, "4/4 · Configuring startup integration & verifying build identity...");
                if (emptyStore) {
                    string selFile = Path.Combine(storeDir, "selection.json");
                    Directory.CreateDirectory(storeDir);
                    var initial = new Dictionary<string, object>();
                    initial["schema"] = 1;
                    initial["defaults_version"] = 1;
                    initial["optimizer_preset"] = "efficient";
                    initial["path"] = "";
                    initial["output"] = "primary";
                    initial["fit"] = "fill";
                    initial["drafts"] = new object[0];
                    WriteAtomicUtf8(selFile, new JavaScriptSerializer().Serialize(initial));
                }

                if (startupRequested) {
                    SetStartupTask(installedRuntime);
                } else {
                    RemoveStartupTask();
                }

                if (wasActive && File.Exists(configFile) && File.Exists(installedRuntime)) {
                    try {
                        var saved = ReadManifest(configFile);
                        if (saved != null) {
                            saved["active"] = true;
                            WriteAtomicUtf8(configFile, new JavaScriptSerializer().Serialize(saved));
                        }
                    } catch { }
                    try {
                        Process.Start(new ProcessStartInfo(installedRuntime, "--autostart") {
                            UseShellExecute = false,
                            CreateNoWindow = true,
                            WorkingDirectory = destFull
                        });
                    } catch { }
                }

                var installed = ReadManifest(Path.Combine(destFull, "package.json"));
                if (!string.Equals((string)installed["commit"], Commit, StringComparison.OrdinalIgnoreCase))
                    throw new InvalidOperationException("Installed build identity did not match the package.");
            }
        }
    }

    static void VerifyRealDirectory(string path)
    {
        if (!Directory.Exists(path)) return;
        string probe = Path.Combine(path, ".lite-install-check-" + Guid.NewGuid().ToString("N"));
        IntPtr handle = CreateFileW(probe, 0xC0010080u, 7u, IntPtr.Zero, 1u, 0x04000100u, IntPtr.Zero);
        if (handle == new IntPtr(-1)) throw new IOException("Cannot verify installation directory: " + path);
        var buf = new StringBuilder(32768);
        try {
            uint size = GetFinalPathNameByHandleW(handle, buf, 32768u, 0u);
            if (size == 0 || size >= 32768u) throw new IOException("Cannot resolve installation directory: " + path);
            string actual = buf.ToString();
            if (actual.StartsWith(@"\\?\")) actual = actual.Substring(4);
            if (!string.Equals(actual, Path.GetFullPath(probe), StringComparison.OrdinalIgnoreCase))
                throw new IOException("Redirected AppData detected; run Setup directly from Windows File Explorer.");
        } finally {
            CloseHandle(handle);
        }
    }

    static void VerifyWritableDirectory(string path)
    {
        Directory.CreateDirectory(path);
        string probe = Path.Combine(path, ".lite-install-write-" + Guid.NewGuid().ToString("N"));
        IntPtr handle = CreateFileW(probe, 0xC0010080u, 7u, IntPtr.Zero, 1u, 0x04000100u, IntPtr.Zero);
        if (handle == new IntPtr(-1)) throw new IOException("Cannot write to installation directory: " + path);
        CloseHandle(handle);
    }

    static void StopRunningRuntime(string destFull)
    {
        var owners = new List<Process>();
        foreach (string name in new[] { "LiteWallpaper.Runtime", "LiteWallpaperRuntime" }) {
            foreach (var p in Process.GetProcessesByName(name)) owners.Add(p);
        }
        if (owners.Count == 0) return;

        string restoreExe = Path.Combine(destFull, "LiteWallpaper.Runtime.exe");
        if (!File.Exists(restoreExe)) {
            foreach (var p in owners) {
                try {
                    string exePath = p.MainModule != null ? p.MainModule.FileName : "";
                    if (!string.IsNullOrEmpty(exePath) && File.Exists(exePath)) {
                        restoreExe = exePath;
                        break;
                    }
                } catch { }
            }
        }
        if (File.Exists(restoreExe)) {
            using (var client = Process.Start(new ProcessStartInfo(restoreExe, "--restore") {
                UseShellExecute = false,
                CreateNoWindow = true
            })) {
                if (client == null || !client.WaitForExit(15000) || client.ExitCode != 0)
                    throw new InvalidOperationException("Stop/restore the active wallpaper before updating.");
            }
        }
        foreach (var p in owners) {
            try {
                if (!p.WaitForExit(15000)) throw new InvalidOperationException("Runtime did not stop; click Stop or Restore Desktop in Lite Wallpaper first.");
            } finally {
                p.Dispose();
            }
        }
    }

    static void WriteInstallRegistry(string destFull, string installedUi, Dictionary<string, object> manifest)
    {
        using (var appKey = Registry.CurrentUser.CreateSubKey(@"Software\LiteWallpaper")) {
            if (appKey != null) appKey.SetValue("InstallPath", destFull, RegistryValueKind.String);
        }
        using (var key = Registry.CurrentUser.CreateSubKey(@"Software\Microsoft\Windows\CurrentVersion\Uninstall\Lite Wallpaper")) {
            if (key == null) return;
            key.SetValue("DisplayName", "Lite Wallpaper", RegistryValueKind.String);
            key.SetValue("DisplayVersion", (string)manifest["version"], RegistryValueKind.String);
            key.SetValue("InstallLocation", destFull, RegistryValueKind.String);
            key.SetValue("UninstallString", "\"" + Path.Combine(destFull, "Uninstall.cmd") + "\"", RegistryValueKind.String);
            key.SetValue("DisplayIcon", installedUi + ",0", RegistryValueKind.String);
            key.SetValue("NoModify", 1, RegistryValueKind.DWord);
            key.SetValue("NoRepair", 1, RegistryValueKind.DWord);
            long totalBytes = 0;
            foreach (Dictionary<string, object> file in (IEnumerable)manifest["files"]) {
                object b;
                if (file.TryGetValue("bytes", out b) && b != null) totalBytes += Convert.ToInt64(b);
            }
            if (totalBytes > 0) key.SetValue("EstimatedSize", (int)(totalBytes / 1024), RegistryValueKind.DWord);
            string idFile = Path.Combine(destFull, "build-identity.json");
            if (File.Exists(idFile)) {
                try {
                    var idObj = ReadManifest(idFile);
                    object authorObj;
                    if (idObj != null && idObj.TryGetValue("author", out authorObj) && authorObj != null) {
                        string author = authorObj.ToString();
                        if (!string.IsNullOrEmpty(author) && author != "Not configured") {
                            key.SetValue("Publisher", author, RegistryValueKind.String);
                        }
                    }
                } catch { }
            }
        }
    }

    static void CreateShortcut(string shortcutPath, string targetPath, string workDir, string description)
    {
        object obj = null;
        try {
            obj = new ShellLinkCom();
            IShellLinkW link = (IShellLinkW)obj;
            link.SetPath(targetPath);
            link.SetWorkingDirectory(workDir);
            link.SetIconLocation(targetPath, 0);
            link.SetDescription(description);
            ((IPersistFile)obj).Save(shortcutPath, true);
        } finally {
            if (obj != null && Marshal.IsComObject(obj)) Marshal.FinalReleaseComObject(obj);
        }
    }

    static void RefreshShellIcons(List<string> paths)
    {
        try {
            if (paths != null) {
                foreach (string p in paths) {
                    if (!string.IsNullOrWhiteSpace(p)) SHChangeNotify(0x00002000, 0x1005u, p, null);
                }
            }
            SHChangeNotify(0x08000000, 0x1000u, IntPtr.Zero, IntPtr.Zero);
        } catch { }
    }

    static bool TestTaskUser(string user, string expectedSid)
    {
        if (string.IsNullOrEmpty(user)) return false;
        if (string.Equals(user, expectedSid, StringComparison.OrdinalIgnoreCase)) return true;
        var candidates = new List<string> { user };
        if (user.IndexOf('\\') < 0 && user.IndexOf('@') < 0) {
            string dom = Environment.UserDomainName;
            string comp = Environment.MachineName;
            if (!string.IsNullOrEmpty(dom)) candidates.Add(dom + "\\" + user);
            if (!string.IsNullOrEmpty(comp)) candidates.Add(comp + "\\" + user);
        }
        foreach (string name in candidates) {
            try {
                var sid = (SecurityIdentifier)new NTAccount(name).Translate(typeof(SecurityIdentifier));
                if (string.Equals(sid.Value, expectedSid, StringComparison.OrdinalIgnoreCase)) return true;
            } catch { }
        }
        return false;
    }

    static string GetCurrentUserSid()
    {
        using (var id = WindowsIdentity.GetCurrent()) {
            return id != null && id.User != null ? id.User.Value : "";
        }
    }

    static void RemoveLegacyRunEntries()
    {
        try {
            using (var key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run", true)) {
                if (key == null) return;
                foreach (string name in new[] { "Lite Wallpaper", "LiteWallpaper", "QuietWall" }) {
                    object val = key.GetValue(name);
                    string cmd = val as string;
                    if (string.IsNullOrEmpty(cmd)) continue;
                    string trimmed = cmd.TrimEnd();
                    if (!trimmed.EndsWith(" --autostart", StringComparison.OrdinalIgnoreCase)) continue;
                    string stem = trimmed.Substring(0, trimmed.Length - " --autostart".Length).Trim().Trim('"');
                    string exeName = Path.GetFileName(stem);
                    if (string.Equals(exeName, "LiteWallpaper.Runtime.exe", StringComparison.OrdinalIgnoreCase)
                        || string.Equals(exeName, "QuietWall.Runtime.exe", StringComparison.OrdinalIgnoreCase)
                        || string.Equals(exeName, "quietwall-runtime.exe", StringComparison.OrdinalIgnoreCase)) {
                        key.DeleteValue(name, false);
                    }
                }
            }
        } catch { }
    }

    static void SetStartupTask(string runtimePath)
    {
        string path = Path.GetFullPath(runtimePath);
        if (!File.Exists(path) || path.StartsWith(@"\\") || path.Contains("\""))
            throw new InvalidOperationException("Local installed runtime path required.");

        string sid = GetCurrentUserSid();
        object service = null;
        object folder = null;
        object prior = null;
        object def = null;
        object reg = null;
        try {
            Type t = Type.GetTypeFromProgID("Schedule.Service");
            if (t == null) throw new InvalidOperationException("Windows Task Scheduler COM service unavailable.");
            service = Activator.CreateInstance(t);
            t.InvokeMember("Connect", BindingFlags.InvokeMethod, null, service, null);
            folder = t.InvokeMember("GetFolder", BindingFlags.InvokeMethod, null, service, new object[] { "\\" });

            try {
                prior = folder.GetType().InvokeMember("GetTask", BindingFlags.InvokeMethod, null, folder, new object[] { StartupTaskName });
            } catch { prior = null; }

            if (prior != null) {
                object pDef = prior.GetType().InvokeMember("Definition", BindingFlags.GetProperty, null, prior, null);
                object pReg = pDef.GetType().InvokeMember("RegistrationInfo", BindingFlags.GetProperty, null, pDef, null);
                string pSrc = pReg.GetType().InvokeMember("Source", BindingFlags.GetProperty, null, pReg, null) as string;
                object pPrin = pDef.GetType().InvokeMember("Principal", BindingFlags.GetProperty, null, pDef, null);
                string pUser = pPrin.GetType().InvokeMember("UserId", BindingFlags.GetProperty, null, pPrin, null) as string;
                if (!string.Equals(pSrc, StartupTaskSource, StringComparison.Ordinal) || !TestTaskUser(pUser, sid)) {
                    throw new InvalidOperationException("Startup task name belongs to another user/application.");
                }
            }

            def = t.InvokeMember("NewTask", BindingFlags.InvokeMethod, null, service, new object[] { 0 });
            object regInfo = def.GetType().InvokeMember("RegistrationInfo", BindingFlags.GetProperty, null, def, null);
            regInfo.GetType().InvokeMember("Source", BindingFlags.SetProperty, null, regInfo, new object[] { StartupTaskSource });
            regInfo.GetType().InvokeMember("Description", BindingFlags.SetProperty, null, regInfo, new object[] { "Start the native wallpaper runtime at this user's logon; no UI or helper." });

            object principal = def.GetType().InvokeMember("Principal", BindingFlags.GetProperty, null, def, null);
            principal.GetType().InvokeMember("UserId", BindingFlags.SetProperty, null, principal, new object[] { sid });
            principal.GetType().InvokeMember("LogonType", BindingFlags.SetProperty, null, principal, new object[] { 3 });
            principal.GetType().InvokeMember("RunLevel", BindingFlags.SetProperty, null, principal, new object[] { 0 });

            object settings = def.GetType().InvokeMember("Settings", BindingFlags.GetProperty, null, def, null);
            settings.GetType().InvokeMember("Enabled", BindingFlags.SetProperty, null, settings, new object[] { true });
            settings.GetType().InvokeMember("StartWhenAvailable", BindingFlags.SetProperty, null, settings, new object[] { true });
            settings.GetType().InvokeMember("DisallowStartIfOnBatteries", BindingFlags.SetProperty, null, settings, new object[] { false });
            settings.GetType().InvokeMember("StopIfGoingOnBatteries", BindingFlags.SetProperty, null, settings, new object[] { false });
            settings.GetType().InvokeMember("RunOnlyIfIdle", BindingFlags.SetProperty, null, settings, new object[] { false });
            settings.GetType().InvokeMember("RunOnlyIfNetworkAvailable", BindingFlags.SetProperty, null, settings, new object[] { false });
            settings.GetType().InvokeMember("ExecutionTimeLimit", BindingFlags.SetProperty, null, settings, new object[] { "PT0S" });
            settings.GetType().InvokeMember("AllowHardTerminate", BindingFlags.SetProperty, null, settings, new object[] { false });
            settings.GetType().InvokeMember("MultipleInstances", BindingFlags.SetProperty, null, settings, new object[] { 2 });
            settings.GetType().InvokeMember("Priority", BindingFlags.SetProperty, null, settings, new object[] { 4 });

            object triggers = def.GetType().InvokeMember("Triggers", BindingFlags.GetProperty, null, def, null);
            object trigger = triggers.GetType().InvokeMember("Create", BindingFlags.InvokeMethod, null, triggers, new object[] { 9 });
            trigger.GetType().InvokeMember("UserId", BindingFlags.SetProperty, null, trigger, new object[] { sid });
            trigger.GetType().InvokeMember("Delay", BindingFlags.SetProperty, null, trigger, new object[] { "PT0S" });

            object actions = def.GetType().InvokeMember("Actions", BindingFlags.GetProperty, null, def, null);
            object action = actions.GetType().InvokeMember("Create", BindingFlags.InvokeMethod, null, actions, new object[] { 0 });
            action.GetType().InvokeMember("Path", BindingFlags.SetProperty, null, action, new object[] { path });
            action.GetType().InvokeMember("Arguments", BindingFlags.SetProperty, null, action, new object[] { "--autostart" });
            action.GetType().InvokeMember("WorkingDirectory", BindingFlags.SetProperty, null, action, new object[] { Path.GetDirectoryName(path) });

            reg = folder.GetType().InvokeMember("RegisterTaskDefinition", BindingFlags.InvokeMethod, null, folder,
                new object[] { StartupTaskName, def, 6, sid, null, 3, null });
            RemoveLegacyRunEntries();
        } finally {
            if (reg != null && Marshal.IsComObject(reg)) Marshal.ReleaseComObject(reg);
            if (def != null && Marshal.IsComObject(def)) Marshal.ReleaseComObject(def);
            if (prior != null && Marshal.IsComObject(prior)) Marshal.ReleaseComObject(prior);
            if (folder != null && Marshal.IsComObject(folder)) Marshal.ReleaseComObject(folder);
            if (service != null && Marshal.IsComObject(service)) Marshal.ReleaseComObject(service);
        }
    }

    static void RemoveStartupTask()
    {
        string sid = GetCurrentUserSid();
        object service = null;
        object folder = null;
        object task = null;
        try {
            Type t = Type.GetTypeFromProgID("Schedule.Service");
            if (t != null) {
                service = Activator.CreateInstance(t);
                t.InvokeMember("Connect", BindingFlags.InvokeMethod, null, service, null);
                folder = t.InvokeMember("GetFolder", BindingFlags.InvokeMethod, null, service, new object[] { "\\" });
                try {
                    task = folder.GetType().InvokeMember("GetTask", BindingFlags.InvokeMethod, null, folder, new object[] { StartupTaskName });
                } catch { task = null; }
                if (task != null) {
                    object pDef = task.GetType().InvokeMember("Definition", BindingFlags.GetProperty, null, task, null);
                    object pReg = pDef.GetType().InvokeMember("RegistrationInfo", BindingFlags.GetProperty, null, pDef, null);
                    string pSrc = pReg.GetType().InvokeMember("Source", BindingFlags.GetProperty, null, pReg, null) as string;
                    object pPrin = pDef.GetType().InvokeMember("Principal", BindingFlags.GetProperty, null, pDef, null);
                    string pUser = pPrin.GetType().InvokeMember("UserId", BindingFlags.GetProperty, null, pPrin, null) as string;
                    if (string.Equals(pSrc, StartupTaskSource, StringComparison.Ordinal) && TestTaskUser(pUser, sid)) {
                        folder.GetType().InvokeMember("DeleteTask", BindingFlags.InvokeMethod, null, folder, new object[] { StartupTaskName, 0 });
                    }
                }
            }
        } catch {
        } finally {
            if (task != null && Marshal.IsComObject(task)) Marshal.ReleaseComObject(task);
            if (folder != null && Marshal.IsComObject(folder)) Marshal.ReleaseComObject(folder);
            if (service != null && Marshal.IsComObject(service)) Marshal.ReleaseComObject(service);
        }
        RemoveLegacyRunEntries();
    }

    static void WriteAtomicUtf8(string destPath, string content)
    {
        string tmp = destPath + "." + Process.GetCurrentProcess().Id + ".pending";
        File.WriteAllText(tmp, content, new UTF8Encoding(false));
        File.Copy(tmp, destPath, true);
        File.Delete(tmp);
    }

    static Dictionary<string, object> VerifyZipArchive(ZipArchive zip, out string prefix)
    {
        var entries = new List<ZipArchiveEntry>();
        var roots = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var entry in zip.Entries) {
            if (string.IsNullOrEmpty(entry.Name)) continue;
            entries.Add(entry);
            string[] parts = entry.FullName.Replace('\\', '/').Split(new[] { '/' }, StringSplitOptions.RemoveEmptyEntries);
            if (parts.Length == 2 && string.Equals(parts[1], "package.json", StringComparison.OrdinalIgnoreCase)) {
                roots.Add(parts[0]);
            } else if (parts.Length == 1 && string.Equals(parts[0], "package.json", StringComparison.OrdinalIgnoreCase)) {
                roots.Add("");
            }
        }
        if (roots.Count != 1) throw new InvalidOperationException("Expected exactly one payload root inside the package.");
        string foundRoot = "";
        foreach (string r in roots) foundRoot = r;
        if (!string.Equals(foundRoot, PayloadRoot, StringComparison.OrdinalIgnoreCase))
            throw new InvalidOperationException("Payload root '" + foundRoot + "' does not match the verified root '" + PayloadRoot + "'.");
        prefix = string.IsNullOrEmpty(foundRoot) ? "" : foundRoot + "/";
        ZipArchiveEntry manifestEntry = zip.GetEntry(prefix + "package.json");
        if (manifestEntry == null) throw new InvalidOperationException("Payload manifest missing.");
        Dictionary<string, object> manifest;
        using (var reader = new StreamReader(manifestEntry.Open())) {
            manifest = new JavaScriptSerializer().Deserialize<Dictionary<string, object>>(reader.ReadToEnd());
        }
        if (!string.Equals((string)manifest["commit"], Commit, StringComparison.OrdinalIgnoreCase))
            throw new InvalidOperationException("Unexpected runtime build identity.");
        if (manifest.ContainsKey("version") && !string.Equals((string)manifest["version"], Version, StringComparison.Ordinal))
            throw new InvalidOperationException("Unexpected package version.");
        if (manifest.ContainsKey("package_root") && !string.Equals((string)manifest["package_root"], PayloadRoot, StringComparison.Ordinal))
            throw new InvalidOperationException("Packaged payload root does not match the manifest.");

        var allowed = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        allowed.Add(prefix + "package.json");
        foreach (Dictionary<string, object> file in (IEnumerable)manifest["files"]) {
            string name = (string)file["name"];
            if (Path.GetFileName(name) != name) throw new InvalidOperationException("Invalid manifest path: " + name);
            string rel = prefix + name;
            allowed.Add(rel);
            ZipArchiveEntry e = zip.GetEntry(rel);
            if (e == null) throw new InvalidOperationException("Payload entry missing: " + name);
            using (var stream = e.Open()) {
                if (!string.Equals(Hash(stream), (string)file["sha256"], StringComparison.OrdinalIgnoreCase))
                    throw new InvalidOperationException("Payload verification failed: " + name);
            }
        }
        foreach (var e in entries) {
            string norm = e.FullName.Replace('\\', '/');
            if (!allowed.Contains(norm)) throw new InvalidOperationException("Unexpected package entry: " + norm);
        }
        return manifest;
    }

    static string VerifyPayloadInMemory()
    {
        using (var resource = Assembly.GetExecutingAssembly().GetManifestResourceStream("WallpaperPackage")) {
            if (resource == null) throw new InvalidOperationException("Setup payload is missing.");
            if (!string.Equals(Hash(resource), PayloadHash, StringComparison.OrdinalIgnoreCase))
                throw new InvalidOperationException("Setup payload checksum failed.");
            resource.Position = 0;
            using (var zip = new ZipArchive(resource, ZipArchiveMode.Read)) {
                string prefix;
                VerifyZipArchive(zip, out prefix);
                return string.IsNullOrEmpty(prefix) ? "(root)" : prefix.TrimEnd('/');
            }
        }
    }

    static string ReadRegisteredInstallPath()
    {
        try {
            using (var key = Registry.CurrentUser.OpenSubKey(@"Software\LiteWallpaper")) {
                if (key != null) {
                    var val = key.GetValue("InstallPath") as string;
                    if (!string.IsNullOrWhiteSpace(val)) return val.Trim();
                }
            }
        } catch { }
        return "";
    }

    static bool HasUserStore()
    {
        try {
            string store = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "LiteWallpaper");
            return File.Exists(Path.Combine(store, "config.json")) || File.Exists(Path.Combine(store, "selection.json"));
        } catch { return false; }
    }

    static bool IsStartupRegistered()
    {
        object service = null;
        object folder = null;
        object task = null;
        try {
            Type t = Type.GetTypeFromProgID("Schedule.Service");
            if (t != null) {
                service = Activator.CreateInstance(t);
                t.InvokeMember("Connect", BindingFlags.InvokeMethod, null, service, null);
                folder = t.InvokeMember("GetFolder", BindingFlags.InvokeMethod, null, service, new object[] { "\\" });
                if (folder != null) {
                    task = folder.GetType().InvokeMember("GetTask", BindingFlags.InvokeMethod, null, folder, new object[] { "Lite Wallpaper Startup" });
                    if (task != null) {
                        object enabled = task.GetType().InvokeMember("Enabled", BindingFlags.GetProperty, null, task, null);
                        if (enabled is bool && (bool)enabled) return true;
                    }
                }
            }
        } catch {
        } finally {
            if (task != null && Marshal.IsComObject(task)) Marshal.ReleaseComObject(task);
            if (folder != null && Marshal.IsComObject(folder)) Marshal.ReleaseComObject(folder);
            if (service != null && Marshal.IsComObject(service)) Marshal.ReleaseComObject(service);
        }
        try {
            using (var key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run")) {
                if (key != null && (key.GetValue("Lite Wallpaper") != null || key.GetValue("LiteWallpaper") != null || key.GetValue("QuietWall") != null)) return true;
            }
        } catch { }
        return false;
    }

    static long MeasureRequiredBytes()
    {
        try {
            using (var resource = Assembly.GetExecutingAssembly().GetManifestResourceStream("WallpaperPackage")) {
                if (resource == null) return 3 * 1024 * 1024;
                using (var zip = new ZipArchive(resource, ZipArchiveMode.Read)) {
                    long sum = 0;
                    foreach (var entry in zip.Entries) sum += entry.Length;
                    return sum > 0 ? sum : 3 * 1024 * 1024;
                }
            }
        } catch { return 3 * 1024 * 1024; }
    }

    static Dictionary<string, object> ReadManifest(string path)
    {
        return new JavaScriptSerializer().Deserialize<Dictionary<string, object>>(File.ReadAllText(path));
    }

    static string Hash(Stream stream)
    {
        using (var sha = SHA256.Create()) return BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", "");
    }
}
