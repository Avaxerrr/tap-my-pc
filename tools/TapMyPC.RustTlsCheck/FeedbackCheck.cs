using System.Runtime.InteropServices;
using System.Text;
internal static class FeedbackCheck
{
    private delegate bool WindowCallback(nint window, nint parameter);
    [DllImport("user32.dll")] private static extern bool EnumWindows(WindowCallback callback, nint parameter);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(nint window, out uint process);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowText(nint window, StringBuilder text, int length);
    [DllImport("user32.dll")] private static extern nint GetDlgItem(nint window, int id);
    [DllImport("user32.dll")] private static extern nint GetForegroundWindow();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern nint SendMessage(nint window, uint message, nint wparam, nint lparam);
    [StructLayout(LayoutKind.Sequential)] private struct Rectangle { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] private struct BitmapHeader { public uint Size; public int Width, Height; public ushort Planes, BitCount; public uint Compression, ImageSize; public int X, Y; public uint Used, Important; }
    [DllImport("user32.dll")] private static extern bool GetWindowRect(nint window, out Rectangle rectangle);
    [DllImport("user32.dll")] private static extern nint GetDC(nint window);
    [DllImport("user32.dll")] private static extern int ReleaseDC(nint window, nint dc);
    [DllImport("user32.dll")] private static extern bool PrintWindow(nint window, nint dc, uint flags);
    [DllImport("user32.dll")] private static extern bool ShowWindow(nint window, int show);
    [DllImport("user32.dll")] private static extern bool SetWindowPos(nint window, nint after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] private static extern bool RedrawWindow(nint window, nint rectangle, nint region, uint flags);
    [DllImport("user32.dll")] private static extern nint SetThreadDpiAwarenessContext(nint context);
    private sealed class CaptureDpi : IDisposable {
        private readonly nint previous = SetThreadDpiAwarenessContext(-4 /* per-monitor v2 */);
        public void Dispose() { if (previous != 0) SetThreadDpiAwarenessContext(previous); }
    }
    [DllImport("gdi32.dll")] private static extern nint CreateCompatibleDC(nint dc);
    [DllImport("gdi32.dll")] private static extern nint CreateCompatibleBitmap(nint dc, int width, int height);
    [DllImport("gdi32.dll")] private static extern nint SelectObject(nint dc, nint value);
    [DllImport("gdi32.dll")] private static extern bool DeleteObject(nint value);
    [DllImport("gdi32.dll")] private static extern bool DeleteDC(nint dc);
    [DllImport("gdi32.dll")] private static extern int GetDIBits(nint dc, nint bitmap, uint start, uint lines, byte[] bits, ref BitmapHeader info, uint usage);
    public static nint Find(int process, string name = "TapMyPC power countdown")
    {
        nint result = 0;
        EnumWindows((window, _) => {
            GetWindowThreadProcessId(window, out var owner);
            if (owner != process) return true;
            var title = new StringBuilder(256); GetWindowText(window, title, title.Capacity);
            if (title.ToString() != name) return true;
            result = window; return false;
        }, 0);
        return result;
    }
    public static void Cancel(nint window)
    {
        Capture(window);
        if (SendMessage(window, 0x0021 /* WM_MOUSEACTIVATE */, 0, 0) != 3 /* MA_NOACTIVATE */) throw new Exception("Countdown can activate the foreground.");
        var button = GetDlgItem(window, 1);
        if (button == 0) throw new Exception("Native cancel button missing.");
        var foreground = GetForegroundWindow();
        SendMessage(button, 0x00F5 /* BM_CLICK */, 0, 0);
        if (GetForegroundWindow() != foreground) throw new Exception("Countdown cancellation stole focus.");
    }
    public static void Notice(nint window) {
        if (SendMessage(window, 0x0021, 0, 0) != 3) throw new Exception("Notification can activate the foreground.");
        Capture(window);
    }
    private static void Capture(nint window)
    {
        var output = Environment.GetEnvironmentVariable("TAPMYPC_RUST_FIXTURE_SCREENSHOTS");
        if (string.IsNullOrWhiteSpace(output)) return;
        using var dpi = new CaptureDpi();
        if (!GetWindowRect(window, out var rectangle)) throw new Exception("Countdown render bounds unavailable.");
        var width = rectangle.Right - rectangle.Left; var height = rectangle.Bottom - rectangle.Top;
        if (width is < 1 or > 4096 || height is < 1 or > 4096) throw new Exception("Invalid countdown render dimensions.");
        var source = GetDC(window); var memory = CreateCompatibleDC(source); var bitmap = CreateCompatibleBitmap(source, width, height);
        var previous = SelectObject(memory, bitmap);
        var foreground = GetForegroundWindow();
        byte[] pixels;
        try {
            // Render off-screen without activating or exposing this fixture on the desktop.
            SetWindowPos(window, 0, -32000, -32000, 0, 0, 0x15 /* no size/z-order/activation */);
            ShowWindow(window, 4 /* SW_SHOWNOACTIVATE */);
            RedrawWindow(window, 0, 0, 0x185 /* invalidate/erase/children/update now */);
            if (!PrintWindow(window, memory, 2)) throw new Exception("Off-screen countdown rendering failed.");
            SelectObject(memory, previous);
            pixels = new byte[width * height * 4];
            var header = new BitmapHeader { Size = 40, Width = width, Height = -height, Planes = 1, BitCount = 32 };
            if (GetDIBits(memory, bitmap, 0, (uint)height, pixels, ref header, 0) != height) throw new Exception("Countdown pixels unavailable.");
        } finally { ShowWindow(window, 0); SetWindowPos(window, 0, rectangle.Left, rectangle.Top, 0, 0, 0x15); SelectObject(memory, previous); DeleteObject(bitmap); DeleteDC(memory); ReleaseDC(window, source); }
        if (GetForegroundWindow() != foreground) throw new Exception("Off-screen capture activated the foreground.");
        using var encoded = new MemoryStream();
        using (var compressed = new System.IO.Compression.ZLibStream(encoded, System.IO.Compression.CompressionLevel.Fastest, leaveOpen: true)) {
            for (var y = 0; y < height; y++) {
                compressed.WriteByte(0);
                for (var x = 0; x < width; x++) { var offset = (y * width + x) * 4; compressed.WriteByte(pixels[offset + 2]); compressed.WriteByte(pixels[offset + 1]); compressed.WriteByte(pixels[offset]); compressed.WriteByte(255); }
            }
        }
        Directory.CreateDirectory(output);
        var path = Path.Combine(output, "countdown-" + Guid.NewGuid().ToString("N") + ".png");
        using var file = File.Create(path); file.Write(new byte[] { 137, 80, 78, 71, 13, 10, 26, 10 });
        var dimensions = new byte[13]; System.Buffers.Binary.BinaryPrimitives.WriteInt32BigEndian(dimensions, width); System.Buffers.Binary.BinaryPrimitives.WriteInt32BigEndian(dimensions.AsSpan(4), height); dimensions[8] = 8; dimensions[9] = 6;
        Chunk("IHDR", dimensions); Chunk("IDAT", encoded.ToArray()); Chunk("IEND", Array.Empty<byte>());
        Console.WriteLine("Saved hidden native countdown render: " + path);
        void Chunk(string name, byte[] data) {
            Span<byte> number = stackalloc byte[4]; System.Buffers.Binary.BinaryPrimitives.WriteInt32BigEndian(number, data.Length); file.Write(number);
            var type = Encoding.ASCII.GetBytes(name); file.Write(type); file.Write(data);
            var crc = uint.MaxValue;
            foreach (var value in type.Concat(data)) { crc ^= value; for (var bit = 0; bit < 8; bit++) crc = (crc >> 1) ^ ((crc & 1) != 0 ? 0xEDB88320u : 0); }
            System.Buffers.Binary.BinaryPrimitives.WriteUInt32BigEndian(number, ~crc); file.Write(number);
        }
    }
}
