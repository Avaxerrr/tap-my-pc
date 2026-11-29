using System.Text.Json;
using System.Net;
using TapMyPC.Core.Devices;
using TapMyPC.Core.Shortcuts;

namespace TapMyPC.Windows.Settings;

public record AppearanceSettings(string Accent = "Blue", string Theme = "Dark");

public record HostIdentity(string CertificateThumbprint);
public record HostSettings(string Address = "auto", int Port = 45831, bool ShowNotifications = true, int Version = 3, bool ConnectionsEnabled = true, bool TailscaleEnabled = false);

public sealed class LocalSettings(string? directoryPath = null, string? legacyDirectoryPath = null) : IDeviceStore, IShortcutStore
{
    public string DirectoryPath { get; } = directoryPath ?? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "TapMyPC");
    private readonly string? legacyDirectory = legacyDirectoryPath ?? (directoryPath is null
        ? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "PCRemote") : null);
    public HostSettings ReadHost()
    {
        var path = ReadPath("host.json");
        if (!File.Exists(path)) return new();
        var settings = Read<HostSettings>("host.json");
        using var document = JsonDocument.Parse(File.ReadAllText(path));
        if (document.RootElement.ValueKind != JsonValueKind.Object ||
            !document.RootElement.TryGetProperty("Address", out _) || !document.RootElement.TryGetProperty("Port", out _) ||
            settings is null || settings.Address is null ||
            (settings.Address != "auto" && !IPAddress.TryParse(settings.Address, out _)) ||
            settings.Port is < 1024 or > 65535 || settings.Version is < 1 or > 3)
            throw InvalidFile("host.json");
        // The original UI persisted an address without a mode. Migrate it to automatic selection once.
        if (!document.RootElement.TryGetProperty("Version", out _)) return settings with { Address = "auto" };
        // Migrate the previous single Tailscale listener to opt-in alongside Automatic LAN.
        return TapMyPC.Core.Networking.TailscaleNetwork.IsAddress(settings.Address)
            ? settings with { Address = "auto", TailscaleEnabled = true } : settings;
    }
    public AppearanceSettings ReadAppearance() => Read<AppearanceSettings>("appearance.json") ?? new();
    public void SaveAppearance(AppearanceSettings appearance) => Write("appearance.json", appearance);

    public HostIdentity? ReadIdentity()
    {
        var identity = Read<HostIdentity>("identity.json");
        if (identity is not null && !IsHex(identity.CertificateThumbprint, 40)) throw InvalidFile("identity.json");
        return identity;
    }
    public void SaveIdentity(HostIdentity identity) => Write("identity.json", identity);
    public void SaveHost(HostSettings settings) => Write("host.json", settings);
    public PairingProtection LoadPairingProtection()
    {
        var value = Read<PairingProtection>("pairing-protection.json");
        // Older installations predate this file. Existing identity/state must not reopen first-run enrollment.
        if (value is null) return new(AutomaticEnrollmentUsed:
            File.Exists(ReadPath("devices.json")) || File.Exists(ReadPath("identity.json")));
        using var json = JsonDocument.Parse(File.ReadAllText(ReadPath("pairing-protection.json")));
        if (!new[] { "AutomaticEnrollmentUsed", "FailedAttempts", "AttemptsResetAt" }.All(name => json.RootElement.TryGetProperty(name, out _)) ||
            value.FailedAttempts is < 0 or > 5 ||
            (value.FailedAttempts > 0 && (!value.AutomaticEnrollmentUsed || value.AttemptsResetAt == default)))
            throw InvalidFile("pairing-protection.json");
        return value;
    }
    public void SavePairingProtection(PairingProtection protection) => Write("pairing-protection.json", protection);
    public IReadOnlyList<PairedDevice> Load()
    {
        var devices = Read<List<PairedDevice>>("devices.json") ?? [];
        if (devices.Count > 20 || devices.Any(d => d is null || d.Id == Guid.Empty ||
                string.IsNullOrWhiteSpace(d.Name) || d.Name.Length > 60 || d.Name.Any(char.IsControl) ||
                !IsHex(d.TokenHash, 64) || d.CreatedAt == default ||
                (d.RemoteDesktopAudioEnabled && !d.RemoteDesktopEnabled)) ||
            devices.Select(d => d.Id).Distinct().Count() != devices.Count ||
            devices.Select(d => d.TokenHash.ToUpperInvariant()).Distinct().Count() != devices.Count)
            throw InvalidFile("devices.json");
        return devices;
    }
    public void Save(IReadOnlyList<PairedDevice> devices) => Write("devices.json", devices);

    public IReadOnlyList<LanFirewall> ReadFirewallJournal()
    {
        var rules = Read<List<LanFirewall>>("firewall-rules.json") ?? [];
        if (rules.Count > 128 || rules.Any(r => r is null || string.IsNullOrWhiteSpace(r.Name) ||
            !r.Name.StartsWith("TapMyPC managed (", StringComparison.Ordinal) ||
            string.IsNullOrWhiteSpace(r.Program) || string.IsNullOrWhiteSpace(r.Adapter) ||
            !IPAddress.TryParse(r.Address, out _) || r.Port is < 1024 or > 65535 || r.Profile is not (1 or 2 or 4)))
            throw InvalidFile("firewall-rules.json");
        return rules;
    }
    public void SaveFirewallJournal(IReadOnlyList<LanFirewall> rules) => Write("firewall-rules.json", rules);

    public IReadOnlyList<ApprovedShortcut> LoadShortcuts() => Read<List<ApprovedShortcut>>("shortcuts.json") ?? [];
    public void SaveShortcuts(IReadOnlyList<ApprovedShortcut> shortcuts) => Write("shortcuts.json", shortcuts);

    private T? Read<T>(string name)
    {
        var path = ReadPath(name);
        if (!File.Exists(path)) return default;
        try
        {
            if (new FileInfo(path).Length > 131072) throw InvalidFile(name);
            var value = JsonSerializer.Deserialize<T>(File.ReadAllText(path));
            return value is null ? throw InvalidFile(name) : value;
        }
        catch (JsonException) { throw InvalidFile(name); }
    }
    private static bool IsHex(string? value, int length) =>
        value is not null && value.Length == length && value.All(Uri.IsHexDigit);

    private static InvalidOperationException InvalidFile(string name) => new(
        $"Saved {name} is invalid. Its contents have been preserved. Close TapMyPC and restore a known-good backup of this file in the settings folder. Do not delete pairing protection to retry enrollment.");

    private string ReadPath(string name)
    {
        var current = Path.Combine(DirectoryPath, name);
        if (File.Exists(current) || legacyDirectory is null) return current;
        return Path.Combine(legacyDirectory, name);
    }
    private void Write<T>(string name, T value)
    {
        Directory.CreateDirectory(DirectoryPath);
        var path = Path.Combine(DirectoryPath, name);
        var temporary = path + ".tmp";
        File.WriteAllText(temporary, JsonSerializer.Serialize(value, new JsonSerializerOptions { WriteIndented = true }));
        File.Move(temporary, path, true);
    }
}
