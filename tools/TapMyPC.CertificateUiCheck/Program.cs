using System.IO;
using System.Net;
using System.Net.Http;
using System.Net.Sockets;
using System.Security.Cryptography.X509Certificates;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using TapMyPC.Core.Devices;
using TapMyPC.Core.Timers;
using TapMyPC.Desktop;
using TapMyPC.Desktop.Features.Settings;
using TapMyPC.Windows.Settings;

internal static class Program
{
    [STAThread]
    private static void Main()
    {
        var app = new Application();
        app.Dispatcher.InvokeAsync(async () => {
            try { if (Environment.GetCommandLineArgs().Contains("--render-reference")) await ReferenceRender.Run(); else await Run(); app.Shutdown(0); }
            catch (Exception ex) { Console.Error.WriteLine(ex); app.Shutdown(1); }
        });
        app.Run();
    }
    private static void Check(bool condition, string description) {
        if (!condition) throw new InvalidOperationException(description);
    }
    private static IEnumerable<T> Descendants<T>(DependencyObject parent) where T : DependencyObject
    {
        for (var i = 0; i < VisualTreeHelper.GetChildrenCount(parent); i++) {
            var child = VisualTreeHelper.GetChild(parent, i);
            if (child is T found) yield return found;
            foreach (var nested in Descendants<T>(child)) yield return nested;
        }
    }

    private static void Capture(Window window, string fileName)
    {
        window.UpdateLayout();
        var bitmap = new RenderTargetBitmap((int)window.ActualWidth, (int)window.ActualHeight, 96, 96, PixelFormats.Pbgra32);
        bitmap.Render(window);
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(bitmap));
        Directory.CreateDirectory("artifacts/certificate-ui-check");
        using var output = File.Create(Path.Combine("artifacts/certificate-ui-check", fileName));
        encoder.Save(output);
    }

    private static void CheckConnectionCard(MainWindow window, params (string Name, string Route, string BorderKey)[] remotes)
    {
        window.UpdateLayout();
        var card = (Border)window.FindName("HeroCard");
        var idleBadge = (ContentControl)window.FindName("ConnectionStatusBadge");
        var phones = (ItemsControl)window.FindName("ConnectedPhones");
        var transportBadge = (Style)window.Resources["TransportBadge"];
        var badges = Descendants<ContentControl>(phones).Where(control => control.Style == transportBadge).ToArray();
        Check(Equals(card.BorderBrush, window.Resources["AccentBorder"]), "Connection card follows the theme accent");
        Check(badges.Length == remotes.Length, "Each connected phone has one route badge");
        Check(idleBadge.IsVisible == (remotes.Length == 0), "The idle badge only appears with no active phone");
        Check(Equals(idleBadge.Content, "No phone connected"), "The idle badge displays its listening state");
        for (var i = 0; i < remotes.Length; i++)
        {
            var (name, route, badgeBorderKey) = remotes[i];
            Check(badges[i].IsVisible && Equals(badges[i].Content, route), $"Visible {route} badge for {name}");
            Check(Equals(badges[i].BorderBrush, window.Resources[badgeBorderKey]), $"Transport color for {name}");
            Check(Descendants<TextBlock>(phones).Any(text => text.IsVisible && text.Text == name), $"Visible heading for {name}");
        }
        Check(Equals(Descendants<Button>(card).Single().Background, window.Resources["AccentBlue"]), "The host button follows the theme accent");
    }

    private static async Task Run()
    {
        await RunPublicPairingScenario();
        if (!Environment.GetCommandLineArgs().Contains("--window-only")) await RunDualNetworkScenario();
        var directory = Path.Combine(Path.GetTempPath(), "TapMyPC-cert-ui-" + Guid.NewGuid().ToString("N"));
        var settings = new LocalSettings(directory);
        using var initial = HostCertificate.CreateNew(IPAddress.Loopback);
        var owned = new List<string> { initial.Thumbprint };
        settings.SaveIdentity(new(initial.Thumbprint));
        var portProbe = new TcpListener(IPAddress.Loopback, 0); portProbe.Start();
        var port = ((IPEndPoint)portProbe.LocalEndpoint).Port; portProbe.Stop();
        settings.SaveHost(new("127.0.0.1", port));
        var pairing = new PairingService(settings, TimeProvider.System);
        var oldToken = pairing.Pair(pairing.OpenPairing().Code, "UI test phone");
        var device = new SimulatedDevice();
        using var scheduler = new PowerScheduler(device, TimeProvider.System);
        var pending = scheduler.Schedule(PowerAction.Sleep, 1800);
        var vm = new SettingsViewModel(device, settings, pairing, scheduler, enableBluetoothTransport: Environment.GetCommandLineArgs().Contains("--bluetooth"));
        var window = new MainWindow { DataContext = vm, Left = -10000, Top = -10000, ShowActivated = false, ShowInTaskbar = false };
        try {
            window.Show();
            await vm.InitializeAsync();
            Check(vm.IsHosting, "Initial test listener");
            CheckConnectionCard(window);
            Capture(window, "connection-idle.png");
            ((System.Windows.Controls.Primitives.ToggleButton)window.FindName("SettingsDrawerToggle")).IsChecked = true;
            await Task.Delay(350);
            Capture(window, "remote-access.png");
            ((System.Windows.Controls.Primitives.ToggleButton)window.FindName("PairDrawerToggle")).IsChecked = true;
            await Task.Delay(350);
            window.UpdateLayout();
            var manual = Descendants<Expander>(window).Single(e => Equals(e.Header, "Manual pairing"));
            manual.IsExpanded = true;
            window.UpdateLayout();
            Check(Descendants<TextBox>(manual).Any(t =>
                System.Windows.Automation.AutomationProperties.GetName(t) == "Manual pairing certificate fingerprint" &&
                t.Text == vm.Fingerprint), "Manual pairing exposes current fingerprint");
            Check(Descendants<Button>(manual).Any(b => Equals(b.Content, "Copy fingerprint")),
                "Fingerprint has a copy action");
            manual.BringIntoView();
            await Task.Delay(150);
            Capture(window, "manual-pairing.png");
            ((System.Windows.Controls.Primitives.ToggleButton)window.FindName("SettingsDrawerToggle")).IsChecked = true;
            vm.EnableVerbose.Execute(null);
            var openLog = typeof(MainWindow).GetMethod("OpenDiagnostics_Click",
                System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic)!;
            openLog.Invoke(window, [window, new RoutedEventArgs()]);
            openLog.Invoke(window, [window, new RoutedEventArgs()]);
            Check(window.IsEnabled && window.OwnedWindows.Cast<Window>().Count(w =>
                w is TapMyPC.Desktop.Presentation.ConnectionDiagnosticsWindow) == 1,
                "Diagnostics permits main window interaction and reuses one window");
            window.OwnedWindows.Cast<Window>().Single(w =>
                w is TapMyPC.Desktop.Presentation.ConnectionDiagnosticsWindow).Close();
            var logWindow = new TapMyPC.Desktop.Presentation.ConnectionDiagnosticsWindow { DataContext = vm,
                Left = -10000, Top = -10000, ShowActivated = false, ShowInTaskbar = false };
            foreach (var resource in window.Resources.MergedDictionaries) logWindow.Resources.MergedDictionaries.Add(resource);
            foreach (var key in window.Resources.Keys) logWindow.Resources[key] = window.Resources[key];
            logWindow.Show();
            await Task.Delay(150);
            Check(Descendants<TextBlock>(logWindow).Any(t => t.IsVisible && t.Text == vm.VerboseStatus),
                "Active status is visible inside diagnostics");
            var fixtureDiagnostics = (TapMyPC.Windows.Settings.ConnectionDiagnostics)typeof(SettingsViewModel)
                .GetField("diagnostics", System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic)!.GetValue(vm)!;
            fixtureDiagnostics.Record("Live fixture event");
            await Task.Delay(1200);
            Check(vm.DiagnosticsPreview.Contains("Live fixture event"), "Log updates without Refresh");
            var logText = (TextBox)logWindow.FindName("Events");
            logText.Select(0, 4);
            fixtureDiagnostics.Record("Held while copying");
            await Task.Delay(1200);
            Check(!vm.DiagnosticsPreview.Contains("Held while copying"), "Live logging preserves selected text");
            logText.Select(0, 0);
            await Task.Delay(1200);
            Check(vm.DiagnosticsPreview.Contains("Held while copying"), "Live logging resumes after reading");
            Capture(logWindow, "connection-diagnostics.png");
            logWindow.Close();
            Check(vm.VerboseActive && vm.VerboseStatus.StartsWith("Active until") &&
                vm.DiagnosticsPreview.Contains("Verbose logging enabled"), "Immediate verbose feedback");
            vm.ClearDiagnostics.Execute(null);
            Check(vm.VerboseActive && vm.DiagnosticsPreview == "No connection events recorded." &&
                vm.DiagnosticsFeedback.StartsWith("Logs cleared"), "Clear removes history and preserves verbose mode");
            vm.EnableVerbose.Execute(null);
            Check(!vm.VerboseActive && vm.DiagnosticsPreview.Contains("Verbose logging stopped"), "Stop verbose logging");
            ((System.Windows.Controls.Primitives.ToggleButton)window.FindName("SettingsDrawerToggle")).IsChecked = false;
            await Task.Delay(350);
            pairing.Authorize(oldToken, RemoteTransport.Bluetooth, "POCO test phone");
            await Task.Delay(1100);
            Check(vm.ConnectionSummary == "POCO test phone · Bluetooth", "Active phone name and actual Bluetooth transport");
            CheckConnectionCard(window, ("POCO test phone", "Bluetooth", "BluetoothBorder"));
            Capture(window, "connection-bluetooth.png");
            vm.SelectedDevice = vm.Devices.Single(); vm.DeviceName = "My test phone"; vm.RenameDevice.Execute(null);
            Check(pairing.Clients.Single().Name == "My test phone", "Paired phone rename command");
            pairing.Authorize(oldToken, RemoteTransport.WiFi, "OS-reported name");
            await Task.Delay(1100);
            Check(vm.ConnectionSummary == "My test phone · Local network", "Custom name and switched Wi-Fi transport");
            vm.Appearance.Accent = "Amber";
            CheckConnectionCard(window, ("My test phone", "Local network", "WiFiBorder"));
            var notifications = Descendants<CheckBox>(window).First(checkBox =>
                System.Windows.Automation.AutomationProperties.GetName(checkBox) == "Show command notifications");
            Check(notifications.IsChecked == true, "Notification toggle is enabled in the fixture");
            var toggleTrack = (Border)notifications.Template.FindName("Track", notifications);
            var toggleThumb = (System.Windows.Shapes.Ellipse)notifications.Template.FindName("Thumb", notifications);
            Check(Equals(toggleTrack.Background, window.Resources["AccentBlue"]) &&
                Equals(toggleThumb.Fill, window.Resources["AccentForeground"]), "Enabled preferences switch tracks and thumbs follow the theme");
            Capture(window, "connection-wifi.png");
            pairing.Authorize(oldToken, RemoteTransport.Tailscale);
            await Task.Delay(1100);
            CheckConnectionCard(window, ("My test phone", "Tailscale", "TailscaleBorder"));
            Capture(window, "connection-tailscale.png");
            var secondToken = pairing.Pair(pairing.OpenPairing().Code, "Second test phone");
            pairing.Authorize(secondToken, RemoteTransport.Bluetooth);
            await Task.Delay(1100);
            CheckConnectionCard(window, ("My test phone", "Tailscale", "TailscaleBorder"),
                ("Second test phone", "Bluetooth", "BluetoothBorder"));
            Capture(window, "connection-mixed.png");
            pairing.ClearPresence();
            await Task.Delay(1100);
            CheckConnectionCard(window);
            vm.Appearance.Accent = "Blue";
            Console.WriteLine("PASS: idle, Bluetooth, Wi-Fi, Tailscale and mixed connection card states.");
            if (Environment.GetCommandLineArgs().Contains("--bluetooth")) Check(vm.BluetoothConnectionSummary.StartsWith("Bluetooth ready"), "Bluetooth transport starts with global connections");
            vm.RequestIdentityReset.Execute(null);
            Check(vm.IdentityResetRequested, "Reset confirmation opens");
            vm.CancelIdentityReset.Execute(null);
            Check(!vm.IdentityResetRequested && settings.ReadIdentity()!.CertificateThumbprint == initial.Thumbprint &&
                pairing.Authorize(oldToken), "Cancel preserves identity and authorization");
            vm.RequestIdentityReset.Execute(null);
            ((System.Windows.Controls.Primitives.ToggleButton)window.FindName("SettingsDrawerToggle")).IsChecked = true;
            await Task.Delay(350);
            var advanced = Descendants<Expander>(window).Single(e => e.Header?.ToString() == "Advanced");
            advanced.IsExpanded = true; window.UpdateLayout();
            Descendants<Expander>(window).Single(e => Equals(e.Header, "Connection identity")).IsExpanded = true;
            window.UpdateLayout();
            var confirm = Descendants<Button>(window).Single(b => b.Content?.ToString() == "Reset and revoke all phones");
            confirm.BringIntoView(); await Task.Delay(100); window.UpdateLayout();
            Check(confirm.IsVisible, "Reset confirmation is visible");
            Capture(window, "confirmation.png");
            vm.ConfirmIdentityReset.Execute(null);
            for (var attempt = 0; attempt < 100 && !vm.ConfirmIdentityReset.CanExecute(null); attempt++) await Task.Delay(50);
            owned.Add(settings.ReadIdentity()!.CertificateThumbprint);
            Check(vm.ConfirmIdentityReset.CanExecute(null) && !vm.IdentityResetRequested, "Reset completes");
            Check(vm.IsHosting && vm.HasPairingQr, "Reset restarts host with a fresh QR");
            if (Environment.GetCommandLineArgs().Contains("--bluetooth")) Check(vm.BluetoothConnectionSummary.StartsWith("Bluetooth ready"), "Bluetooth restarts after identity reset");
            Check(!pairing.Authorize(oldToken), "Reset revokes previous phone");
            Check(settings.ReadIdentity()!.CertificateThumbprint != initial.Thumbprint, "Replacement identity is saved");
            Check(scheduler.State.Pending?.Id == pending.Id, "Pending timer is preserved");
            vm.ToggleHost.Execute(null);
            for (var attempt = 0; attempt < 100 && !vm.ToggleHost.CanExecute(null); attempt++) await Task.Delay(50);
            Check(!vm.IsHosting && !settings.ReadHost().ConnectionsEnabled, "Pause is persisted");
            vm.RequestIdentityReset.Execute(null); vm.ConfirmIdentityReset.Execute(null);
            for (var attempt = 0; attempt < 100 && !vm.ConfirmIdentityReset.CanExecute(null); attempt++) await Task.Delay(50);
            owned.Add(settings.ReadIdentity()!.CertificateThumbprint);
            Check(!vm.IsHosting && !settings.ReadHost().ConnectionsEnabled && !vm.HasPairingQr,
                "Offline reset retains pause without exposing a listener or QR");
            Check(scheduler.State.Pending?.Id == pending.Id, "Offline recovery preserves timer");
            vm.ToggleHost.Execute(null);
            for (var attempt = 0; attempt < 100 && !vm.ToggleHost.CanExecute(null); attempt++) await Task.Delay(50);
            Check(vm.IsHosting && !vm.HasPairingQr, "Resume does not automatically reopen consumed enrollment");
            vm.OpenPairing.Execute(null);
            Check(vm.HasPairingQr, "Explicit local action opens a new QR");
            if (Environment.GetCommandLineArgs().Contains("--bluetooth")) Check(vm.BluetoothConnectionSummary.StartsWith("Bluetooth ready"), "Bluetooth resumes after pause");
            for (var attempt = 0; attempt < 5; attempt++)
            {
                try { pairing.PairQr("wrong", "Attempt"); }
                catch (UnauthorizedAccessException) { }
            }
            await vm.InitializeAsync();
            await vm.InitializeAsync();
            Check(!pairing.IsPairingOpen && !vm.HasPairingQr, "Repeated reconciliation cannot reopen locked pairing");
            vm.OpenPairing.Execute(null);
            Check(!pairing.IsPairingOpen && vm.Message.Contains("Too many pairing attempts"),
                "Local retry reports cooldown without crashing");
            Check(vm.PairingCode == "— — — — — —", "Closed pairing does not display a stale manual code");
            Console.WriteLine("PASS: WPF cancel/confirm, active and paused recovery, listener restart, fresh QR, revocation, and pending timer preservation.");
        }
        finally {
            var saved = settings.ReadIdentity();
            if (saved is not null) owned.Add(saved.CertificateThumbprint);
            await vm.ShutdownAsync(); window.Hide();
            using var store = new X509Store(StoreName.My, StoreLocation.CurrentUser); store.Open(OpenFlags.ReadWrite);
            foreach (var cert in store.Certificates.Cast<X509Certificate2>().Where(c => owned.Contains(c.Thumbprint)))
                { using (cert) store.Remove(cert); }
            if (Directory.Exists(directory)) Directory.Delete(directory, true);
        }
    }
    private static async Task RunPublicPairingScenario()
    {
        var directory = Path.Combine(Path.GetTempPath(), "TapMyPC-public-ui-" + Guid.NewGuid().ToString("N"));
        var settings = new LocalSettings(directory, directory);
        var probe = new TcpListener(IPAddress.Loopback, 0);
        probe.Start();
        var port = ((IPEndPoint)probe.LocalEndpoint).Port;
        probe.Stop();
        settings.SaveHost(new("auto", port));
        var pairing = new PairingService(settings, TimeProvider.System);
        using var scheduler = new PowerScheduler(new SimulatedDevice(), TimeProvider.System);
        var network = new TapMyPC.Core.Networking.NetworkAddress("127.0.0.3", "Test hotspot", true, true)
            { Profile = "Public", NetworkKey = "test-adapter/test-network" };
        var available = network;
        var vm = new SettingsViewModel(new SimulatedDevice(), settings, pairing, scheduler,
            enableBluetoothTransport: false, readNetworkAddresses: () => [available]);
        var window = new MainWindow { DataContext = vm, Left = -10000, Top = -10000,
            ShowActivated = false, ShowInTaskbar = false };
        try
        {
            window.Show();
            await vm.InitializeAsync();
            Check(vm.PairingNeedsPublicApproval && vm.CanPairingAction &&
                !vm.PairingHint.Contains("stopped"), "Public network shows actionable waiting state");
            ((System.Windows.Controls.Primitives.ToggleButton)window.FindName("PairDrawerToggle")).IsChecked = true;
            await Task.Delay(350);
            window.UpdateLayout();
            var action = Descendants<Button>(window).Single(b => Equals(b.Content, "Allow this Public network and pair"));
            Check(action.IsEnabled, "Public pairing action is enabled");
            Check(Descendants<TextBlock>(window).Any(t => t.IsVisible &&
                t.Text.Contains("Other devices on this network")), "Security implications are visible");
            Capture(window, "public-network-pairing.png");
            available = network with { NetworkKey = "different-network" };
            vm.PairingAction.Execute(null);
            for (int i = 0; i < 100 && !vm.PairingAction.CanExecute(null); i++) await Task.Delay(50);
            Check(!vm.IsHosting && !pairing.IsPairingOpen, "Changed network cannot receive stale consent");
            available = network;
            await vm.InitializeAsync();
            vm.PairingAction.Execute(null);
            for (int i = 0; i < 100 && !vm.PairingAction.CanExecute(null); i++) await Task.Delay(50);
            Check(vm.IsHosting && vm.HasPairingQr && !vm.PairingNeedsPublicApproval,
                "Explicit Public approval starts listener and displays pairing QR");
            vm.TogglePublic.Execute(null);
            for (int i = 0; i < 100 && !vm.TogglePublic.CanExecute(null); i++) await Task.Delay(50);
            Check(vm.PairingNeedsPublicApproval && !vm.HasPairingQr, "Revocation restores approval state");
            Console.WriteLine("PASS: Public pairing visibility, stale-network rejection, explicit approval and revocation.");
        }
        finally
        {
            var identity = settings.ReadIdentity();
            await vm.ShutdownAsync();
            window.Hide();
            if (identity is not null)
            {
                using var store = new X509Store(StoreName.My, StoreLocation.CurrentUser);
                store.Open(OpenFlags.ReadWrite);
                foreach (var cert in store.Certificates.Where(c => c.Thumbprint == identity.CertificateThumbprint))
                    { using (cert) store.Remove(cert); }
            }
            if (Directory.Exists(directory)) Directory.Delete(directory, true);
        }
    }

    private static async Task RunDualNetworkScenario()
    {
        var directory = Path.Combine(Path.GetTempPath(), "TapMyPC-dual-network-" + Guid.NewGuid().ToString("N"));
        var settings = new LocalSettings(directory);
        using var identity = HostCertificate.CreateNew(IPAddress.Loopback);
        settings.SaveIdentity(new(identity.Thumbprint));
        var probe = new TcpListener(IPAddress.Loopback, 0); probe.Start();
        var port = ((IPEndPoint)probe.LocalEndpoint).Port; probe.Stop();
        settings.SaveHost(new("127.0.0.3", port, TailscaleEnabled: true));
        var pairing = new PairingService(settings, TimeProvider.System);
        var token = pairing.Pair(pairing.OpenPairing().Code, "Dual route test");
        using var scheduler = new PowerScheduler(new SimulatedDevice(), TimeProvider.System);
        var localAvailable = true;
        // Synthetic adapter hints bind only loopback; no real Tailscale or Windows controls.
        var vm = new SettingsViewModel(new SimulatedDevice(), settings, pairing, scheduler,
            enableBluetoothTransport: false, readNetworkAddresses: () => {
                var addresses = new List<TapMyPC.Core.Networking.NetworkAddress> {
                    new("127.0.0.2", "Synthetic Tailscale", false, false, true)
                };
                if (localAvailable) addresses.Add(new("127.0.0.3", "Synthetic LAN", true, true));
                return addresses;
            });
        using var client = new HttpClient(new HttpClientHandler {
            ServerCertificateCustomValidationCallback = (_, cert, _, _) => cert?.Thumbprint == identity.Thumbprint
        });
        client.DefaultRequestHeaders.Authorization = new System.Net.Http.Headers.AuthenticationHeaderValue("Bearer", token);
        async Task<System.Text.Json.JsonElement> Status(string ip)
        {
            using var response = await client.GetAsync($"https://{ip}:{port}/api/v1/status");
            response.EnsureSuccessStatusCode();
            return System.Text.Json.JsonDocument.Parse(await response.Content.ReadAsStringAsync()).RootElement.Clone();
        }
        try
        {
            await vm.InitializeAsync();
            var local = await Status("127.0.0.3");
            Check(local.GetProperty("networkConnection").GetProperty("tailscaleAddress").GetString() == $"https://127.0.0.2:{port}", "Local status learns independent Tailscale endpoint");
            await Status("127.0.0.2");
            Check(pairing.ActiveClients.Single().Transport == RemoteTransport.Tailscale, "Listener classifies Tailscale presence");
            vm.ToggleTailscale.Execute(null);
            for (var i = 0; i < 100 && !vm.ToggleTailscale.CanExecute(null); i++) await Task.Delay(50);
            var disabled = await Status("127.0.0.3");
            Check(disabled.GetProperty("networkConnection").GetProperty("tailscaleAddress").ValueKind == System.Text.Json.JsonValueKind.Null,
                "Disabling Tailscale preserves LAN and stops advertising its endpoint");
            Check(!settings.ReadHost().TailscaleEnabled, "Tailscale opt-in persists");
            vm.ToggleTailscale.Execute(null);
            for (var i = 0; i < 100 && !vm.ToggleTailscale.CanExecute(null); i++) await Task.Delay(50);
            await Status("127.0.0.2");
            localAvailable = false;
            await vm.InitializeAsync();
            var remote = await Status("127.0.0.2");
            Check(remote.GetProperty("networkConnection").GetProperty("localAddress").ValueKind == System.Text.Json.JsonValueKind.Null,
                "Losing LAN leaves Tailscale available");
            localAvailable = true;
            await vm.InitializeAsync();
            await Status("127.0.0.3"); await Status("127.0.0.2");
            Check(vm.Fingerprint == identity.GetCertHashString(System.Security.Cryptography.HashAlgorithmName.SHA256),
                "Both routes retain the same PC identity");
            vm.ToggleHost.Execute(null);
            for (var i = 0; i < 100 && !vm.ToggleHost.CanExecute(null); i++) await Task.Delay(50);
            Check(!vm.IsHosting && !settings.ReadHost().ConnectionsEnabled, "Global stop closes both network listeners");
            Console.WriteLine("PASS: independent LAN/Tailscale listeners, shared identity, authenticated hints, opt-in persistence, LAN loss/recovery and global stop.");
        }
        finally
        {
            await vm.ShutdownAsync();
            using var store = new X509Store(StoreName.My, StoreLocation.CurrentUser); store.Open(OpenFlags.ReadWrite);
            store.Remove(identity);
            if (Directory.Exists(directory)) Directory.Delete(directory, true);
        }
    }

    private sealed class SimulatedDevice : IDeviceController
    {
        public DeviceCapabilities Capabilities => new(true, true, true, true, true);
        public AudioState ReadAudio() => new(40, false);
        public void SetVolume(int percent) { }
        public void SetMute(bool muted) { }
        public void StepVolume(VolumeDirection direction) { }
        public void SendMedia(MediaAction action) { }
        public void TurnOffDisplays() { }
        public void ExecutePower(PowerAction action) => throw new InvalidOperationException("Native power disabled in UI tests.");
    }
}
