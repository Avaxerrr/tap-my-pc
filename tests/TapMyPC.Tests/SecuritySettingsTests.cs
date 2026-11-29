using System.Text.Json;
using TapMyPC.Core.Devices;
using TapMyPC.Windows.Settings;

namespace TapMyPC.Tests;

public sealed class SecuritySettingsTests : IDisposable
{
    private readonly string directory = Path.Combine(Path.GetTempPath(), "TapMyPC-security-settings-" + Guid.NewGuid().ToString("N"));
    private LocalSettings Store => new(directory);
    private void Write(string name, string value) { Directory.CreateDirectory(directory); File.WriteAllText(Path.Combine(directory, name), value); }
    public void Dispose() { if (Directory.Exists(directory)) Directory.Delete(directory, true); }

    [Theory]
    [InlineData("devices.json", "null")]
    [InlineData("host.json", "null")]
    [InlineData("host.json", "{}")]
    [InlineData("devices.json", "[null]")]
    [InlineData("devices.json", "[{}]")]
    [InlineData("devices.json", "[")]
    [InlineData("pairing-protection.json", "null")]
    [InlineData("pairing-protection.json", "{}")]
    [InlineData("pairing-protection.json", "{\"AutomaticEnrollmentUsed\":true,\"FailedAttempts\":-1,\"AttemptsResetAt\":\"2026-01-01T00:00:00Z\"}")]
    [InlineData("identity.json", "null")]
    [InlineData("identity.json", "{}")]
    public void InvalidSecurityFilesFailClosedAndArePreserved(string name, string contents)
    {
        Write(name, contents);
        var error = Assert.Throws<InvalidOperationException>(() => {
            if (name == "host.json") Store.ReadHost();
            else if (name == "identity.json") Store.ReadIdentity();
            else if (name == "devices.json") Store.Load();
            else Store.LoadPairingProtection();
        });
        Assert.Contains(name, error.Message);
        Assert.Equal(contents, File.ReadAllText(Path.Combine(directory, name)));
    }

    [Fact]
    public void SharedEventSummaryKeepsCorrelationButOmitsFreeFormAndSecretContent()
    {
        var diagnostics = new ConnectionDiagnostics(directory);
        var id = Guid.NewGuid().ToString("N");
        diagnostics.Record($"WiFi Pairing HTTP 401 request={id} from=192.168.1.3 listener=192.168.1.2:45831 elapsedMs=12");
        diagnostics.Record("Adapter Owner-Private-Name: pairing-code=123456 token=private-credential password=secret");
        diagnostics.Record($"WiFi Status HTTP 500 request={id} from=192.168.1.3 listener=192.168.1.2:45831 elapsedMs=10 private-credential");
        var summary = diagnostics.EventSummary();
        Assert.Contains(id, summary);
        Assert.Contains("HTTP 401", summary);
        foreach (var secret in new[] { "192.168", "Owner-Private-Name", "123456", "private-credential", "password", "HTTP 500" })
            Assert.DoesNotContain(secret, summary);
        Assert.Contains("Owner-Private-Name", diagnostics.Report());
    }

    [Fact]
    public void MissingProtectionOnAnExistingInstallationCannotReopenInitialEnrollment()
    {
        Store.SaveIdentity(new(new string('A', 40)));
        var pairing = new PairingService(Store, TimeProvider.System);
        Assert.Null(pairing.TryOpenInitialPairing());
        Assert.NotNull(pairing.OpenPairingSession());
    }

    [Fact]
    public void InvalidHashesAndDuplicateClientIdsAreRejectedBeforeAuthentication()
    {
        var device = new PairedDevice(Guid.NewGuid(), "Phone", new string('A', 64), DateTimeOffset.UtcNow);
        Write("devices.json", JsonSerializer.Serialize(new[] { device with { TokenHash = "invalid" } }));
        Assert.Throws<InvalidOperationException>(() => new PairingService(Store, TimeProvider.System));
        Write("devices.json", JsonSerializer.Serialize(new[] { device, device with { TokenHash = new string('B', 64) } }));
        Assert.Throws<InvalidOperationException>(() => Store.Load());
    }

    [Fact]
    public void ValidCredentialsAndPermissionsSurviveReload()
    {
        var pairing = new PairingService(Store, TimeProvider.System);
        var token = pairing.Pair(pairing.OpenPairing().Code, "Phone");
        var id = pairing.Clients.Single().Id;
        pairing.SetRemoteDesktopAccess(id, true);
        pairing.SetRemoteDesktopAudioAccess(id, true);
        var restored = new PairingService(Store, TimeProvider.System);
        Assert.True(restored.Authorize(token));
        Assert.True(restored.AllowsRemoteDesktopAudio(id));
        Assert.Null(restored.TryOpenInitialPairing());
    }
}
