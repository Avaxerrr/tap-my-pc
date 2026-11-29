namespace TapMyPC.Core.Networking;

public record NetworkAddress(string Address, string Name, bool IsWifi, bool HasGateway, bool IsTailscale = false, WakeOnLanInfo? WakeOnLan = null)
{
    public bool IsVirtual { get; init; }
    public string? AdapterKind { get; init; }
    public string Profile { get; init; } = "Unknown";
    public string? NetworkKey { get; init; }
    public bool Eligible(string? publicGrant) => Profile is "Private" or "Domain" ||
        (Profile == "Public" && NetworkKey is not null && NetworkKey == publicGrant);
    public string Label => Address switch
    {
        "auto" => "Automatic network address (recommended)",
        "127.0.0.1" => "This PC only · localhost (debugging)",
        _ => IsTailscale ? $"Tailscale · {Address} (remote access)" : $"{Name} · {Address} · {Profile}{(IsVirtual ? " · virtual/VPN" : "")}"
    };
}

public static class AddressSelection
{
    public const string Automatic = "auto";
    // Future recovery hints, not additional listeners or network grants.
    public static string[] RecoveryCandidates(string selected, IReadOnlyList<NetworkAddress> available, string? publicGrant) =>
        selected == "127.0.0.1" || (selected != Automatic && available.Any(a => a.Address == selected)) ? [] :
        available.Where(a => !a.IsTailscale && !a.IsVirtual && a.Eligible(publicGrant) &&
            a.AdapterKind is "ethernet" or "wifi")
            .OrderByDescending(a => a.HasGateway).ThenBy(a => a.IsWifi)
            .ThenBy(a => a.Name, StringComparer.OrdinalIgnoreCase).ThenBy(a => a.Address, StringComparer.Ordinal)
            .Select(a => a.Address).Distinct().Take(3).ToArray();

    public static string ResolveLan(string selected, IReadOnlyList<NetworkAddress> available, string? publicGrant)
    {
        var lan = available.Where(a => !a.IsTailscale).ToArray();
        var manual = lan.FirstOrDefault(a => a.Address == selected);
        if (manual is not null && !manual.Eligible(publicGrant))
            throw new InvalidOperationException("Selected network requires approval.");
        return Resolve(selected, lan.Where(a => a.Eligible(publicGrant)));
    }

    public static string Resolve(string? selected, IEnumerable<NetworkAddress> available)
    {
        var candidates = available.ToArray();
        if (selected == "127.0.0.1") return selected;
        if (!string.IsNullOrWhiteSpace(selected) && selected != Automatic && candidates.Any(a => a.Address == selected)) return selected;
        if (TailscaleNetwork.IsAddress(selected))
            throw new InvalidOperationException("Waiting for the selected Tailscale address. Connect Tailscale on this PC, or select another adapter in Advanced settings.");
        return candidates.Where(a => !a.IsTailscale).OrderBy(a => a.IsVirtual)
            .ThenByDescending(a => a.HasGateway).ThenBy(a => a.IsWifi)
            .ThenBy(a => a.Name, StringComparer.OrdinalIgnoreCase).ThenBy(a => a.Address, StringComparer.Ordinal).FirstOrDefault()?.Address
            ?? throw new InvalidOperationException("No active private network address was found. Check the Ethernet or Wi-Fi adapter in Advanced settings.");
    }
}
