using System.Net;
using System.Net.Security;
using System.Net.Sockets;
using System.Text;
using Microsoft.AspNetCore.Server.Kestrel.Core;
using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.Options;

namespace TapMyPC.Tests;

public sealed partial class ApiTests
{
    [Fact]
    public async Task ConnectionCapRejectsExtraPreTlsSocketAndRecoversAfterSlotsClose()
    {
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(15));
        var endpoint = new Uri(app.Urls.Single());
        var sockets = new List<TcpClient>();
        try
        {
            for (var i = 0; i < 64; i++)
            {
                var socket = new TcpClient(); sockets.Add(socket);
                await socket.ConnectAsync(endpoint.Host, endpoint.Port, timeout.Token);
            }
            using var excess = new TcpClient();
            await excess.ConnectAsync(endpoint.Host, endpoint.Port, timeout.Token);
            // Kestrel rejects before TLS; this socket has sent no HTTP request.
            Assert.Equal(0, await excess.GetStream().ReadAsync(new byte[1], timeout.Token));
        }
        finally { foreach (var socket in sockets) socket.Dispose(); }
        Assert.Equal(HttpStatusCode.Unauthorized, (await client.GetAsync("/api/v1/status", timeout.Token)).StatusCode);
        var limits = app.Services.GetRequiredService<IOptions<KestrelServerOptions>>().Value.Limits;
        Assert.Equal(4, limits.MaxConcurrentUpgradedConnections);
        Assert.Equal(16, limits.Http2.MaxStreamsPerConnection);
    }

    [Fact]
    public async Task StalledTlsConnectionIsClosedWithoutAnyHttpRequest()
    {
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(15));
        var endpoint = new Uri(app.Urls.Single());
        using var socket = new TcpClient();
        await socket.ConnectAsync(endpoint.Host, endpoint.Port, timeout.Token);
        Assert.Equal(0, await socket.GetStream().ReadAsync(new byte[1], timeout.Token));
        Assert.Equal(HttpStatusCode.Unauthorized, (await client.GetAsync("/api/v1/status", timeout.Token)).StatusCode);
    }

    [Fact]
    public async Task OversizedHeadersAreRejectedBeforeCommandExecution()
    {
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(10));
        var endpoint = new Uri(app.Urls.Single());
        using var socket = new TcpClient();
        await socket.ConnectAsync(endpoint.Host, endpoint.Port, timeout.Token);
        using var tls = new SslStream(socket.GetStream(), false, (_, cert, _, _) => cert?.GetCertHashString() == certificate.Thumbprint);
        await tls.AuthenticateAsClientAsync(new SslClientAuthenticationOptions { TargetHost = endpoint.Host }, timeout.Token);
        var request = $"POST /api/v1/display/off HTTP/1.1\r\nHost: {endpoint.Authority}\r\nContent-Length: 0\r\nX-Oversized: {new string('x', 9000)}\r\n\r\n";
        await tls.WriteAsync(Encoding.ASCII.GetBytes(request), timeout.Token);
        var buffer = new byte[4096];
        var count = await tls.ReadAsync(buffer, timeout.Token);
        Assert.Contains("431", Encoding.ASCII.GetString(buffer, 0, count));
        Assert.Equal(0, device.DisplaysOff);
    }

    [Fact]
    public async Task IncompleteHttpHeadersTimeOutAndLeaveListenerUsable()
    {
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(36));
        var endpoint = new Uri(app.Urls.Single());
        using var socket = new TcpClient();
        await socket.ConnectAsync(endpoint.Host, endpoint.Port, timeout.Token);
        using var tls = new SslStream(socket.GetStream(), false, (_, cert, _, _) => cert?.GetCertHashString() == certificate.Thumbprint);
        await tls.AuthenticateAsClientAsync(new SslClientAuthenticationOptions { TargetHost = endpoint.Host }, timeout.Token);
        await tls.WriteAsync(Encoding.ASCII.GetBytes($"GET /api/v1/status HTTP/1.1\r\nHost: {endpoint.Authority}\r\nX-Incomplete: "), timeout.Token);
        var buffer = new byte[4096];
        var count = await tls.ReadAsync(buffer, timeout.Token);
        Assert.True(count == 0 || Encoding.ASCII.GetString(buffer, 0, count).Contains("408"));
        Assert.Equal(HttpStatusCode.Unauthorized, (await client.GetAsync("/api/v1/status", timeout.Token)).StatusCode);
    }
    [Fact]
    public async Task RepeatedInvalidTlsBurstsReleaseSlotsForAuthenticatedStatus()
    {
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(15));
        var endpoint = new Uri(app.Urls.Single());
        // Bounded loopback-only negative traffic: 3 bursts x 12 sockets, no real Windows commands.
        for (var round = 0; round < 3; round++)
        {
            await Task.WhenAll(Enumerable.Range(0, 12).Select(async _ =>
            {
                using var socket = new TcpClient();
                await socket.ConnectAsync(endpoint.Host, endpoint.Port, timeout.Token);
                await socket.GetStream().WriteAsync(Encoding.ASCII.GetBytes("NOT A TLS CLIENT HELLO\r\n"), timeout.Token);
                try { _ = await socket.GetStream().ReadAsync(new byte[32], timeout.Token); }
                catch (IOException) { }
            }));
        }
        await Authenticate();
        Assert.Equal(HttpStatusCode.OK, (await client.GetAsync("/api/v1/status", timeout.Token)).StatusCode);
        Assert.Equal(0, device.DisplaysOff);
        Assert.Empty(device.PowerActions);
    }
}
