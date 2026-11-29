using TapMyPC.Core.Networking;

namespace TapMyPC.Tests;

public class AddressSelectionTests
{
    private static readonly NetworkAddress[] Addresses =
    [
        new("10.0.0.2", "Virtual adapter", false, false) { IsVirtual = true },
        new("192.168.1.10", "Ethernet", false, true),
        new("192.168.0.20", "Wi-Fi", true, true)
    ];

    [Fact]
    public void AutomaticPrefersAnActiveGatewayAndEthernet()
    {
        Assert.Equal("192.168.1.10", AddressSelection.Resolve("auto", Addresses));
        Assert.Equal("192.168.1.10", AddressSelection.Resolve("auto", Addresses.Take(2)));
    }

    [Fact]
    public void ManualAndDebugOverridesAreRespectedAndStaleAddressesFallBack()
    {
        Assert.Equal("192.168.1.10", AddressSelection.Resolve("192.168.1.10", Addresses));
        Assert.Equal("127.0.0.1", AddressSelection.Resolve("127.0.0.1", []));
        Assert.Equal("192.168.1.10", AddressSelection.Resolve("192.168.99.99", Addresses));
    }

    [Fact]
    public void AutomaticRanksEligibleNetworksAndPublicPermissionIsNetworkSpecific()
    {
        var ethernet = Addresses[1] with { Profile = "Private" };
        var wifi = Addresses[2] with { Profile = "Public", NetworkKey = "adapter/network-a" };
        NetworkAddress[] both = [ethernet, wifi];
        Assert.Equal(ethernet.Address, AddressSelection.ResolveLan("auto", both, null));
        Assert.Throws<InvalidOperationException>(() => AddressSelection.ResolveLan(wifi.Address, both, null));
        Assert.Equal(wifi.Address, AddressSelection.ResolveLan(wifi.Address, both, wifi.NetworkKey));
        Assert.Throws<InvalidOperationException>(() => AddressSelection.ResolveLan("auto", [wifi], "adapter/network-b"));
        Assert.Throws<InvalidOperationException>(() => AddressSelection.ResolveLan("auto", [wifi with { NetworkKey = null }], null));
    }

    [Fact]
    public void AdapterLossRestoresWifiAndKnownVirtualAdaptersRankLast()
    {
        var virtualWithGateway = Addresses[0] with { HasGateway = true };
        Assert.Equal(Addresses[1].Address, AddressSelection.Resolve("auto", [virtualWithGateway, .. Addresses]));
        Assert.Equal(Addresses[2].Address, AddressSelection.Resolve(Addresses[1].Address, [virtualWithGateway, Addresses[2]]));
        Assert.Equal(virtualWithGateway.Address, AddressSelection.Resolve(virtualWithGateway.Address, [virtualWithGateway, .. Addresses]));
        var publicEthernet = Addresses[1] with { Profile = "Public", NetworkKey = "network" };
        var privateWifi = Addresses[2] with { Profile = "Private" };
        Assert.Equal(privateWifi.Address, AddressSelection.ResolveLan("auto", [publicEthernet, privateWifi], null));
    }

    [Fact]
    public void RecoveryHintsRespectPublicApprovalAndManualSelection()
    {
        var wired = new NetworkAddress("192.168.1.6", "Ethernet", false, true)
            { Profile = "Private", AdapterKind = "ethernet" };
        var wifi = new NetworkAddress("192.168.1.5", "Wi-Fi", true, true)
            { Profile = "Public", NetworkKey = "wifi/home", AdapterKind = "wifi" };
        var vpn = wired with { Address = "10.0.0.2", IsVirtual = true };
        var tail = wired with { Address = "100.80.90.100", IsTailscale = true };
        NetworkAddress[] all = [wifi, vpn, tail, wired];
        Assert.Equal([wired.Address], AddressSelection.RecoveryCandidates("auto", all, null));
        Assert.Equal([wired.Address, wifi.Address], AddressSelection.RecoveryCandidates("auto", all, wifi.NetworkKey));
        Assert.Empty(AddressSelection.RecoveryCandidates(wired.Address, all, wifi.NetworkKey));
        Assert.Empty(AddressSelection.RecoveryCandidates("127.0.0.1", all, wifi.NetworkKey));
        Assert.Equal([wifi.Address], AddressSelection.RecoveryCandidates(wired.Address, [wifi], wifi.NetworkKey));
        Assert.Empty(AddressSelection.RecoveryCandidates("auto", [wifi], "wifi/other"));
    }

    [Fact]
    public void NoNetworkNeverSilentlyFallsBackToLocalhost()
    {
        Assert.Throws<InvalidOperationException>(() => AddressSelection.Resolve("auto", []));
    }
}
