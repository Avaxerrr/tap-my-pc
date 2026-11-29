using System.Diagnostics;
using System.Collections;
using System.Security.Principal;
using System.Text;
using System.Text.Json;
using System.Runtime.InteropServices;
using System.Runtime.Versioning;
using System.Security.Cryptography;
using TapMyPC.Core.Networking;

namespace TapMyPC.Windows.Settings;

public sealed record LanFirewall(string Name, string Program, string Adapter, string Address, int Port, int Profile, string? NetworkKey = null, string? SessionId = null)
{
    public const string ManagedGroup = "TapMyPC managed firewall v1";
    private static readonly string sessionId = Guid.NewGuid().ToString("N");
    [System.Text.Json.Serialization.JsonIgnore]
    public string Marker => "TapMyPC-owned-v1:" + Name;

    [SupportedOSPlatform("windows")]
    public static LanFirewall? For(NetworkAddress? adapter, int port)
    {
        if (adapter is null || port is < 1024 or > 65535 || Environment.ProcessPath is not { } path ||
            !Path.GetFileName(path).Equals("TapMyPC.exe", StringComparison.OrdinalIgnoreCase)) return null;
        var profile = adapter.Profile switch { "Private" => 2, "Domain" => 1, "Public" => 4, _ => 0 };
        if (profile == 0) return null;
        using var identity = WindowsIdentity.GetCurrent();
        var session = profile == 4 ? sessionId : null;
        var scope = JsonSerializer.Serialize(new { path, adapter.Name, adapter.Address, port, profile, adapter.NetworkKey, session });
        var id = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(scope)))[..24];
        return new($"TapMyPC managed ({identity.User}) {id}", path, adapter.Name, adapter.Address, port, profile, adapter.NetworkKey, session);
    }

    public enum Coverage { Missing, Allowed, FirewallOff, Blocked, PolicyRestricted, Unknown }

    [SupportedOSPlatform("windows")]
    public Coverage Check()
    {
        dynamic policy = Activator.CreateInstance(Type.GetTypeFromProgID("HNetCfg.FwPolicy2", true)!)!;
        dynamic? rules = null;
        try
        {
            if (!policy.FirewallEnabled[Profile]) return Coverage.FirewallOff;
            if (policy.BlockAllInboundTraffic[Profile]) return Coverage.PolicyRestricted;
            // 1 and 2 indicate group-policy override or inbound-block restrictions.
            if ((int)policy.LocalPolicyModifyState != 0) return Coverage.PolicyRestricted;
            bool allowed = false;
            rules = policy.Rules;
            foreach (dynamic rule in (IEnumerable)rules)
            {
                try
                {
                    var scope = ReadScope(rule);
                    if (!scope.AppliesToListener(Program, Adapter, Address, Port, Profile)) continue;
                    // Report a possible block even when its remote scope covers only some peers.
                    if (scope.Action == 0) return Coverage.Blocked;
                    if (scope.AllowsLocalSubnet) allowed = true;
                }
                finally { Marshal.ReleaseComObject(rule); }
            }
            return allowed ? Coverage.Allowed : Coverage.Missing;
        }
        finally
        {
            if (rules is not null) Marshal.ReleaseComObject(rules);
            Marshal.ReleaseComObject(policy);
        }
    }

    [SupportedOSPlatform("windows")]
    private static FirewallRuleScope ReadScope(dynamic rule)
    {
        var interfaces = (rule.Interfaces as Array)?.Cast<object>().OfType<string>().ToArray() ?? [];
        return new((bool)rule.Enabled, (int)rule.Direction, (int)rule.Action, (int)rule.Profiles,
            (int)rule.Protocol, (string?)rule.ApplicationName ?? "", (string?)rule.ServiceName ?? "",
            (string?)rule.InterfaceTypes ?? "All", interfaces, (string?)rule.LocalAddresses ?? "",
            (string?)rule.RemoteAddresses ?? "", (string?)rule.LocalPorts ?? "", (string?)rule.RemotePorts ?? "", (bool)rule.EdgeTraversal);
    }

    // Match exact journaled ownership and scope; never infer ownership from the executable/display name.
    public bool Owns(string name, string group, string description, FirewallRuleScope scope) =>
        !scope.EdgeTraversal && name == Name && group == ManagedGroup && description == Marker &&
        scope.Direction == 1 && scope.Action == 1 && scope.Protocol == 6 && scope.Profiles == Profile &&
        scope.Program.Equals(Program, StringComparison.OrdinalIgnoreCase) && scope.Service == "" &&
        scope.InterfaceTypes.Equals("All", StringComparison.OrdinalIgnoreCase) &&
        scope.Interfaces.Length == 1 && scope.Interfaces[0] == Adapter &&
        (scope.LocalAddresses == Address || scope.LocalAddresses == Address + "/255.255.255.255") &&
        scope.LocalPorts == Port.ToString(System.Globalization.CultureInfo.InvariantCulture) &&
        scope.RemoteAddresses.Equals("LocalSubnet", StringComparison.OrdinalIgnoreCase) && scope.RemotePorts is "" or "*";

    [SupportedOSPlatform("windows")]
    public static IReadOnlyList<LanFirewall> FindOwned(IReadOnlyList<LanFirewall> journal)
    {
        if (journal.Count == 0) return [];
        dynamic policy = Activator.CreateInstance(Type.GetTypeFromProgID("HNetCfg.FwPolicy2", true)!)!;
        dynamic rules = policy.Rules;
        var found = new List<LanFirewall>();
        try
        {
            foreach (dynamic rule in (IEnumerable)rules)
            {
                try
                {
                    string name = rule.Name;
                    var candidates = journal.Where(r => r.Name.Equals(name, StringComparison.OrdinalIgnoreCase)).ToArray();
                    if (candidates.Length == 0) continue;
                    var scope = ReadScope(rule);
                    var owned = candidates.Where(entry => entry.Owns(name, (string)rule.Grouping, (string)rule.Description, scope)).ToArray();
                    if (owned.Length == 0)
                        throw new InvalidOperationException("A journaled firewall rule has changed. Review it in Windows Firewall; automatic cleanup will preserve it.");
                    found.AddRange(owned);
                }
                finally { Marshal.ReleaseComObject(rule); }
            }
            return found.Distinct().ToArray();
        }
        finally { Marshal.ReleaseComObject(rules); Marshal.ReleaseComObject(policy); }
    }

    internal const string RuleChangeScript =
            """
            $policy = New-Object -ComObject HNetCfg.FwPolicy2
            function Test-OwnedRule($rule, $p) {
                $interfaces = @($rule.Interfaces)
                return $rule.Name -ceq $p.Name -and $rule.Grouping -ceq 'TapMyPC managed firewall v1' -and
                    $rule.Description -ceq ('TapMyPC-owned-v1:' + $p.Name) -and
                    $rule.ApplicationName -eq $p.Program -and $rule.Direction -eq 1 -and $rule.Action -eq 1 -and
                    $rule.Protocol -eq 6 -and $rule.Profiles -eq $p.Profile -and !$rule.EdgeTraversal -and
                    $rule.LocalPorts -eq [string]$p.Port -and
                    $rule.LocalAddresses -in @($p.Address, ($p.Address + '/255.255.255.255')) -and
                    $rule.RemoteAddresses -eq 'LocalSubnet' -and [string]$rule.RemotePorts -in @('', '*') -and
                    [string]$rule.ServiceName -eq '' -and $rule.InterfaceTypes -eq 'All' -and
                    $interfaces.Count -eq 1 -and $interfaces[0] -ceq $p.Adapter
            }
            foreach ($p in @($request.Obsolete)) {
                $matching = @($policy.Rules | Where-Object { $_.Name -eq $p.Name })
                if ($matching.Count -eq 0) { continue }
                # COM removal is by name, so decline removal if even one same-name rule is unrelated.
                foreach ($r in $matching) {
                    if (!(Test-OwnedRule $r $p)) { throw 'Rule ownership changed; no removal by this name is allowed.' }
                }
                foreach ($r in $matching) { $policy.Rules.Remove($p.Name) }
            }
            $p = $request.Target
            if ($null -ne $p) {
                if (@($policy.Rules | Where-Object { $_.Name -eq $p.Name }).Count -gt 0) {
                    throw 'Rule name already exists. Refresh firewall status.'
                }
                $rule = New-Object -ComObject HNetCfg.FWRule
                $rule.Name = $p.Name
                $rule.Grouping = 'TapMyPC managed firewall v1'
                $rule.Description = 'TapMyPC-owned-v1:' + $p.Name
                $rule.ApplicationName = $p.Program
                $rule.Direction = 1
                $rule.Action = 1
                $rule.Protocol = 6
                $rule.LocalPorts = [string]$p.Port
                $rule.LocalAddresses = $p.Address
                $rule.RemoteAddresses = 'LocalSubnet'
                $rule.Interfaces = [object[]]@([string]$p.Adapter)
                $rule.Profiles = [int]$p.Profile
                $rule.EdgeTraversal = $false
                $rule.Enabled = $true
                $policy.Rules.Add($rule)
            }
            exit 0
            } catch { exit 1 }
            """;

    [SupportedOSPlatform("windows")]
    public Task InstallAsync() => ApplyAsync(this, []);

    [SupportedOSPlatform("windows")]
    public static async Task ApplyAsync(LanFirewall? target, IReadOnlyList<LanFirewall> obsolete)
    {
        // Encode data separately from fixed elevated code. Check exact scope again after UAC.
        var data = Convert.ToBase64String(JsonSerializer.SerializeToUtf8Bytes(new { Target = target, Obsolete = obsolete }));
        var script = "$ErrorActionPreference='Stop'\ntry {\n" +
            $"$request=[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{data}')) | ConvertFrom-Json\n" +
            RuleChangeScript;
        var shell = Path.Combine(Environment.SystemDirectory, "WindowsPowerShell", "v1.0", "powershell.exe");
        var encoded = Convert.ToBase64String(Encoding.Unicode.GetBytes(script));
        using var process = Process.Start(new ProcessStartInfo(shell, "-NoProfile -NonInteractive -EncodedCommand " + encoded)
        { UseShellExecute = true, Verb = "runas", WindowStyle = ProcessWindowStyle.Hidden })
            ?? throw new InvalidOperationException("Windows could not start firewall setup.");
        await process.WaitForExitAsync();
        if (process.ExitCode != 0) throw new InvalidOperationException("Windows could not finish the managed firewall change. Refresh to check remaining rules.");
    }
}
