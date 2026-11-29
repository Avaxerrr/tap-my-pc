using System.Net;
using System.Net.Http.Headers;
using System.Net.Http.Json;
using System.Net.Sockets;
using System.Net.WebSockets;
using System.Security.Cryptography;
using System.Runtime.CompilerServices;
using System.Security.Cryptography.X509Certificates;
using System.Text.Json;
using Microsoft.AspNetCore.Builder;
using TapMyPC.Api;
using TapMyPC.Core.Audio;
using TapMyPC.Core.Devices;
using TapMyPC.Core.Timers;

namespace TapMyPC.Tests;

public sealed class RemoteDesktopTests : IAsyncLifetime
{
    private readonly FakeDevice device = new();
    private readonly FakeAudio audio = new();
    private readonly TcpListener backend = new(IPAddress.Loopback, 0);
    private readonly PairingService pairing = new(new MemoryStore(), TimeProvider.System);
    private PowerScheduler scheduler = null!;
    private X509Certificate2 certificate = null!;
    private WebApplication app = null!;
    private int desktopRevision;

    public async Task InitializeAsync()
    {
        backend.Start();
        scheduler = new(device, TimeProvider.System);
        using var rsa = RSA.Create(2048);
        using var generated = new CertificateRequest("CN=RemoteDesktopTest", rsa, HashAlgorithmName.SHA256, RSASignaturePadding.Pkcs1)
            .CreateSelfSigned(DateTimeOffset.UtcNow.AddMinutes(-1), DateTimeOffset.UtcNow.AddHours(1));
        certificate = X509CertificateLoader.LoadPkcs12(
            generated.Export(X509ContentType.Pfx), null, X509KeyStorageFlags.UserKeySet);
        app = await StartHostAsync(RemoteTransport.WiFi);
    }

    public async Task DisposeAsync()
    {
        backend.Stop();
        await app.StopAsync();
        await app.DisposeAsync();
        scheduler.Dispose();
        certificate.Dispose();
    }

    [Fact]
    public async Task OnlyAuthorizedPhoneCanReachVncAndOnlyOverNetwork()
    {
        using var timer = new CancellationTokenSource(TimeSpan.FromSeconds(8));
        var phone = Pair("Phone");
        var other = Pair("Other phone");

        await RejectAsync(app, null, HttpStatusCode.Unauthorized, timer.Token);
        await RejectAsync(app, phone.Token, HttpStatusCode.Forbidden, timer.Token);
        var disabled = await ReadStatusAsync(app, phone.Token, timer.Token);
        Assert.False(disabled.GetProperty("remoteDesktopEnabled").GetBoolean());
        Assert.Equal(JsonValueKind.Null, disabled.GetProperty("remoteDesktopRevision").ValueKind);

        pairing.SetRemoteDesktopAccess(phone.Id, true);
        var enabled = await ReadStatusAsync(app, phone.Token, timer.Token);
        Assert.True(enabled.GetProperty("remoteDesktopEnabled").GetBoolean());
        Assert.Equal(0, enabled.GetProperty("remoteDesktopRevision").GetInt32());
        desktopRevision++;
        var updated = await ReadStatusAsync(app, phone.Token, timer.Token);
        Assert.Equal(1, updated.GetProperty("remoteDesktopRevision").GetInt32());

        var otherStatus = await ReadStatusAsync(app, other.Token, timer.Token);
        Assert.False(otherStatus.GetProperty("remoteDesktopEnabled").GetBoolean());
        Assert.Equal(JsonValueKind.Null, otherStatus.GetProperty("remoteDesktopRevision").ValueKind);
        await RejectAsync(app, other.Token, HttpStatusCode.Forbidden, timer.Token);
        await using var bluetooth = await StartHostAsync(RemoteTransport.Bluetooth);
        var bluetoothStatus = await ReadStatusAsync(bluetooth, phone.Token, timer.Token);
        Assert.False(bluetoothStatus.GetProperty("remoteDesktopEnabled").GetBoolean());
        Assert.Equal(JsonValueKind.Null, bluetoothStatus.GetProperty("remoteDesktopRevision").ValueKind);
        await RejectAsync(bluetooth, phone.Token, HttpStatusCode.NotFound, timer.Token);
        Assert.False(backend.Pending());
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task ViewerForwardsBinaryAndRevocationClosesTheActiveBackend(bool viewerStatus)
    {
        using var timer = new CancellationTokenSource(TimeSpan.FromSeconds(8));
        var phone = Pair("Phone");
        pairing.SetRemoteDesktopAccess(phone.Id, true);
        using var viewer = CreateSocket(phone.Token, viewerStatus);
        var connecting = viewer.ConnectAsync(DesktopUri(app), timer.Token);
        using var vnc = await backend.AcceptTcpClientAsync(timer.Token);
        var stream = vnc.GetStream();
        var greeting = "RFB 003.008\n"u8.ToArray();
        await stream.WriteAsync(greeting, timer.Token);
        await connecting;
        var frame = new byte[16];
        var message = await viewer.ReceiveAsync(frame.AsMemory(), timer.Token);
        Assert.Equal(WebSocketMessageType.Binary, message.MessageType);
        Assert.Equal(greeting, frame[..message.Count]);
        Assert.Equal(viewerStatus ? "tapmypc.viewer-status.v1" : null, viewer.SubProtocol);
        Assert.Null(pairing.RemoteDesktopViewer);
        Assert.DoesNotContain(scheduler.Activity.Recent, item => item.Message == "Remote Desktop connected · Phone");
        if (viewerStatus)
        {
            await viewer.SendAsync("viewer-"u8.ToArray().AsMemory(), WebSocketMessageType.Text, false, timer.Token);
            await viewer.SendAsync("ready"u8.ToArray().AsMemory(), WebSocketMessageType.Text, true, timer.Token);
        }

        await using var tailscale = await StartHostAsync(RemoteTransport.Tailscale);
        await RejectAsync(tailscale, phone.Token, HttpStatusCode.Conflict, timer.Token);
        Assert.False(backend.Pending());
        await viewer.SendAsync(new byte[] { 4, 1, 0 }.AsMemory(), WebSocketMessageType.Binary, false, timer.Token);
        await viewer.SendAsync(new byte[] { 0, 0, 0, 255, 13 }.AsMemory(), WebSocketMessageType.Binary, true, timer.Token);
        var input = new byte[8];
        await stream.ReadExactlyAsync(input, timer.Token);
        Assert.Equal(new byte[] { 4, 1, 0, 0, 0, 0, 255, 13 }, input);
        Assert.Equal(viewerStatus ? "Phone" : null, pairing.RemoteDesktopViewer);
        Assert.Equal(viewerStatus, scheduler.Activity.Recent.Any(item => item.Message == "Remote Desktop connected · Phone"));

        await stream.WriteAsync(new byte[] { 0, 0, 0, 0 }, timer.Token);
        message = await viewer.ReceiveAsync(frame.AsMemory(), timer.Token);
        Assert.Equal(WebSocketMessageType.Binary, message.MessageType);
        Assert.Equal(new byte[] { 0, 0, 0, 0 }, frame[..message.Count]);

        pairing.SetRemoteDesktopAccess(phone.Id, false);
        Assert.Null(pairing.RemoteDesktopViewer);
        Assert.Equal(0, await stream.ReadAsync(input, timer.Token));
        await RejectAsync(app, phone.Token, HttpStatusCode.Forbidden, timer.Token);
        Assert.Equal(viewerStatus, scheduler.Activity.Recent.Any(item => item.Message == "Remote Desktop disconnected · Phone"));
    }

    [Fact]
    public async Task RejectsNonVncLoopbackServicesBeforeUpgrading()
    {
        using var timer = new CancellationTokenSource(TimeSpan.FromSeconds(8));
        var phone = Pair("Phone");
        pairing.SetRemoteDesktopAccess(phone.Id, true);
        var connecting = RejectAsync(app, phone.Token, HttpStatusCode.ServiceUnavailable, timer.Token);
        using var vnc = await backend.AcceptTcpClientAsync(timer.Token);
        await vnc.GetStream().WriteAsync("HTTP/1.1 200"u8.ToArray(), timer.Token);
        await connecting;
    }

    [Theory]
    [InlineData("audio")]
    [InlineData("viewer-close")]
    [InlineData("pairing")]
    [InlineData("all-pairings")]
    [InlineData("desktop-permission")]
    [InlineData("listener-stop")]
    public async Task AudioAndViewerStopAtTheirRevocationBoundary(string revocation)
    {
        using var timer = new CancellationTokenSource(TimeSpan.FromSeconds(8));
        var phone = Pair("Phone");
        var other = Pair("Other phone");
        pairing.SetRemoteDesktopAccess(phone.Id, true);
        pairing.SetRemoteDesktopAccess(other.Id, true);
        pairing.SetRemoteDesktopAudioAccess(other.Id, true);
        Assert.False((await ReadStatusAsync(app, phone.Token, timer.Token)).GetProperty("remoteDesktopAudioEnabled").GetBoolean());
        await RejectAsync(app, null, HttpStatusCode.Unauthorized, timer.Token, forAudio: true);
        await RejectAsync(app, phone.Token, HttpStatusCode.Forbidden, timer.Token, forAudio: true);

        pairing.SetRemoteDesktopAudioAccess(phone.Id, true);
        Assert.True((await ReadStatusAsync(app, phone.Token, timer.Token)).GetProperty("remoteDesktopAudioEnabled").GetBoolean());
        await RejectAsync(app, phone.Token, HttpStatusCode.Conflict, timer.Token, forAudio: true);
        await using var bluetooth = await StartHostAsync(RemoteTransport.Bluetooth);
        await RejectAsync(bluetooth, phone.Token, HttpStatusCode.NotFound, timer.Token, forAudio: true);

        using var viewer = CreateSocket(phone.Token, viewerStatus: true);
        var connecting = viewer.ConnectAsync(DesktopUri(app), timer.Token);
        using var vnc = await backend.AcceptTcpClientAsync(timer.Token);
        var vncStream = vnc.GetStream();
        await vncStream.WriteAsync("RFB 003.008\n"u8.ToArray(), timer.Token);
        await connecting;
        var buffer = new byte[16];
        await viewer.ReceiveAsync(buffer.AsMemory(), timer.Token);
        await RejectAsync(app, phone.Token, HttpStatusCode.Conflict, timer.Token, forAudio: true);
        await viewer.SendAsync("viewer-ready"u8.ToArray(), WebSocketMessageType.Text, true, timer.Token);
        while (pairing.RemoteDesktopViewer is null)
            await Task.Delay(10, timer.Token);

        await RejectAsync(app, other.Token, HttpStatusCode.Conflict, timer.Token, forAudio: true);
        using var listening = CreateSocket(phone.Token, forAudio: true);
        await listening.ConnectAsync(DesktopUri(app, forAudio: true), timer.Token);
        var packet = await listening.ReceiveAsync(buffer.AsMemory(), timer.Token);
        Assert.Equal(WebSocketMessageType.Binary, packet.MessageType);
        Assert.True(packet.EndOfMessage);
        Assert.Equal(FakeAudio.Frame, buffer[..packet.Count]);
        await RejectAsync(app, phone.Token, HttpStatusCode.Conflict, timer.Token, forAudio: true);

        switch (revocation)
        {
            case "audio": pairing.SetRemoteDesktopAudioAccess(phone.Id, false); break;
            case "pairing": pairing.Revoke(phone.Id); break;
            case "all-pairings": pairing.RevokeAll(); break;
            case "desktop-permission": pairing.SetRemoteDesktopAccess(phone.Id, false); break;
            case "listener-stop": await app.StopAsync(timer.Token); break;
            default: await viewer.CloseOutputAsync(WebSocketCloseStatus.NormalClosure, null, timer.Token); break;
        }
        await audio.Stopped.Task.WaitAsync(timer.Token);

        if (revocation == "audio")
        {
            await RejectAsync(app, phone.Token, HttpStatusCode.Forbidden, timer.Token, forAudio: true);
            await vncStream.WriteAsync(new byte[] { 0, 0, 0, 0 }, timer.Token);
            var screen = await viewer.ReceiveAsync(buffer.AsMemory(), timer.Token);
            Assert.Equal(WebSocketMessageType.Binary, screen.MessageType);
            Assert.Equal(4, screen.Count);
        }
        else
        {
            Assert.Equal(0, await vncStream.ReadAsync(buffer, timer.Token));
            Assert.Null(pairing.RemoteDesktopViewer);
            if (revocation is "pairing" or "all-pairings")
            {
                Assert.False(pairing.Authorize(phone.Token));
                await RejectAsync(app, phone.Token, HttpStatusCode.Unauthorized, timer.Token);
            }
        }
    }

    [Theory]
    [InlineData(RemoteTransport.WiFi, false)]
    [InlineData(RemoteTransport.WiFi, true)]
    [InlineData(RemoteTransport.Tailscale, false)]
    [InlineData(RemoteTransport.Tailscale, true)]
    public async Task RevocationStopsScreenAndAudioWhenTheViewerDoesNotRead(RemoteTransport route, bool revokePairing)
    {
        using var timer = new CancellationTokenSource(TimeSpan.FromSeconds(15));
        await using var activeHost = await StartHostAsync(route);
        var phone = Pair("Slow viewer");
        pairing.SetRemoteDesktopAccess(phone.Id, true);
        pairing.SetRemoteDesktopAudioAccess(phone.Id, true);
        using var viewer = CreateSocket(phone.Token, viewerStatus: true);
        var connect = viewer.ConnectAsync(DesktopUri(activeHost), timer.Token);
        using var vnc = await backend.AcceptTcpClientAsync(timer.Token);
        var stream = vnc.GetStream();
        await stream.WriteAsync("RFB 003.008\n"u8.ToArray(), timer.Token);
        await connect;
        await viewer.ReceiveAsync(new byte[16], timer.Token);
        await viewer.SendAsync("viewer-ready"u8.ToArray(), WebSocketMessageType.Text, true, timer.Token);
        while (pairing.RemoteDesktopViewer is null) await Task.Delay(10, timer.Token);
        audio.Burst = true;
        using var listening = CreateSocket(phone.Token, forAudio: true);
        await listening.ConnectAsync(DesktopUri(activeHost, forAudio: true), timer.Token);
        using var senderStop = CancellationTokenSource.CreateLinkedTokenSource(timer.Token);
        var screenWrites = 0;
        var screenSender = Task.Run(async () =>
        {
            var data = new byte[32768];
            try
            {
                while (true)
                {
                    await stream.WriteAsync(data, senderStop.Token);
                    if (Interlocked.Increment(ref screenWrites) > 8192)
                        throw new InvalidOperationException("The fixture exceeded its bounded screen traffic allowance.");
                }
            }
            catch (Exception ex) when (ex is IOException or OperationCanceledException or ObjectDisposedException) { }
        }, timer.Token);
        try
        {
            // Neither WebSocket is read after startup. Wait until both send paths stop making progress.
            await WaitForBackpressure(() => audio.Produced, timer.Token);
            await WaitForBackpressure(() => Volatile.Read(ref screenWrites), timer.Token);
            if (revokePairing) pairing.Revoke(phone.Id);
            else pairing.SetRemoteDesktopAccess(phone.Id, false);
            await Task.WhenAll(audio.Stopped.Task, screenSender)
                .WaitAsync(TimeSpan.FromSeconds(2), timer.Token);
            Assert.Null(pairing.RemoteDesktopViewer);
            if (revokePairing) Assert.False(pairing.Authorize(phone.Token));
            else Assert.True(pairing.Authorize(phone.Token));
        }
        finally
        {
            await senderStop.CancelAsync();
            viewer.Abort(); listening.Abort();
            await screenSender.ConfigureAwait(ConfigureAwaitOptions.SuppressThrowing | ConfigureAwaitOptions.ContinueOnCapturedContext);
        }
    }

    private static async Task WaitForBackpressure(Func<int> progress, CancellationToken stop)
    {
        var previous = progress();
        var stable = 0;
        while (stable < 3)
        {
            await Task.Delay(100, stop);
            var current = progress();
            stable = current > 0 && current == previous ? stable + 1 : 0;
            previous = current;
        }
    }

    [Theory]
    [InlineData("incorrect")]
    [InlineData("viewer-ready-extra")]
    [InlineData("")]
    public async Task InvalidViewerStatusMessagesCloseBackendAndReleaseSharedSession(string marker)
    {
        using var timer = new CancellationTokenSource(TimeSpan.FromSeconds(8));
        var phone = Pair("Malformed sender");
        pairing.SetRemoteDesktopAccess(phone.Id, true);
        using var viewer = CreateSocket(phone.Token, viewerStatus: true);
        var connecting = viewer.ConnectAsync(DesktopUri(app), timer.Token);
        using var vnc = await backend.AcceptTcpClientAsync(timer.Token);
        var stream = vnc.GetStream();
        await stream.WriteAsync("RFB 003.008\n"u8.ToArray(), timer.Token);
        await connecting;
        await viewer.ReceiveAsync(new byte[16], timer.Token);
        await viewer.SendAsync(System.Text.Encoding.UTF8.GetBytes(marker), WebSocketMessageType.Text, true, timer.Token);
        Assert.Equal(0, await stream.ReadAsync(new byte[16], timer.Token));
        Assert.Null(pairing.RemoteDesktopViewer);
        Assert.DoesNotContain(scheduler.Activity.Recent, item => item.Message.Contains("connected · Malformed sender") && !item.Message.Contains("disconnected"));
        Assert.True(pairing.Authorize(phone.Token));
    }

    [Theory]
    [InlineData("RFB 003.999\n")]
    [InlineData("RFB 004.008\n")]
    [InlineData("RFB 003.008X")]
    public async Task InvalidBackendGreetingIsRejectedBeforeUpgrade(string greeting)
    {
        using var timer = new CancellationTokenSource(TimeSpan.FromSeconds(8));
        var phone = Pair("Greeting test");
        pairing.SetRemoteDesktopAccess(phone.Id, true);
        var rejection = RejectAsync(app, phone.Token, HttpStatusCode.ServiceUnavailable, timer.Token);
        using var vnc = await backend.AcceptTcpClientAsync(timer.Token);
        await vnc.GetStream().WriteAsync(System.Text.Encoding.ASCII.GetBytes(greeting), timer.Token);
        await rejection;
        Assert.Null(pairing.RemoteDesktopViewer);
    }

    private sealed class FakeAudio : IRemoteDesktopAudioSource
    {
        public static readonly byte[] Frame = [0xf8, 0xff, 0xfe];
        public bool Burst { get; set; }
        private int produced;
        public int Produced => Volatile.Read(ref produced);
        public TaskCompletionSource Stopped { get; } = new(TaskCreationOptions.RunContinuationsAsynchronously);

        public async IAsyncEnumerable<ReadOnlyMemory<byte>> CaptureAsync([EnumeratorCancellation] CancellationToken stop)
        {
            try
            {
                if (Burst)
                {
                    var frame = new byte[1275];
                    while (true)
                    {
                        stop.ThrowIfCancellationRequested();
                        if (Interlocked.Increment(ref produced) > 20000)
                            throw new InvalidOperationException("The fixture exceeded its bounded audio traffic allowance.");
                        yield return frame;
                    }
                }
                yield return Frame;
                await Task.Delay(Timeout.Infinite, stop);
            }
            finally { Stopped.TrySetResult(); }
        }
    }

    private Task<WebApplication> StartHostAsync(RemoteTransport transport) =>
        ApiHost.StartAsync(IPAddress.Loopback, 0, certificate, device, pairing, scheduler, transport: transport,
            remoteDesktopPort: ((IPEndPoint)backend.LocalEndpoint).Port,
            remoteDesktopRevision: () => desktopRevision, remoteDesktopAudio: audio);

    private (Guid Id, string Token) Pair(string name)
    {
        var token = pairing.Pair(pairing.OpenPairing().Code, name);
        return (pairing.Clients.Single(client => client.Name == name).Id, token);
    }

    private ClientWebSocket CreateSocket(string? token, bool viewerStatus = false, bool forAudio = false)
    {
        var socket = new ClientWebSocket();
        socket.Options.RemoteCertificateValidationCallback = (_, cert, _, _) => cert?.GetRawCertData().SequenceEqual(certificate.RawData) == true;
        socket.Options.CollectHttpResponseDetails = true;
        if (viewerStatus) socket.Options.AddSubProtocol("tapmypc.viewer-status.v1");
        if (forAudio) socket.Options.AddSubProtocol("tapmypc.audio.opus.v1");
        if (token is not null) socket.Options.SetRequestHeader("Authorization", $"Bearer {token}");
        return socket;
    }

    private async Task<JsonElement> ReadStatusAsync(WebApplication host, string token, CancellationToken stop)
    {
        using var client = new HttpClient(new HttpClientHandler
        {
            ServerCertificateCustomValidationCallback = (_, cert, _, _) => cert?.Thumbprint == certificate.Thumbprint
        }) { BaseAddress = new Uri(host.Urls.Single()) };
        client.DefaultRequestHeaders.Authorization = new AuthenticationHeaderValue("Bearer", token);
        return await client.GetFromJsonAsync<JsonElement>("/api/v1/status", stop);
    }

    private async Task RejectAsync(WebApplication host, string? token, HttpStatusCode expected, CancellationToken stop, bool forAudio = false)
    {
        using var socket = CreateSocket(token, forAudio: forAudio);
        var error = await Assert.ThrowsAsync<WebSocketException>(() => socket.ConnectAsync(DesktopUri(host, forAudio), stop));
        Assert.True(expected == socket.HttpStatusCode, $"Expected {expected}, received {socket.HttpStatusCode}. {error}");
    }

    private static Uri DesktopUri(WebApplication host, bool forAudio = false) =>
        new UriBuilder(host.Urls.Single())
        {
            Scheme = "wss",
            Path = forAudio ? "/api/v1/remote-desktop/audio" : "/api/v1/remote-desktop"
        }.Uri;
}
