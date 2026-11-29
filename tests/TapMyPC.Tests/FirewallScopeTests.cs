using TapMyPC.Windows.Settings;

namespace TapMyPC.Tests;

public sealed class FirewallScopeTests
{
    private static FirewallRuleScope AppRule => new(true, 1, 1, 2, 6,
        @"C:\Apps\TapMyPC.exe", "", "All", [], "*", "*", "*", "*");

    [Theory]
    [InlineData("192.168.1.0/24", true)]
    [InlineData("192.168.1.0/255.255.255.0", true)]
    [InlineData("192.168.1.1-192.168.1.20", true)]
    [InlineData("192.168.1.6/32", true)]
    [InlineData("10.0.0.0/8", false)]
    [InlineData("192.168.1.7/32", false)]
    [InlineData("invalid", false)]
    public void LocalAddressScopesAreEvaluated(string scope, bool expected)
    {
        Assert.Equal(expected, FirewallRuleScope.IncludesAddress(scope, "192.168.1.6"));
    }

    [Fact]
    public void WrongPortProgramProfileAndInterfaceCannotCoverListener()
    {
        bool Matches(FirewallRuleScope rule) => rule.AppliesToListener(@"C:\Apps\TapMyPC.exe", "Ethernet", "192.168.1.6", 45831, 2);
        Assert.True(Matches(AppRule));
        Assert.True(Matches(AppRule with { LocalPorts = "443,45800-45900", LocalAddresses = "192.168.1.0/24" }));
        Assert.False(Matches(AppRule with { LocalPorts = "45832" }));
        Assert.False(Matches(AppRule with { Program = @"C:\Old\TapMyPC.exe" }));
        Assert.False(Matches(AppRule with { Profiles = 4 }));
        Assert.False(Matches(AppRule with { Interfaces = ["Wi-Fi"] }));
        Assert.False(Matches(AppRule with { Service = "OtherService" }));
    }

    [Fact]
    public void ApparentGlobalOrPackagedAppAllowCannotProveDesktopCoverage()
    {
        var packaged = AppRule with { Program = "", Protocol = 256, LocalPorts = "", RemotePorts = "" };
        Assert.True(packaged.AppliesToListener(@"C:\Apps\TapMyPC.exe", "Ethernet", "192.168.1.6", 45831, 2));
        Assert.False(packaged.AllowsLocalSubnet);
        Assert.True(AppRule.AllowsLocalSubnet);
        Assert.False((packaged with { Action = 0 }).AllowsLocalSubnet);
    }

    [Fact]
    public void GlobalPortBlocksApplyAndRestrictedRemoteAllowanceIsNotSubnetProof()
    {
        var block = AppRule with { Action = 0, Program = "", RemoteAddresses = "192.168.1.4", LocalPorts = "45831" };
        Assert.True(block.AppliesToListener(@"C:\Apps\TapMyPC.exe", "Ethernet", "192.168.1.6", 45831, 2));
        Assert.False(block.AllowsLocalSubnet);
        Assert.True((AppRule with { RemoteAddresses = "LocalSubnet" }).AllowsLocalSubnet);
        Assert.False((AppRule with { RemoteAddresses = "192.168.1.4" }).AllowsLocalSubnet);
    }
}
