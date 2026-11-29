using System.Diagnostics;
using System.Collections;
using System.Security.Principal;
using System.Text;
using System.Text.Json;
using System.Runtime.InteropServices;
using TapMyPC.Core.Networking;

namespace TapMyPC.Windows.Settings;

public sealed record LanFirewall(string Name, string Program, string Adapter, string Address, int Port, int Profile)
{
    public static LanFirewall? For(NetworkAddress? adapter, int port)
    {
        if (adapter is null || port is < 1024 or > 65535 || Environment.ProcessPath is not { } path ||
            !Path.GetFileName(path).Equals("TapMyPC.exe", StringComparison.OrdinalIgnoreCase)) return null;
        var profile = adapter.Profile switch { "Private" => 2, "Domain" => 1, "Public" => 4, _ => 0 };
        if (profile == 0) return null;
        using var identity = WindowsIdentity.GetCurrent();
        return new($"TapMyPC phone access ({identity.User})", path, adapter.Name, adapter.Address, port, profile);
    }

    public enum Coverage { Missing, Allowed, FirewallOff, Blocked, PolicyRestricted, Unknown }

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

    private static FirewallRuleScope ReadScope(dynamic rule)
    {
        var interfaces = (rule.Interfaces as Array)?.Cast<object>().OfType<string>().ToArray() ?? [];
        return new((bool)rule.Enabled, (int)rule.Direction, (int)rule.Action, (int)rule.Profiles,
            (int)rule.Protocol, (string?)rule.ApplicationName ?? "", (string?)rule.ServiceName ?? "",
            (string?)rule.InterfaceTypes ?? "All", interfaces, (string?)rule.LocalAddresses ?? "",
            (string?)rule.RemoteAddresses ?? "", (string?)rule.LocalPorts ?? "", (string?)rule.RemotePorts ?? "");
    }

    public async Task InstallAsync()
    {
        // Encode parameter data separately from the fixed elevated script.
        var data = Convert.ToBase64String(JsonSerializer.SerializeToUtf8Bytes(this));
        var script = "$ErrorActionPreference='Stop'\ntry {\n" +
            $"$p=[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{data}')) | ConvertFrom-Json\n" +
            """
            $rule = New-Object -ComObject HNetCfg.FWRule
            $rule.Name = $p.Name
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
            $policy = New-Object -ComObject HNetCfg.FwPolicy2
            $policy.Rules.Add($rule)
            exit 0
            } catch { exit 1 }
            """;
        var shell = Path.Combine(Environment.SystemDirectory, "WindowsPowerShell", "v1.0", "powershell.exe");
        var encoded = Convert.ToBase64String(Encoding.Unicode.GetBytes(script));
        using var process = Process.Start(new ProcessStartInfo(shell, "-NoProfile -NonInteractive -EncodedCommand " + encoded)
        { UseShellExecute = true, Verb = "runas", WindowStyle = ProcessWindowStyle.Hidden })
            ?? throw new InvalidOperationException("Windows could not start firewall setup.");
        await process.WaitForExitAsync();
        if (process.ExitCode != 0) throw new InvalidOperationException("Windows could not configure the inbound rule.");
    }
}
