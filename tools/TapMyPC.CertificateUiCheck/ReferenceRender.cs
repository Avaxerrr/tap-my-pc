using System.IO;
using System.Reflection;
using System.Windows;
using System.Windows.Controls.Primitives;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using TapMyPC.Desktop;
using TapMyPC.Desktop.Features.Settings;
using TapMyPC.Windows.Settings;

// Presentation-only reference: no SettingsViewModel, listeners, keys or Windows operations.
internal static class ReferenceRender
{
    public static async Task Run()
    {
        var window = new MainWindow { Left = -10000, Top = -10000, ShowActivated = false, ShowInTaskbar = false };
        var appearance = new AppearanceViewModel(new LocalSettings(Path.Combine(Path.GetTempPath(), "TapMyPC-render-unused")));
        typeof(AppearanceViewModel).GetField("theme", BindingFlags.Instance | BindingFlags.NonPublic)!.SetValue(appearance, "Plum");
        typeof(AppearanceViewModel).GetField("accent", BindingFlags.Instance | BindingFlags.NonPublic)!.SetValue(appearance, "Amber");
        typeof(AppearanceViewModel).GetMethod("Apply", BindingFlags.Static | BindingFlags.NonPublic)!.Invoke(null, [window.Resources, appearance]);
        window.DataContext = new ReferenceState {
            AppHeading = "TAPMYPC   v0.20.0 (build 58)", HasConnectedClients = false,
            HostStatus = "No phone connected", ConnectedClients = Array.Empty<object>(),
            NetworkSummary = "Local network ready · Wi-Fi · Private · https://192.0.2.10:45831",
            TailscaleConnectionSummary = "Tailscale ready · https://100.100.1.2:45831",
            BluetoothConnectionSummary = "Bluetooth ready · secondary connection",
            Message = "Ready. Automatic on your phone tries local network, Tailscale, then Bluetooth.",
            HostButtonText = "Stop connections", HasPending = false, StartupEnabled = false, ShowNotifications = true,
            RemoteDesktop = new { DashboardStatus = "Ready · No viewer", DashboardAction = "Settings", HasViewer = false },
            Appearance = appearance, Activity = Array.Empty<object>(), Devices = Array.Empty<object>()
        };
        window.Show();
        await Task.Delay(400);
        var directory = Path.Combine(Environment.CurrentDirectory, "artifacts/migration/ui-parity");
        Directory.CreateDirectory(directory);
        void Capture(string name) {
            window.UpdateLayout();
            var bitmap = new RenderTargetBitmap(850, 800, 120, 120, PixelFormats.Pbgra32);
            bitmap.Render(window);
            var encoder = new PngBitmapEncoder(); encoder.Frames.Add(BitmapFrame.Create(bitmap));
            using var output = File.Create(Path.Combine(directory, name + ".png")); encoder.Save(output);
        }
        Capture("csharp-dashboard");
        ((ToggleButton)window.FindName("SettingsDrawerToggle")).IsChecked = true;
        await Task.Delay(400); Capture("csharp-configure");
        ((ToggleButton)window.FindName("ActivityDrawerToggle")).IsChecked = true;
        await Task.Delay(400); Capture("csharp-activity");
        ((ToggleButton)window.FindName("SettingsDrawerToggle")).IsChecked = true;
        await Task.Delay(400);
        var about=(AboutView)window.FindName("AboutPage");
        typeof(AboutView).GetMethod("Prepare",BindingFlags.Instance|BindingFlags.NonPublic)!.Invoke(about,["0.20.0 (build 58)"]);
        ((UIElement)window.FindName("ConfigureContent")).Visibility=Visibility.Hidden;
        about.Visibility=Visibility.Visible;
        await Task.Delay(100);Capture("csharp-about");
        window.Hide();
    }
}

public sealed class ReferenceState {
    public string AppHeading {get;set;}="";
    public bool HasConnectedClients {get;set;}
    public string HostStatus {get;set;}="";
    public object[] ConnectedClients {get;set;}=[];
    public string NetworkSummary {get;set;}="";
    public string TailscaleConnectionSummary {get;set;}="";
    public string BluetoothConnectionSummary {get;set;}="";
    public string Message {get;set;}="";
    public string HostButtonText {get;set;}="";
    public bool HasPending {get;set;}
    public bool StartupEnabled {get;set;}
    public bool ShowNotifications {get;set;}
    public object RemoteDesktop {get;set;}=null!;
    public object Appearance {get;set;}=null!;
    public object[] Activity {get;set;}=[];
    public object[] Devices {get;set;}=[];
}
