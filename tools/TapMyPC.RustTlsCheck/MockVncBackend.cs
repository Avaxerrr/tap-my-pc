using System.Net;
using System.Net.Sockets;
using System.Text;

// Isolated TCP fixture. It never captures a desktop or connects to UltraVNC.
internal sealed class MockVncBackend : IDisposable
{
    private readonly CancellationTokenSource stop = new();
    private readonly TcpListener? listener;
    private readonly Task? accepting;
    private readonly List<Task> connections = [];
    private int accepted;
    private int inputBytes;
    public int? Port { get; }
    public int Accepted => Volatile.Read(ref accepted);
    public int InputBytes => Volatile.Read(ref inputBytes);
    public MockVncBackend(bool enabled)
    {
        if (!enabled) return;
        listener = new TcpListener(IPAddress.Loopback, 0);
        listener.Start();
        Port = ((IPEndPoint)listener.LocalEndpoint).Port;
        accepting = Accept();
    }
    private async Task Accept()
    {
        try
        {
            while (!stop.IsCancellationRequested)
            {
                var client = await listener!.AcceptTcpClientAsync(stop.Token);
                Interlocked.Increment(ref accepted);
                connections.Add(Echo(client));
            }
        }
        catch (Exception error) when (error is OperationCanceledException or SocketException or ObjectDisposedException) { }
    }
    private async Task Echo(TcpClient client)
    {
        using (client)
        {
            try
            {
                var stream = client.GetStream();
                await stream.WriteAsync(Encoding.ASCII.GetBytes("RFB 003.008\n"), stop.Token);
                var buffer = new byte[16384];
                int count;
                while ((count = await stream.ReadAsync(buffer, stop.Token)) != 0)
                {
                    Interlocked.Add(ref inputBytes, count);
                    await stream.WriteAsync(buffer.AsMemory(0, count), stop.Token);
                }
            }
            catch (Exception error) when (error is OperationCanceledException or IOException or SocketException or ObjectDisposedException) { }
        }
    }
    public void Dispose()
    {
        stop.Cancel();
        listener?.Stop();
        accepting?.GetAwaiter().GetResult();
        Task.WhenAll(connections).WaitAsync(TimeSpan.FromSeconds(3)).GetAwaiter().GetResult();
        stop.Dispose();
    }
}
