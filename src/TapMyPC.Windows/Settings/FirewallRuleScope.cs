using System.Net;

namespace TapMyPC.Windows.Settings;

// Immutable scope data permits rule matching without modifying Windows Firewall.
public sealed record FirewallRuleScope(bool Enabled, int Direction, int Action, int Profiles, int Protocol,
    string Program, string Service, string InterfaceTypes, string[] Interfaces,
    string LocalAddresses, string RemoteAddresses, string LocalPorts, string RemotePorts, bool EdgeTraversal = false)
{
    public bool AppliesToListener(string program, string adapter, string address, int port, int profile)
    {
        if (!Enabled || Direction != 1 || (Profiles & profile) == 0 || Protocol is not (6 or 256)) return false;
        if (Program.Length > 0 && !Program.Equals(program, StringComparison.OrdinalIgnoreCase)) return false;
        if (Service.Length > 0 && Service != "*") return false;
        // A service-specific rule cannot be assumed to cover this desktop process.
        if (Interfaces.Length > 0 && !Interfaces.Contains(adapter, StringComparer.OrdinalIgnoreCase)) return false;
        return (Protocol == 256 || IncludesPort(LocalPorts, port)) && IncludesAddress(LocalAddresses, address);
    }

    // Legacy COM exposes some packaged-app rules without an executable path.
    // A positive result must identify this desktop executable; an apparent global rule is not proof.
    public bool AllowsLocalSubnet => Action == 1 && Program.Length > 0 && RemoteAddresses.Split(',').Any(a =>
        a.Trim() == "*" || a.Trim().Equals("LocalSubnet", StringComparison.OrdinalIgnoreCase)) &&
        RemotePorts is "" or "*" && InterfaceTypes.Equals("All", StringComparison.OrdinalIgnoreCase);

    public static bool IncludesPort(string ports, int port)
    {
        if (ports is "" or "*") return true;
        return ports.Split(',').Any(range =>
        {
            var bounds = range.Trim().Split('-', 2);
            return int.TryParse(bounds[0], out var first) &&
                (bounds.Length == 1 ? first == port :
                    int.TryParse(bounds[1], out var last) && first <= port && port <= last);
        });
    }

    public static bool IncludesAddress(string addresses, string address)
    {
        if (!TryIpv4(address, out var candidate)) return false;
        foreach (var raw in addresses.Split(','))
        {
            var scope = raw.Trim();
            if (scope == "*") return true;
            var range = scope.Split('-', 2);
            if (range.Length == 2)
            {
                if (TryIpv4(range[0], out var first) && TryIpv4(range[1], out var last) &&
                    first <= candidate && candidate <= last) return true;
                continue;
            }
            var network = scope.Split('/', 2);
            if (!TryIpv4(network[0], out var host)) continue;
            if (network.Length == 1) { if (host == candidate) return true; continue; }
            uint mask;
            if (int.TryParse(network[1], out var prefix) && prefix is >= 0 and <= 32)
                mask = prefix == 0 ? 0 : uint.MaxValue << (32 - prefix);
            else if (!TryIpv4(network[1], out mask)) continue;
            if ((candidate & mask) == (host & mask)) return true;
        }
        return false;
    }

    private static bool TryIpv4(string value, out uint number)
    {
        number = 0;
        if (!IPAddress.TryParse(value.Trim(), out var ip) ||
            ip.AddressFamily != System.Net.Sockets.AddressFamily.InterNetwork) return false;
        foreach (byte part in ip.GetAddressBytes()) number = (number << 8) | part;
        return true;
    }
}
