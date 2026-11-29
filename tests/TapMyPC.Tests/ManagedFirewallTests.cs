using TapMyPC.Windows.Settings;
namespace TapMyPC.Tests;

public sealed class ManagedFirewallTests
{
    [Fact]
    public void CleanupRequiresJournaledIdentityMarkerAndExactRuleScope()
    {
        var entry = new LanFirewall("TapMyPC managed (test) 123", "C:\\test\\TapMyPC.exe", "Ethernet", "192.168.1.2", 45831, 2);
        var rule = new FirewallRuleScope(true, 1, 1, 2, 6, entry.Program, "", "All", [entry.Adapter], entry.Address, "LocalSubnet", "45831", "*");
        bool Owned(FirewallRuleScope scope, string? name = null, string? group = null, string? marker = null) =>
            entry.Owns(name ?? entry.Name, group ?? LanFirewall.ManagedGroup, marker ?? entry.Marker, scope);
        Assert.True(Owned(rule));
        Assert.False(Owned(rule with { EdgeTraversal = true }));
        Assert.False(Owned(rule, name: entry.Name.ToLowerInvariant()));
        Assert.True(Owned(rule with { Enabled = false }));
        Assert.False(Owned(rule, name: "User-created TapMyPC"));
        Assert.False(Owned(rule, group: ""));
        Assert.False(Owned(rule, marker: ""));
        Assert.False(Owned(rule with { Program = "C:\\other.exe" }));
        Assert.False(Owned(rule with { LocalPorts = "45832" }));
        Assert.False(Owned(rule with { Profiles = 4 }));
        Assert.False(Owned(rule with { Interfaces = ["Wi-Fi"] }));
        Assert.False(Owned(rule with { RemoteAddresses = "*" }));
        Assert.False(Owned(rule with { LocalAddresses = "*" }));
        Assert.False(Owned(rule with { Service = "OtherService" }));
        Assert.False(Owned(rule with { Direction = 2 }));
        Assert.False(Owned(rule with { Action = 0 }));
    }

    [Fact]
    public async Task ProductionPowerShellPredicateHandlesActualComNullServiceAndRemotePorts()
    {
        if (!OperatingSystem.IsWindows()) return;
        var script = LanFirewall.RuleChangeScript;
        var function = script[script.IndexOf("function Test-OwnedRule", StringComparison.Ordinal)..script.IndexOf("foreach ($p in @($request.Obsolete))", StringComparison.Ordinal)];
        var checks = """
            $p = [pscustomobject]@{Name='TapMyPC managed (test) 123';Program='C:\fixture\TapMyPC.exe';Adapter='Ethernet';Address='192.0.2.1';Port=45991;Profile=2}
            $r = [pscustomobject]@{Name=$p.Name;Grouping='TapMyPC managed firewall v1';Description=('TapMyPC-owned-v1:'+$p.Name);ApplicationName=$p.Program;Direction=1;Action=1;Protocol=6;Profiles=2;LocalPorts='45991';LocalAddresses='192.0.2.1/255.255.255.255';RemoteAddresses='LocalSubnet';Interfaces=@('Ethernet');RemotePorts='*';ServiceName=$null;InterfaceTypes='All';EdgeTraversal=$false}
            if (!(Test-OwnedRule $r $p)) { throw 'COM null service was not recognized' }
            $r.RemotePorts = $null
            if (!(Test-OwnedRule $r $p)) { throw 'COM null remote ports were not recognized' }
            $r.ServiceName = 'UnrelatedService'
            if (Test-OwnedRule $r $p) { throw 'A service-scoped rule was accepted' }
            """;
        var encoded = Convert.ToBase64String(System.Text.Encoding.Unicode.GetBytes("$ErrorActionPreference='Stop';\n" + function + checks));
        using var process = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System), "WindowsPowerShell", "v1.0", "powershell.exe"),
            "-NoProfile -NonInteractive -EncodedCommand " + encoded)
        { UseShellExecute = false, CreateNoWindow = true, RedirectStandardError = true })!;
        var error = process.StandardError.ReadToEndAsync();
        await process.WaitForExitAsync().WaitAsync(TimeSpan.FromSeconds(15));
        Assert.True(process.ExitCode == 0, await error);
    }
}
