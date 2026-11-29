using System.Net;
using System.Net.NetworkInformation;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using Microsoft.AspNetCore.Builder;
using Microsoft.Win32;
using TapMyPC.Api;
using TapMyPC.Core.Audio;
using TapMyPC.Core.Bluetooth;
using TapMyPC.Core.Devices;
using TapMyPC.Core.Display;
using TapMyPC.Core.Monitoring;
using TapMyPC.Core.Networking;
using TapMyPC.Core.Shortcuts;
using TapMyPC.Core.Timers;
using TapMyPC.Windows.Audio;
using TapMyPC.Windows.Networking;
using TapMyPC.Windows.Settings;

namespace TapMyPC.Desktop.Connections;

/// <summary>Owns transport listeners, local discovery, and the HTTPS identity used by the network listeners.</summary>
internal sealed class ConnectionListenerHost
{
    private readonly LocalSettings settings;
    private readonly ConnectionDiagnostics diagnostics;
    private readonly PairingService pairing;
    private readonly PowerScheduler scheduler;
    private readonly IDeviceController device;
    private readonly IBluetoothController? bluetooth;
    private readonly IAudioOutputController? outputs;
    private readonly ShortcutCatalog? shortcuts;
    private readonly IMonitorController? monitors;
    private readonly IMonitoringSource monitoring;
    private readonly WakeOnLanRelay wakeRelay;
    private readonly Func<IReadOnlyList<NetworkAddress>> readNetworkAddresses;
    private readonly Func<string> readPort;
    private readonly BluetoothConnectionHost? bluetoothHost;
    private readonly IRemoteDesktopAudioSource remoteDesktopAudio = new WindowsRemoteDesktopAudio();

    private WebApplication? lanServer;
    private WebApplication? tailscaleServer;
    private IPAddress? listeningAddress;
    private IPAddress? listeningTailscaleAddress;
    private volatile NetworkAddress? listeningLanAdapter;
    private volatile string[] localCandidates = [];
    private X509Certificate2? certificate;
    private ConnectionAdvertisement? advertisement;
    private int remoteDesktopRevision;

    public ConnectionListenerHost(
        LocalSettings settings,
        PairingService pairing,
        PowerScheduler scheduler,
        IDeviceController device,
        IBluetoothController? bluetooth,
        IAudioOutputController? outputs,
        ShortcutCatalog? shortcuts,
        IMonitorController? monitors,
        IMonitoringSource monitoring,
        Func<IReadOnlyList<NetworkAddress>> readNetworkAddresses,
        Func<string> readPort,
        bool enableBluetoothTransport, ConnectionDiagnostics diagnostics)
    {
        this.settings = settings;
        this.diagnostics = diagnostics;
        this.pairing = pairing;
        this.scheduler = scheduler;
        this.device = device;
        this.bluetooth = bluetooth;
        this.outputs = outputs;
        this.shortcuts = shortcuts;
        this.monitors = monitors;
        this.monitoring = monitoring;
        wakeRelay = new(() => HasLanListener ? listeningLanAdapter : null, new WindowsWakePacketSender(), scheduler.Activity);
        this.readNetworkAddresses = readNetworkAddresses;
        this.readPort = readPort;
        if (enableBluetoothTransport)
        {
            bluetoothHost = new(
                settings, pairing, scheduler, device, bluetooth, outputs, shortcuts, monitors,
                () => NetworkConnection, monitoring, diagnostics);
        }
    }

    public NetworkAddress? LanAdapter => listeningLanAdapter;
    private volatile string? publicGrant;
    public string? PublicGrant { get => publicGrant; set => publicGrant = value; }
    public bool HasLanListener => lanServer is not null;
    public bool HasTailscaleListener => tailscaleServer is not null;
    public bool HasNetworkListener => HasLanListener || HasTailscaleListener;
    public BluetoothConnectionInfo? BluetoothInfo => bluetoothHost?.Info;
    public bool HasCertificate => certificate is not null;
    public (string Fingerprint, DateTime NotAfter)? Identity =>
        certificate is { } identity ? Describe(identity) : null;
    public string DiscoverySummary { get; private set; } = "";
    public string TailscaleUrl =>
        listeningTailscaleAddress is null ? "" : $"https://{listeningTailscaleAddress}:{readPort()}";

    public NetworkConnectionInfo NetworkConnection => new(
        HasLanListener ? $"https://{listeningAddress}:{readPort()}" : null,
        HasTailscaleListener ? TailscaleUrl : null,
        HasLanListener ? listeningLanAdapter?.WakeOnLan : null,
        HasLanListener ? listeningLanAdapter?.AdapterKind : null,
        localCandidates);

    // The caller marshals these events to the UI dispatcher and serializes listener operations.
    public event Action<bool>? RecheckRequested;

    public void WatchChanges()
    {
        NetworkChange.NetworkAddressChanged += OnNetworkChanged;
        SystemEvents.SessionSwitch += OnDesktopSessionSwitch;
        SystemEvents.PowerModeChanged += OnPowerModeChanged;
    }

    public void StopWatchingChanges()
    {
        NetworkChange.NetworkAddressChanged -= OnNetworkChanged;
        SystemEvents.SessionSwitch -= OnDesktopSessionSwitch;
        SystemEvents.PowerModeChanged -= OnPowerModeChanged;
    }

    private void OnNetworkChanged(object? sender, EventArgs e) => RecheckRequested?.Invoke(false);

    private void OnPowerModeChanged(object sender, PowerModeChangedEventArgs e)
    {
        if (e.Mode == PowerModes.Resume) RecheckRequested?.Invoke(true);
    }

    private void OnDesktopSessionSwitch(object sender, SessionSwitchEventArgs e)
    {
        if (e.Reason is SessionSwitchReason.SessionLock or SessionSwitchReason.SessionUnlock)
            Interlocked.Increment(ref remoteDesktopRevision);
    }

    public async Task EnsureBluetoothAsync(bool afterResume)
    {
        if (afterResume) pairing.ClearPresence(RemoteTransport.Bluetooth);
        if (bluetoothHost is not null) await bluetoothHost.EnsureAsync(restart: afterResume);
    }

    public async Task<IReadOnlyList<string>> ReconcileNetworkAsync(string address, int port, bool tailscaleEnabled)
    {
        var available = readNetworkAddresses();
        IPAddress? localIp = null;
        try
        {
            if (!available.Any(a => a.NetworkKey == PublicGrant && a.Profile == "Public")) PublicGrant = null;
            localIp = IPAddress.Parse(AddressSelection.ResolveLan(address, available, PublicGrant));
        }
        catch (InvalidOperationException) { }

        var tail = tailscaleEnabled ? available.FirstOrDefault(n => n.IsTailscale) : null;
        var tailIp = tail is null ? null : IPAddress.Parse(tail.Address);
        if (tailIp is not null && NetworkTrust.Describe(tailIp).Profile != "Tailscale") tailIp = null;
        var errors = new List<string>();
        if (certificate is not null && HostCertificate.NeedsRenewal(certificate))
            await StopNetworkAsync();

        // The two listeners rebind independently when their selected adapters change.
        var nextAdapter = available.FirstOrDefault(a => a.Address == localIp?.ToString());
        if (lanServer is not null && (!Equals(localIp, listeningAddress) ||
            nextAdapter?.NetworkKey != listeningLanAdapter?.NetworkKey || nextAdapter?.Profile != listeningLanAdapter?.Profile))
        {
            advertisement?.Dispose();
            advertisement = null;
            await lanServer.StopAsync();
            await lanServer.DisposeAsync();
            lanServer = null;
            listeningAddress = null;
            listeningLanAdapter = null;
            pairing.ClearPresence(RemoteTransport.WiFi);
        }
        if (tailscaleServer is not null && !Equals(tailIp, listeningTailscaleAddress))
        {
            await tailscaleServer.StopAsync();
            await tailscaleServer.DisposeAsync();
            tailscaleServer = null;
            listeningTailscaleAddress = null;
            pairing.ClearPresence(RemoteTransport.Tailscale);
        }

        if (certificate is null && (localIp ?? tailIp) is { } identityIp)
            certificate = new CertificateIdentity(settings, pairing).Load(identityIp);
        if (certificate is not null)
        {
            if (lanServer is null && localIp is not null)
            {
                try
                {
                    lanServer = await StartNetworkApiAsync(localIp, port, RemoteTransport.WiFi);
                    listeningAddress = localIp;
                    if (!IPAddress.IsLoopback(localIp))
                    {
                        try
                        {
                            advertisement = new(
                                localIp, port, certificate.GetCertHashString(HashAlgorithmName.SHA256),
                                HostCertificate.KeyFingerprint(certificate));
                            DiscoverySummary = "";
                            diagnostics.Record($"Discovery advertising {localIp}:{port}");
                        }
                        catch (Exception ex)
                        {
                            DiscoverySummary = " Local discovery is unavailable; saved addresses still work.";
                            diagnostics.Record($"Discovery unavailable ({ex.GetType().Name})");
                        }
                    }
                }
                catch (Exception ex) { errors.Add("Local network: " + ex.Message); }
            }
            if (tailscaleServer is null && tailIp is not null)
            {
                try
                {
                    tailscaleServer = await StartNetworkApiAsync(tailIp, port, RemoteTransport.Tailscale);
                    listeningTailscaleAddress = tailIp;
                }
                catch (Exception ex) { errors.Add("Tailscale: " + ex.Message); }
            }
        }

        listeningLanAdapter = listeningAddress is null ? null
            : available.FirstOrDefault(n => !n.IsTailscale && n.Address == listeningAddress.ToString());
        localCandidates = HasLanListener
            ? AddressSelection.RecoveryCandidates(address, available, PublicGrant)
                .Select(ip => $"https://{ip}:{port}").ToArray()
            : [];
        return errors;
    }

    private Task<WebApplication> StartNetworkApiAsync(IPAddress ip, int port, RemoteTransport transport) =>
        ApiHost.StartAsync(ip, port, certificate!, device, pairing, scheduler,
            bluetooth: bluetooth,
            outputs: outputs,
            shortcuts: shortcuts,
            monitors: monitors,
            bluetoothConnection: () => BluetoothInfo,
            transport: transport,
            networkConnection: () => NetworkConnection,
            monitoring: monitoring,
            remoteDesktopPort: 5900,
            remoteDesktopRevision: () => Volatile.Read(ref remoteDesktopRevision),
            remoteDesktopAudio: remoteDesktopAudio,
            wakeRelay: wakeRelay,
            connectionResult: (operation, status, requestId, source, elapsed) =>
                diagnostics.Record($"{transport} {operation} HTTP {status} request={requestId} from={source} listener={ip}:{port} elapsedMs={elapsed}",
                    detail: operation == "Status" && status < 400),
            allowRequest: transport != RemoteTransport.WiFi || IPAddress.IsLoopback(ip) ? null : () =>
            {
                var profile = NetworkTrust.Describe(ip);
                return profile.Profile is "Private" or "Domain" ||
                    (profile.Profile == "Public" && profile.Key is not null && profile.Key == PublicGrant);
            });

    public Task StopBluetoothAsync() => bluetoothHost?.StopAsync() ?? Task.CompletedTask;

    public async Task StopNetworkAsync()
    {
        localCandidates = [];
        advertisement?.Dispose();
        advertisement = null;
        if (lanServer is not null)
        {
            await lanServer.StopAsync();
            await lanServer.DisposeAsync();
            lanServer = null;
        }
        if (tailscaleServer is not null)
        {
            await tailscaleServer.StopAsync();
            await tailscaleServer.DisposeAsync();
            tailscaleServer = null;
        }
        listeningAddress = null;
        listeningTailscaleAddress = null;
        listeningLanAdapter = null;
        certificate?.Dispose();
        certificate = null;
        pairing.ClearPresence(RemoteTransport.WiFi);
        pairing.ClearPresence(RemoteTransport.Tailscale);
    }

    public (string Fingerprint, DateTime NotAfter) ResetIdentity(string address)
    {
        // Recovery remains available even when no usable network is active.
        IPAddress ip;
        try { ip = IPAddress.Parse(AddressSelection.Resolve(address, readNetworkAddresses())); }
        catch { ip = IPAddress.Loopback; }
        using var replacement = new CertificateIdentity(settings, pairing).Reset(ip);
        return Describe(replacement);
    }

    public byte[] ExportPublicCertificate() =>
        (certificate ?? throw new InvalidOperationException("Start the host before exporting its certificate."))
        .Export(X509ContentType.Cert);

    private static (string Fingerprint, DateTime NotAfter) Describe(X509Certificate2 identity) =>
        (identity.GetCertHashString(HashAlgorithmName.SHA256), identity.NotAfter);
}
