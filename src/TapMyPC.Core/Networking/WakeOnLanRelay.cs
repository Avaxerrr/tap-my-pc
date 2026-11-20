using System.Net;
using System.Net.NetworkInformation;
using TapMyPC.Core.Feedback;

namespace TapMyPC.Core.Networking;

public interface IWakePacketSender
{
    Task SendAsync(IPAddress source, IPEndPoint destination, ReadOnlyMemory<byte> packet, CancellationToken cancellationToken);
}

public sealed class WakeOnLanRelay(Func<NetworkAddress?> localAdapter, IWakePacketSender sender, ActionFeed activity)
{
    public bool IsAvailable => localAdapter()?.WakeOnLan is not null;

    public async Task<ActionNotice> WakeAsync(string? targetMac, CancellationToken cancellationToken)
    {
        if (!PhysicalAddress.TryParse(targetMac, out var target))
            throw new ArgumentException("Enter the target PC's six-byte MAC address.");
        var mac = target.GetAddressBytes();
        if (mac.Length != 6 || (mac[0] & 1) != 0 || mac.All(octet => octet == 0))
            throw new ArgumentException("Enter the target PC's six-byte unicast MAC address.");

        var adapter = localAdapter();
        if (adapter?.WakeOnLan is not { } wake)
            throw new NotSupportedException("Start local network connections on this wake sender first.");

        var packet = new byte[102];
        packet.AsSpan(0, 6).Fill(0xff);
        for (var offset = 6; offset < packet.Length; offset += mac.Length)
            mac.CopyTo(packet, offset);
        var destination = new IPEndPoint(IPAddress.Parse(wake.Destination), wake.Port);
        try
        {
            await sender.SendAsync(IPAddress.Parse(adapter.Address), destination, packet, cancellationToken);
        }
        catch (InvalidOperationException ex)
        {
            activity.Publish("Wake-on-LAN", ex.Message, ActionPhase.Failed);
            throw;
        }

        return activity.Publish("Wake-on-LAN",
            "Wake packet sent. Check whether the target PC comes online.", ActionPhase.Requested);
    }
}
