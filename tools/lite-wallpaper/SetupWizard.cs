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
using System.Security.AccessControl;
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
[assembly: AssemblyTrademark("Lite Wallpaper")]
[assembly: AssemblyCulture("")]
[assembly: AssemblyMetadata("RepositoryUrl", "https://github.com/HM-dev3/lite-wallpaper")]
[assembly: ComVisible(false)]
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
    private Label _doneStartupWarnLabel;
    private string _startupWarning = "";

    private int _page;
    private bool _working;
    private bool _autoUpdate;
    private bool _hasPriorPrefs;
    private bool _prefStartMenu = true;
    private bool _prefDesktop = true;
    private bool _prefStartup = true;
    private bool _prefLaunch = true;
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
            bool autoUpdate = false;
            for (int i = 0; i < args.Length; i++) {
                if (string.Equals(args[i], "--auto-update", StringComparison.OrdinalIgnoreCase)) {
                    autoUpdate = true;
                }
            }
            using (var wizard = new SetupWizard(autoUpdate)) {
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

    SetupWizard() : this(false) { }

    SetupWizard(bool autoUpdate)
    {
        using (var g = CreateGraphics()) {
            _scale = Math.Max(1.0f, g.DpiX / 96.0f);
        }

        _autoUpdate = autoUpdate;
        _priorInstallPath = ReadRegisteredInstallPath();
        LoadInstallPrefs();
        _selectedDestination = !string.IsNullOrEmpty(_selectedDestination) ? _selectedDestination : (!string.IsNullOrEmpty(_priorInstallPath) ? _priorInstallPath : DefaultDestination);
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
                SaveInstallPrefs(
                    Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "LiteWallpaper"),
                    _selectedDestination,
                    _chkStartMenu.Checked,
                    _chkDesktop.Checked,
                    _chkStartup.Checked,
                    _chkLaunch.Checked);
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
        Shown += async delegate {
            if (_autoUpdate && (_hasPriorPrefs || !string.IsNullOrEmpty(_priorInstallPath))) {
                SetPage(1);
                if (ValidateDestination()) {
                    await RunInstall(true);
                }
            }
        };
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

        _chkStartMenu = new ModernCheckBox("Create Start Menu shortcut", "Adds Lite Wallpaper to your Windows Start menu", _prefStartMenu, _scale);
        _chkDesktop = new ModernCheckBox("Create Desktop shortcut", "Quick access shortcut on your Desktop", _prefDesktop, _scale);
        bool fresh = string.IsNullOrEmpty(_priorInstallPath) && !HasUserStore() && !_hasPriorPrefs;
        bool startupInitial = fresh || _prefStartup;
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
        summary.SetBounds(pad, S(104), innerW, S(138));

        var verLbl = MakeLabel();
        verLbl.Font = new Font("Segoe UI", 8.25f, FontStyle.Bold);
        verLbl.ForeColor = SetupTheme.Muted;
        verLbl.Text = "VERSION";
        verLbl.SetBounds(S(18), S(12), innerW - S(36), S(16));

        var verVal = MakeLabel();
        verVal.Font = new Font("Segoe UI", 9.75f, FontStyle.Bold);
        verVal.ForeColor = SetupTheme.Text;
        string shortCommit = Commit.Length >= 10 ? Commit.Substring(0, 10) : Commit;
        verVal.Text = "Lite Wallpaper " + Version + "  (" + shortCommit + ")";
        verVal.SetBounds(S(18), S(28), innerW - S(36), S(22));

        var locLbl = MakeLabel();
        locLbl.Font = new Font("Segoe UI", 8.25f, FontStyle.Bold);
        locLbl.ForeColor = SetupTheme.Muted;
        locLbl.Text = "INSTALLED FOLDER";
        locLbl.SetBounds(S(18), S(56), innerW - S(36), S(16));

        _donePathValue = MakeLabel();
        _donePathValue.AutoEllipsis = true;
        _donePathValue.Font = new Font("Segoe UI", 9.25f);
        _donePathValue.ForeColor = SetupTheme.TextSub;
        _donePathValue.SetBounds(S(18), S(72), innerW - S(36), S(22));

        var dataLbl = MakeLabel();
        dataLbl.Font = new Font("Segoe UI", 8.5f);
        dataLbl.ForeColor = SetupTheme.Muted;
        dataLbl.Text = "Settings & Library: %LOCALAPPDATA%\\LiteWallpaper";
        dataLbl.SetBounds(S(18), S(102), innerW - S(36), S(20));

        summary.Controls.AddRange(new Control[] { verLbl, verVal, locLbl, _donePathValue, dataLbl });

        var launchCard = new RoundedCard(SetupTheme.Surface, SetupTheme.BorderSoft, _scale);
        launchCard.SetBounds(pad, S(252), innerW, S(58));
        _chkLaunch = new ModernCheckBox("Open Lite Wallpaper now", "Launch the control panel to pick or customize a wallpaper", _prefLaunch, _scale);
        _chkLaunch.SetBounds(S(8), S(6), innerW - S(16), S(46));
        launchCard.Controls.Add(_chkLaunch);

        var discordCard = new RoundedCard(SetupTheme.Surface, SetupTheme.BorderSoft, _scale);
        discordCard.SetBounds(pad, S(320), innerW, S(74));

        var joinBtn = new ModernButton("Join Discord", ModernButtonRole.Secondary, _scale);
        int joinW = S(116);
        int joinH = S(32);
        joinBtn.SetBounds(innerW - S(16) - joinW, (S(74) - joinH) / 2, joinW, joinH);
        joinBtn.Click += delegate {
            try {
                Process.Start(new ProcessStartInfo("https://discord.gg/mwfHqfJZp") { UseShellExecute = true });
            } catch { }
        };

        var dTitle = MakeLabel();
        dTitle.Font = new Font("Segoe UI", 9.5f, FontStyle.Bold);
        dTitle.ForeColor = SetupTheme.Text;
        dTitle.Text = "Discord Community (Optional)";
        dTitle.SetBounds(S(18), S(14), innerW - joinW - S(48), S(20));

        var dSub = MakeLabel();
        dSub.Font = new Font("Segoe UI", 8.5f);
        dSub.ForeColor = SetupTheme.TextSub;
        dSub.Text = "Need help with an issue or want to share suggestions? The community can help.";
        dSub.SetBounds(S(18), S(35), innerW - joinW - S(48), S(32));

        discordCard.Controls.AddRange(new Control[] { dTitle, dSub, joinBtn });

        _doneStartupWarnLabel = MakeLabel();
        _doneStartupWarnLabel.Font = new Font("Segoe UI", 8.5f);
        _doneStartupWarnLabel.ForeColor = SetupTheme.TextSub;
        _doneStartupWarnLabel.SetBounds(pad, S(402), innerW, S(42));
        _doneStartupWarnLabel.Visible = false;

        p.Controls.AddRange(new Control[] { checkBadge, title, sub, summary, launchCard, discordCard, _doneStartupWarnLabel });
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
            if (_doneStartupWarnLabel != null) {
                if (!string.IsNullOrEmpty(_startupWarning)) {
                    _doneStartupWarnLabel.Text = "Note: Startup could not be configured automatically (" + _startupWarning + "). You can enable it later in Preferences.";
                    _doneStartupWarnLabel.Visible = true;
                } else {
                    _doneStartupWarnLabel.Text = "";
                    _doneStartupWarnLabel.Visible = false;
                }
            }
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

    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    private static extern void SHChangeNotify(int wEventId, uint uFlags, string dwItem1, string dwItem2);

    [DllImport("shell32.dll")]
    private static extern void SHChangeNotify(int wEventId, uint uFlags, IntPtr dwItem1, IntPtr dwItem2);

    private Task RunInstall()
    {
        return RunInstall(false);
    }

    private async Task RunInstall(bool closeAfterAutoUpdate)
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
        bool launchAfter = _chkLaunch != null ? _chkLaunch.Checked : _prefLaunch;

        try {
            await Task.Run(delegate {
                InstallNative(dest, desktop, startMenu, startup, launchAfter);
            });

            _progressAnimTimer.Stop();
            _progressBar.Fraction = 1.0;
            _progressPctLabel.Text = "100%";
            _working = false;
            if (closeAfterAutoUpdate) {
                if (launchAfter) {
                    try {
                        string exe = Path.Combine(dest, "LiteWallpaper.exe");
                        Process.Start(new ProcessStartInfo(exe) { UseShellExecute = true, WorkingDirectory = dest });
                    } catch { }
                }
                Close();
                return;
            }
            SetPage(3);
        } catch (Exception error) {
            _progressAnimTimer.Stop();
            _working = false;
            SetPage(1);
            MessageBox.Show(this, error.Message, "Setup could not finish", MessageBoxButtons.OK, MessageBoxIcon.Error);
        }
    }

    private void InstallNative(string dest, bool desktopShortcut, bool startMenuShortcut, bool startupRequested, bool launchAfterInstall)
    {
        _startupWarning = "";
        SetStage(0.22, "1/4 · Verifying environment and embedded package checksums...");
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
                CloseRunningStudio();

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
                try {
                    foreach (string staleFile in Directory.GetFiles(destFull, "*.old-*")) {
                        try { File.Delete(staleFile); } catch { }
                    }
                    foreach (string legacyScript in new[] { "Install.cmd", "Install.ps1", "Uninstall.cmd", "Uninstall.ps1", "StartupTask.ps1" }) {
                        string legacyPath = Path.Combine(destFull, legacyScript);
                        if (File.Exists(legacyPath)) {
                            try { File.Delete(legacyPath); } catch { }
                        }
                    }
                } catch { }
                foreach (Dictionary<string, object> file in (IEnumerable)manifest["files"]) {
                    string name = (string)file["name"];
                    ZipArchiveEntry entry = zip.GetEntry(prefix + name);
                    if (entry == null) throw new InvalidOperationException("Payload entry missing: " + name);
                    string targetPath = Path.Combine(destFull, name);
                    for (int attempt = 0; attempt < 2; attempt++) {
                        try {
                            using (var src = entry.Open())
                            using (var dst = File.Create(targetPath)) {
                                src.CopyTo(dst);
                            }
                            break;
                        } catch (Exception ex) {
                            if (attempt == 0 && (ex is IOException || ex is UnauthorizedAccessException) && File.Exists(targetPath)) {
                                File.Move(targetPath, targetPath + ".old-" + DateTime.UtcNow.Ticks);
                                continue;
                            }
                            throw;
                        }
                    }
                    using (var check = File.OpenRead(targetPath)) {
                        if (!string.Equals(Hash(check), (string)file["sha256"], StringComparison.OrdinalIgnoreCase))
                            throw new InvalidOperationException("Extracted file checksum mismatch: " + name);
                    }
                    if (string.Equals(name, "LiteWallpaper.TaskbarTap.dll", StringComparison.OrdinalIgnoreCase)) {
                        GrantAppContainerReadExecute(targetPath);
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
                try {
                    string welcomeState = Path.Combine(storeDir, "welcome-state.json");
                    if (File.Exists(welcomeState)) File.Delete(welcomeState);
                } catch { }
                if (emptyStore) {
                    bool isWin11 = Environment.OSVersion.Version.Build >= 22000;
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

                    string tbFile = Path.Combine(storeDir, "taskbar.json");
                    if (!File.Exists(tbFile)) {
                        var tbDefault = new Dictionary<string, object>();
                        tbDefault["schema"] = 1;
                        tbDefault["enabled"] = true;
                        tbDefault["style"] = "tiles";
                        tbDefault["opacity"] = 0;
                        tbDefault["tint_rgb"] = 0;
                        tbDefault["use_accent_color"] = false;
                        tbDefault["hide_border"] = true;
                        tbDefault["floating"] = false;
                        tbDefault["margin_x"] = 14;
                        tbDefault["margin_y"] = 4;
                        tbDefault["corner_radius"] = 0;
                        tbDefault["maximized_style"] = "same";
                        tbDefault["start_menu_style"] = "same";
                        tbDefault["all_monitors"] = true;
                        tbDefault["win11_xaml_tap"] = true;
                        tbDefault["rim_intensity"] = 100;
                        tbDefault["adaptive_frost"] = true;
                        tbDefault["compact_height"] = true;
                        WriteAtomicUtf8(tbFile, new JavaScriptSerializer().Serialize(tbDefault));
                    }
                    string hudFile = Path.Combine(storeDir, "taskbar-hud.json");
                    if (!File.Exists(hudFile)) {
                        var hudDefault = new Dictionary<string, object>();
                        hudDefault["schema"] = 1;
                        hudDefault["enabled"] = true;
                        hudDefault["show_cpu"] = true;
                        hudDefault["show_ram"] = true;
                        hudDefault["show_gpu"] = true;
                        hudDefault["show_net"] = true;
                        hudDefault["show_ssd"] = false;
                        hudDefault["cpu_unit"] = "pct";
                        hudDefault["ram_unit"] = "pct";
                        hudDefault["gpu_unit"] = "pct";
                        hudDefault["net_unit"] = "bytes";
                        hudDefault["ssd_unit"] = "speed";
                        hudDefault["refresh_ms"] = 1000;
                        hudDefault["compact"] = false;
                        hudDefault["avoid_widgets"] = false;
                        hudDefault["style_preset"] = "minimal";
                        hudDefault["accent_theme"] = "mono";
                        hudDefault["show_clock"] = false;
                        hudDefault["show_battery"] = false;
                        WriteAtomicUtf8(hudFile, new JavaScriptSerializer().Serialize(hudDefault));
                    }
                    string smFile = Path.Combine(storeDir, "start-menu.json");
                    if (!File.Exists(smFile)) {
                        var smDefault = new Dictionary<string, object>();
                        smDefault["schema"] = 2;
                        smDefault["enabled"] = isWin11;
                        smDefault["style"] = "clear";
                        smDefault["opacity"] = 0;
                        smDefault["corner_radius"] = 28;
                        smDefault["size"] = "compact";
                        smDefault["hide_recommended"] = true;
                        smDefault["hide_all_apps"] = true;
                        smDefault["hide_search"] = false;
                        smDefault["hide_footer"] = false;
                        smDefault["win11_xaml_tap"] = true;
                        smDefault["float_gap"] = 0;
                        WriteAtomicUtf8(smFile, new JavaScriptSerializer().Serialize(smDefault));
                    }
                    string spFile = Path.Combine(storeDir, "shell-panels.json");
                    if (!File.Exists(spFile)) {
                        var spDefault = new Dictionary<string, object>();
                        spDefault["schema"] = 1;
                        spDefault["enabled"] = isWin11;
                        spDefault["style"] = "glass";
                        spDefault["control_center_style"] = "match";
                        spDefault["opacity"] = 100;
                        spDefault["blur_amount"] = 40;
                        spDefault["corner_radius"] = 28;
                        spDefault["tile_shape"] = "pill";
                        spDefault["style_notifications"] = true;
                        spDefault["style_control_center"] = true;
                        spDefault["style_toasts"] = true;
                        spDefault["hide_focus_section"] = true;
                        spDefault["hide_scrollbars"] = true;
                        spDefault["hide_pipspager"] = true;
                        spDefault["win11_xaml_tap"] = true;
                        WriteAtomicUtf8(spFile, new JavaScriptSerializer().Serialize(spDefault));
                    }
                    string exFile = Path.Combine(storeDir, "explorer.json");
                    if (!File.Exists(exFile)) {
                        var exDefault = new Dictionary<string, object>();
                        exDefault["schema"] = 1;
                        exDefault["enabled"] = isWin11;
                        exDefault["style"] = "clear";
                        exDefault["blur_amount"] = 16;
                        exDefault["opacity"] = 14;
                        exDefault["corner_radius"] = 20;
                        exDefault["drive_shape"] = "segmented";
                        exDefault["icon_style"] = "pill";
                        exDefault["clean_scrollbars"] = true;
                        exDefault["hide_command_dividers"] = true;
                        exDefault["compact_tabs"] = true;
                        exDefault["win11_xaml_tap"] = true;
                        WriteAtomicUtf8(exFile, new JavaScriptSerializer().Serialize(exDefault));
                    }
                    string topBarFile = Path.Combine(storeDir, "top-bar.json");
                    if (!File.Exists(topBarFile)) {
                        var tb2 = new Dictionary<string, object>();
                        tb2["schema"] = 1; tb2["enabled"] = true; tb2["mode"] = "split"; tb2["surface"] = "obsidian";
                        tb2["opacity"] = 78; tb2["all_monitors"] = false; tb2["hide_in_fullscreen"] = true;
                        tb2["show_media"] = true; tb2["media_only_when_playing"] = true; tb2["show_brightness"] = true;
                        tb2["show_volume"] = true; tb2["show_clock"] = true; tb2["clock_24h"] = true; tb2["show_battery"] = true;
                        tb2["show_notifications"] = true; tb2["show_quick_actions"] = true; tb2["height_px"] = 29;
                        tb2["mascot"] = "cat"; tb2["reactive_eyes"] = true; tb2["glow_theme"] = "violet"; tb2["scale_pct"] = 100;
                        tb2["minimal_notch"] = false; tb2["show_shelf"] = true; tb2["show_focus"] = true;
                        tb2["hover_delay_ms"] = 180; tb2["trigger_mode"] = "hover"; tb2["hotkey"] = "";
                        tb2["position"] = "top-center"; tb2["custom_x_pct"] = 50; tb2["custom_y_pct"] = 0;
                        tb2["hide_apps"] = new object[0]; tb2["reposition_apps"] = new object[0];
                        tb2["reposition_position"] = "bottom-right";
                        WriteAtomicUtf8(topBarFile, new JavaScriptSerializer().Serialize(tb2));
                    }
                    string curFile = Path.Combine(storeDir, "cursor.json");
                    if (!File.Exists(curFile)) {
                        var cur = new Dictionary<string, object>();
                        cur["schema"] = 1; cur["enabled"] = true; cur["pack"] = "sakura_petal"; cur["size_px"] = 40;
                        cur["text_size_pct"] = 75; cur["custom_dir"] = "";
                        cur["primary_rgb"] = 16777215; cur["accent_rgb"] = 3725823; cur["outline_width"] = 2;
                        cur["reactive_click_shapes"] = true; cur["click_ripple"] = true; cur["glow_pct"] = 45; cur["cursor_trail"] = false;
                        WriteAtomicUtf8(curFile, new JavaScriptSerializer().Serialize(cur));
                    }
                    string lockFile = Path.Combine(storeDir, "lock-screen.json");
                    if (!File.Exists(lockFile)) {
                        var lk = new Dictionary<string, object>();
                        lk["schema"] = 1; lk["sync_os_lock_wallpaper"] = true; lk["sync_source"] = "current";
                        lk["custom_path"] = ""; lk["custom_poster"] = ""; lk["live_standby_enabled"] = true;
                        lk["idle_minutes"] = 0; lk["hotkey"] = "Ctrl+Alt+L"; lk["lock_windows_on_wake"] = false;
                        lk["all_monitors"] = true; lk["show_clock"] = true; lk["show_date"] = true; lk["show_weather"] = true;
                        lk["show_media"] = true; lk["show_battery"] = true; lk["clock_style"] = "editorial";
                        lk["clock_24h"] = false; lk["weather_city"] = ""; lk["widget_surface"] = "clear"; lk["screensaver_mode"] = false;
                        lk["native_live_lock_enabled"] = false; lk["native_pause_on_pin"] = false; lk["fast_boot_launch"] = true;
                        WriteAtomicUtf8(lockFile, new JavaScriptSerializer().Serialize(lk));
                    }
                    string setupFile = Path.Combine(storeDir, "setup-recommendations.json");
                    if (!File.Exists(setupFile)) {
                        var sr = new Dictionary<string, object>();
                        sr["schema"] = 1; sr["completed"] = false;
                        sr["apply_taskbar"] = true; sr["apply_start_menu"] = isWin11; sr["auto_optimize_wallpapers"] = true;
                        WriteAtomicUtf8(setupFile, new JavaScriptSerializer().Serialize(sr));
                    }
                    string wgtFile = Path.Combine(storeDir, "widgets.json");
                    if (!File.Exists(wgtFile)) {
                        int workW = 1280;
                        try {
                            var scr = Screen.PrimaryScreen;
                            if (scr != null && scr.WorkingArea.Width > 0) {
                                workW = Math.Max(640, (int)Math.Round(scr.WorkingArea.Width / Math.Max(1.0f, _scale)));
                            }
                        } catch { }
                        int clockW = (int)Math.Round(340 * 1.26);
                        int clockX = Math.Max(24, (workW - clockW) / 2);
                        var w0 = new Dictionary<string, object>();
                        w0["uid"] = "mond_clock_1"; w0["kind"] = "mond_clock"; w0["x"] = clockX; w0["y"] = 28;
                        w0["scale_pct"] = 126; w0["surface"] = "clear"; w0["accent_rgb"] = 16119287;
                        w0["opacity_pct"] = 0; w0["text_mode"] = "auto"; w0["param"] = "24h";
                        w0["locked"] = false; w0["enabled"] = true; w0["monitor"] = ""; w0["visibility"] = "always"; w0["auto_snap"] = true;
                        var wgtDefault = new Dictionary<string, object>();
                        wgtDefault["schema"] = 1;
                        wgtDefault["enabled"] = true;
                        wgtDefault["global_locked"] = false;
                        wgtDefault["widgets"] = new object[] { w0 };
                        WriteAtomicUtf8(wgtFile, new JavaScriptSerializer().Serialize(wgtDefault));
                    }
                }

                SaveInstallPrefs(storeDir, destFull, startMenuShortcut, desktopShortcut, startupRequested, launchAfterInstall);

                try {
                    if (startupRequested) {
                        SetStartupTask(installedRuntime);
                    } else {
                        RemoveStartupTask(installedRuntime);
                    }
                } catch (Exception startupEx) {
                    _startupWarning = startupEx.Message;
                }

                if (wasActive && File.Exists(configFile)) {
                    try {
                        var saved = ReadManifest(configFile);
                        if (saved != null) {
                            saved["active"] = true;
                            WriteAtomicUtf8(configFile, new JavaScriptSerializer().Serialize(saved));
                        }
                    } catch { }
                }

                var installed = ReadManifest(Path.Combine(destFull, "package.json"));
                if (!string.Equals((string)installed["commit"], Commit, StringComparison.OrdinalIgnoreCase))
                    throw new InvalidOperationException("Installed build identity did not match the package.");

                bool toolsEnabled = false;
                if (!emptyStore) {
                    foreach (string toolName in new[] { "taskbar.json", "start-menu.json", "taskbar-hud.json", "shell-panels.json", "explorer.json", "top-bar.json", "widgets.json", "cursor.json", "radial-wheel.json", "lock-screen.json" }) {
                        string tp = Path.Combine(storeDir, toolName);
                        if (File.Exists(tp)) {
                            try {
                                var toolCfg = ReadManifest(tp);
                                if (toolCfg != null) {
                                    object en;
                                    if (toolCfg.TryGetValue("enabled", out en) && en is bool && (bool)en) {
                                        toolsEnabled = true;
                                        break;
                                    }
                                    if (toolName == "lock-screen.json") {
                                        object s1, s2, s3;
                                        if ((toolCfg.TryGetValue("sync_os_lock_wallpaper", out s1) && s1 is bool && (bool)s1)
                                            || (toolCfg.TryGetValue("live_standby_enabled", out s2) && s2 is bool && (bool)s2)
                                            || (toolCfg.TryGetValue("native_live_lock_enabled", out s3) && s3 is bool && (bool)s3)) {
                                            toolsEnabled = true;
                                            break;
                                        }
                                    }
                                }
                            } catch { }
                        }
                    }
                }
                // Only resume the background runtime during an upgrade when it was previously active;
                // fresh installs launch the control UI directly from the Finish step without hidden child spawns.
                if ((wasActive || toolsEnabled) && File.Exists(installedRuntime)) {
                    try {
                        var rtPsi = new ProcessStartInfo {
                            FileName = installedRuntime,
                            Arguments = "--autostart",
                            WorkingDirectory = destFull,
                            UseShellExecute = false,
                        };
                        using (Process.Start(rtPsi)) { }
                    } catch { }
                }
            }
        }
    }

    static void GrantAppContainerReadExecute(string filePath)
    {
        try {
            var security = File.GetAccessControl(filePath);
            var appContainerSid = new SecurityIdentifier("S-1-15-2-1");
            var usersSid = new SecurityIdentifier("S-1-5-32-545");
            bool hasAppContainer = false;
            bool hasUsers = false;
            foreach (FileSystemAccessRule rule in security.GetAccessRules(true, true, typeof(SecurityIdentifier))) {
                if (rule.AccessControlType != AccessControlType.Allow) continue;
                if ((rule.FileSystemRights & FileSystemRights.ReadAndExecute) != FileSystemRights.ReadAndExecute) continue;
                if (rule.IdentityReference.Equals(appContainerSid)) hasAppContainer = true;
                if (rule.IdentityReference.Equals(usersSid)) hasUsers = true;
            }
            if (hasAppContainer && hasUsers) return;
            if (!hasAppContainer) {
                security.AddAccessRule(new FileSystemAccessRule(
                    appContainerSid,
                    FileSystemRights.ReadAndExecute,
                    AccessControlType.Allow));
            }
            if (!hasUsers) {
                security.AddAccessRule(new FileSystemAccessRule(
                    usersSid,
                    FileSystemRights.ReadAndExecute,
                    AccessControlType.Allow));
            }
            File.SetAccessControl(filePath, security);
        } catch { }
    }

    static void VerifyRealDirectory(string path)
    {
        if (!Directory.Exists(path)) return;
        var info = new DirectoryInfo(path);
        if ((info.Attributes & FileAttributes.ReparsePoint) != 0) {
            throw new IOException("Redirected directory detected; choose a standard local directory: " + path);
        }
        VerifyWritableDirectory(path);
    }

    static void VerifyWritableDirectory(string path)
    {
        Directory.CreateDirectory(path);
        string probe = Path.Combine(path, ".lite-install-write-" + Guid.NewGuid().ToString("N"));
        try {
            File.WriteAllText(probe, "");
        } finally {
            try { if (File.Exists(probe)) File.Delete(probe); } catch { }
        }
    }

    static void CloseRunningStudio()
    {
        var uiProcs = Process.GetProcessesByName("LiteWallpaper");
        if (uiProcs.Length == 0) return;
        try {
            foreach (var p in uiProcs) {
                try {
                    if (!p.HasExited) {
                        p.CloseMainWindow();
                    }
                } catch { }
            }
            var deadline = DateTime.UtcNow.AddMilliseconds(5000);
            foreach (var p in uiProcs) {
                try {
                    while (!p.HasExited) {
                        int remain = (int)(deadline - DateTime.UtcNow).TotalMilliseconds;
                        if (remain <= 0 || !p.WaitForExit(Math.Min(remain, 250))) {
                            if (DateTime.UtcNow >= deadline) {
                                throw new InvalidOperationException("Close the Lite Wallpaper window, then run Setup again.");
                            }
                        }
                    }
                } catch (InvalidOperationException) {
                    throw;
                } catch { }
            }
        } finally {
            foreach (var p in uiProcs) {
                try { p.Dispose(); } catch { }
            }
        }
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
            key.SetValue("UninstallString", "\"" + installedUi + "\" --uninstall", RegistryValueKind.String);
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

    static int RunRuntimeStartupCommand(string runtimePath, string argument, out string stdout, out string stderr)
    {
        stdout = "";
        stderr = "";
        var psi = new ProcessStartInfo(runtimePath, argument);
        psi.UseShellExecute = false;
        psi.RedirectStandardOutput = true;
        psi.RedirectStandardError = true;
        psi.WorkingDirectory = Path.GetDirectoryName(runtimePath);
        using (var proc = Process.Start(psi)) {
            if (proc == null) throw new InvalidOperationException("Could not start LiteWallpaper.Runtime.exe.");
            var errTask = Task.Run(() => proc.StandardError.ReadToEnd());
            stdout = proc.StandardOutput.ReadToEnd();
            if (!proc.WaitForExit(15000)) {
                try { proc.Kill(); } catch { }
                try { errTask.Wait(1000); } catch { }
                throw new InvalidOperationException("Startup configuration timed out.");
            }
            stderr = errTask.Wait(2000) ? errTask.Result : "";
            return proc.ExitCode;
        }
    }

    static void SetStartupTask(string runtimePath)
    {
        string path = Path.GetFullPath(runtimePath);
        if (!File.Exists(path) || path.StartsWith(@"\\") || path.Contains("\""))
            throw new InvalidOperationException("Local installed runtime path required.");
        string stdout;
        string stderr;
        int code = RunRuntimeStartupCommand(path, "--register-startup", out stdout, out stderr);
        if (code != 0) {
            string detail = !string.IsNullOrEmpty(stderr) ? stderr.Trim() : stdout.Trim();
            throw new InvalidOperationException(string.IsNullOrEmpty(detail) ? "Could not register logon startup task." : detail);
        }
    }

    static void RemoveStartupTask(string runtimePath)
    {
        string path = Path.GetFullPath(runtimePath);
        if (!File.Exists(path)) return;
        string stdout;
        string stderr;
        int code = RunRuntimeStartupCommand(path, "--unregister-startup", out stdout, out stderr);
        if (code != 0) {
            string detail = !string.IsNullOrEmpty(stderr) ? stderr.Trim() : stdout.Trim();
            throw new InvalidOperationException(string.IsNullOrEmpty(detail) ? "Could not remove logon startup task." : detail);
        }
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

    static string InstallPrefsPath()
    {
        return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "LiteWallpaper", "install-prefs.json");
    }

    private void LoadInstallPrefs()
    {
        _hasPriorPrefs = false;
        _prefStartMenu = true;
        _prefDesktop = true;
        bool fresh = string.IsNullOrEmpty(_priorInstallPath) && !HasUserStore();
        _prefStartup = fresh || IsStartupRegistered();
        _prefLaunch = true;
        _selectedDestination = _priorInstallPath;

        string prefsFile = InstallPrefsPath();
        if (File.Exists(prefsFile)) {
            try {
                var obj = ReadManifest(prefsFile);
                if (obj != null) {
                    _hasPriorPrefs = true;
                    object v;
                    if (obj.TryGetValue("install_dir", out v) && v is string && !string.IsNullOrWhiteSpace((string)v)) {
                        _selectedDestination = ((string)v).Trim();
                    }
                    if (obj.TryGetValue("start_menu_shortcut", out v) && v is bool) _prefStartMenu = (bool)v;
                    if (obj.TryGetValue("desktop_shortcut", out v) && v is bool) _prefDesktop = (bool)v;
                    if (obj.TryGetValue("startup_on_logon", out v) && v is bool) _prefStartup = (bool)v;
                    if (obj.TryGetValue("launch_after_install", out v) && v is bool) _prefLaunch = (bool)v;
                    return;
                }
            } catch { }
        }
        if (!string.IsNullOrEmpty(_priorInstallPath)) {
            string programsLnk = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs), "Lite Wallpaper.lnk");
            string desktopLnk = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), "Lite Wallpaper.lnk");
            _prefStartMenu = File.Exists(programsLnk);
            _prefDesktop = File.Exists(desktopLnk);
        }
    }

    static void SaveInstallPrefs(string storeDir, string installDir, bool startMenu, bool desktop, bool startup, bool launchAfter)
    {
        try {
            Directory.CreateDirectory(storeDir);
            var obj = new Dictionary<string, object>();
            obj["schema"] = 1;
            obj["install_dir"] = installDir;
            obj["start_menu_shortcut"] = startMenu;
            obj["desktop_shortcut"] = desktop;
            obj["startup_on_logon"] = startup;
            obj["launch_after_install"] = launchAfter;
            WriteAtomicUtf8(Path.Combine(storeDir, "install-prefs.json"), new JavaScriptSerializer().Serialize(obj));
        } catch { }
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
        string dir = ReadRegisteredInstallPath();
        if (string.IsNullOrEmpty(dir)) {
            dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Programs", "LiteWallpaper");
        }
        string runtimeExe = Path.Combine(dir, "LiteWallpaper.Runtime.exe");
        if (!File.Exists(runtimeExe)) return false;
        try {
            string stdout;
            string stderr;
            int code = RunRuntimeStartupCommand(runtimeExe, "--query-startup", out stdout, out stderr);
            string compact = !string.IsNullOrEmpty(stdout) ? stdout.Replace(" ", "") : "";
            if (compact.IndexOf("\"enabled\":true", StringComparison.OrdinalIgnoreCase) >= 0) return true;
            if (compact.IndexOf("\"enabled\":false", StringComparison.OrdinalIgnoreCase) >= 0) return false;
            string combined = ((stdout ?? "") + "\n" + (stderr ?? "")).Replace(" ", "");
            if (code != 0 && combined.IndexOf("unknowncommand", StringComparison.OrdinalIgnoreCase) >= 0) return true;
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
