using System.Net;
using System.Net.Sockets;
using TapMyPC.Core.Networking;

namespace TapMyPC.Windows.Networking;

public sealed class WindowsWakePacketSender : IWakePacketSender
{
    public async Task SendAsync(IPAddress source, IPEndPoint destination, ReadOnlyMemory<byte> packet, CancellationToken cancellationToken)
    {
        try
        {
            using var client = new UdpClient(new IPEndPoint(source, 0)) { EnableBroadcast = true };
            await client.SendAsync(packet, destination, cancellationToken);
        }
        catch (SocketException ex)
        {
            throw new InvalidOperationException("Windows could not send the wake packet. Check the sender's local network connection.", ex);
        }
    }
}
