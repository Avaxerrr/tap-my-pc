using System.Net;
using System.Reflection;
using System.Security.Cryptography.X509Certificates;
using System.Text.Json.Serialization;
using System.Threading.RateLimiting;
using Microsoft.AspNetCore.Builder;
using Microsoft.AspNetCore.Hosting;
using Microsoft.AspNetCore.Http;
using Microsoft.AspNetCore.RateLimiting;
using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.Logging;
using TapMyPC.Api.Contracts;
using TapMyPC.Api.Endpoints;
using TapMyPC.Core.Devices;
using TapMyPC.Core.Bluetooth;
using TapMyPC.Core.Audio;
using TapMyPC.Core.Display;
using TapMyPC.Core.Shortcuts;
using TapMyPC.Core.Timers;
using TapMyPC.Core.Monitoring;
using TapMyPC.Core.Networking;

namespace TapMyPC.Api;

public static class ApiHost
{
    private static readonly object ClientIdKey = new();
    private static string? ReadDeviceName(string encoded)
    {
        if (string.IsNullOrEmpty(encoded) || encoded.Length > 512) return null;
        try { return new System.Text.UTF8Encoding(false, true).GetString(Convert.FromBase64String(encoded)); }
        catch (FormatException) { return null; }
        catch (System.Text.DecoderFallbackException) { return null; }
    }

    public static async Task<WebApplication> StartAsync(IPAddress address, int port, X509Certificate2 certificate,
        IDeviceController device, PairingService pairing, PowerScheduler scheduler, CancellationToken cancellationToken = default, IBluetoothController? bluetooth = null, IAudioOutputController? outputs = null, ShortcutCatalog? shortcuts = null, IMonitorController? monitors = null, Func<BluetoothConnectionInfo?>? bluetoothConnection = null, RemoteTransport transport = RemoteTransport.WiFi, Func<TapMyPC.Core.Networking.NetworkConnectionInfo?>? networkConnection = null, IMonitoringSource? monitoring = null, int? remoteDesktopPort = null, Func<int>? remoteDesktopRevision = null, IRemoteDesktopAudioSource? remoteDesktopAudio = null, WakeOnLanRelay? wakeRelay = null, Func<bool>? allowRequest = null, Action<string, int, string, string, long>? connectionResult = null)
    {
        var builder = WebApplication.CreateSlimBuilder(new WebApplicationOptions { Args = [], ApplicationName = typeof(ApiHost).Assembly.FullName });
        builder.Logging.ClearProviders();
        builder.WebHost.ConfigureKestrel(options =>
        {
            options.AddServerHeader = false;
            // Each route owns one host; at most three hosts run (LAN, Tailscale, Bluetooth).
            options.Limits.MaxConcurrentConnections = 64;
            options.Limits.MaxConcurrentUpgradedConnections = 4;
            options.Limits.MaxRequestBodySize = 4096;
            options.Limits.MaxRequestHeadersTotalSize = 8192;
            options.Limits.MaxRequestHeaderCount = 32;
            options.Limits.MaxRequestLineSize = 2048;
            options.Limits.Http2.MaxStreamsPerConnection = 16;
            options.Limits.RequestHeadersTimeout = TimeSpan.FromSeconds(30);
            options.Limits.KeepAliveTimeout = TimeSpan.FromSeconds(30);
            options.ConfigureHttpsDefaults(https => https.HandshakeTimeout = TimeSpan.FromSeconds(
                transport == RemoteTransport.Bluetooth ? 20 : 10));
            options.Listen(address, port, listener => listener.UseHttps(certificate));
        });
        builder.Services.ConfigureHttpJsonOptions(options => options.SerializerOptions.Converters.Add(new JsonStringEnumConverter(allowIntegerValues: false)));
        builder.Services.AddRateLimiter(options =>
        {
            options.RejectionStatusCode = 429;
            options.OnRejected = async (context, cancellation) =>
            {
                if (context.HttpContext.Request.Path.Value is "/api/v1/pair" or "/api/v1/pair/qr")
                    await context.HttpContext.Response.WriteAsJsonAsync(
                        new { error = "Too many pairing requests. Wait one minute and try again." }, cancellation);
            };
            options.GlobalLimiter = PartitionedRateLimiter.Create<HttpContext, string>(context =>
            {
                var enrollment = context.Request.Path.Value is "/api/v1/pair" or "/api/v1/pair/qr" or "/api/v1/browser/pair";
                var key = (enrollment ? "pairing:" : "commands:") + (context.Connection.RemoteIpAddress?.ToString() ?? "unknown");
                return RateLimitPartition.GetFixedWindowLimiter(key, _ => new FixedWindowRateLimiterOptions
                {
                    PermitLimit = enrollment ? 10 : 120, Window = TimeSpan.FromMinutes(1), QueueLimit = 0
                });
            });
        });
        var app = builder.Build();
        var browser = new BrowserAuthentication(certificate);
        var commands = new RemoteCommands(device, scheduler.Activity);
        var lanWake = transport == RemoteTransport.Bluetooth ? null : wakeRelay;
        var desktopPort = transport == RemoteTransport.Bluetooth ? null : remoteDesktopPort;
        app.Use(async (context, next) =>
        {
            if (context.Request.Path.Value is "/api/v1/pair" or "/api/v1/pair/qr" or "/api/v1/browser/pair" or "/api/v1/status")
            {
                var operation = context.Request.Path == "/api/v1/status" ? "Status" : "Pairing";
                var supplied = context.Request.Headers["X-TapMyPC-Request-Id"].ToString();
                var requestId = Guid.TryParseExact(supplied, "N", out var parsed) ? parsed.ToString("N") : Guid.NewGuid().ToString("N");
                var source = context.Connection.RemoteIpAddress?.ToString() ?? "unknown";
                var timer = System.Diagnostics.Stopwatch.StartNew();
                context.Response.Headers["X-TapMyPC-Request-Id"] = requestId;
                context.Response.OnCompleted(() =>
                {
                    connectionResult?.Invoke(operation, context.Response.StatusCode, requestId, source, timer.ElapsedMilliseconds);
                    return Task.CompletedTask;
                });
            }
            context.Response.Headers.CacheControl = "no-store";
            context.Response.Headers["X-Content-Type-Options"] = "nosniff";
            context.Response.Headers["Referrer-Policy"] = "no-referrer";
            context.Response.Headers["Content-Security-Policy"] = "default-src 'self'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; frame-ancestors 'none'; form-action 'self'";
            // Prevent cross-site browser requests and DNS-rebinding Host values. Native clients can omit Origin.
            var host = context.Request.Host.Host;
            if ((host != address.ToString() && !(IPAddress.IsLoopback(address) && host == "localhost")) ||
                (context.Request.Host.Port ?? 443) != context.Connection.LocalPort)
            { context.Response.StatusCode = 400; return; }
            var origin = context.Request.Headers.Origin.ToString();
            if (origin.Length > 0 && origin != $"https://{context.Request.Host}")
            { context.Response.StatusCode = 403; return; }
            try { await next(); }
            catch (Exception ex) when (!context.Response.HasStarted)
            {
                var status = ex switch
                {
                    UnauthorizedAccessException => 401,
                    ArgumentException or BadHttpRequestException => 400,
                    NotSupportedException => 422,
                    InvalidOperationException => 409,
                    _ => 500
                };
                context.Response.StatusCode = status;
                await context.Response.WriteAsJsonAsync(new { error = status == 500 ? "Windows could not complete this command. Check the PC and try again." : ex.Message });
            }
        });
        app.UseRateLimiter();
        app.Use(async (context, next) =>
        {
            if (allowRequest is not null && !allowRequest()) { context.Response.StatusCode = 403; return; }
            if (context.Request.Path.StartsWithSegments("/api") && context.Request.Path != "/api/v1/pair" && context.Request.Path != "/api/v1/pair/qr" && context.Request.Path != "/api/v1/browser/pair")
            {
                var auth = context.Request.Headers.Authorization.ToString();
                // Explicit bearer credentials take precedence; never fall back to a cookie on a bad bearer.
                var credential = auth.Length > 0
                    ? auth.StartsWith("Bearer ", StringComparison.Ordinal) ? auth[7..] : null
                    : browser.Read(context);
                if (credential is null ||
                    pairing.Authenticate(credential, transport, ReadDeviceName(context.Request.Headers["X-TapMyPC-Device-Name"].ToString())) is not { } clientId)
                { context.Response.StatusCode = 401; await context.Response.WriteAsJsonAsync(new { error = "Pair this device with the PC." }); return; }
                context.Items[ClientIdKey] = clientId;
            }
            await next();
        });
        browser.Map(app, pairing);
        if (desktopPort is { } remotePort)
        {
            app.UseWebSockets();
            app.MapGet(RemoteDesktopEndpoint.Path, (HttpContext context) =>
                RemoteDesktopEndpoint.RunAsync(context, (Guid)context.Items[ClientIdKey]!, pairing,
                    remotePort, scheduler.Activity, app.Lifetime.ApplicationStopping));
            if (remoteDesktopAudio is not null)
                app.MapGet(RemoteDesktopAudioEndpoint.Path, (HttpContext context) =>
                    RemoteDesktopAudioEndpoint.RunAsync(context, (Guid)context.Items[ClientIdKey]!, pairing,
                        remoteDesktopAudio, scheduler.Activity, app.Lifetime.ApplicationStopping));
        }
        foreach (var (path, file, contentType) in new[] { ("/", "index.html", "text/html"), ("/app.js", "app.js", "text/javascript"), ("/styles.css", "styles.css", "text/css") })
        {
            app.MapGet(path, async context =>
            {
                context.Response.ContentType = contentType;
                await using var stream = typeof(ApiHost).Assembly.GetManifestResourceStream($"TapMyPC.Api.wwwroot.{file}")!;
                await stream.CopyToAsync(context.Response.Body, context.RequestAborted);
            });
        }
        app.MapPost("/api/v1/pair", (PairRequest request) =>
            Results.Ok(new { token = pairing.Pair(request.Code ?? "", request.Name ?? ""), networkConnection = networkConnection?.Invoke() }));
        app.MapPost("/api/v1/pair/qr", (QrPairRequest request) =>
            Results.Ok(new { token = pairing.PairQr(request.Secret ?? "", request.Name ?? ""), networkConnection = networkConnection?.Invoke() }));
        app.MapGet("/api/v1/status", async (HttpContext context) =>
        {
            var capabilities = device.Capabilities;
            AudioState? audio = null;
            try { if (capabilities.Audio) audio = device.ReadAudio(); } catch { capabilities = capabilities with { Audio = false }; }
            var bluetoothState = bluetooth is null ? new BluetoothStatus(false, false, BluetoothRadioState.Unavailable, "Bluetooth control is unavailable.") : await bluetooth.ReadAsync();
            var desktopEnabled = desktopPort.HasValue && pairing.AllowsRemoteDesktop((Guid)context.Items[ClientIdKey]!);
            return Results.Ok(new { serverVersion = typeof(ApiHost).Assembly.GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion, wakeRelayAvailable = lanWake?.IsAvailable == true, bluetooth = bluetoothState, bluetoothConnection = bluetoothConnection?.Invoke(), networkConnection = networkConnection?.Invoke(), pcName = Environment.MachineName, capabilities, remoteDesktopEnabled = desktopEnabled,
                remoteDesktopAudioEnabled = desktopEnabled && remoteDesktopAudio is not null
                    ? pairing.AllowsRemoteDesktopAudio((Guid)context.Items[ClientIdKey]!) : (bool?)null,
                remoteDesktopRevision = desktopEnabled ? remoteDesktopRevision?.Invoke() : null, supportsImmediatePower = true, audio, scheduler = scheduler.State, activity = scheduler.Activity.Recent, serverTime = DateTimeOffset.UtcNow });
        });
        app.MapPost("/api/v1/wake", async (WakeRequest request, CancellationToken cancellation) =>
        {
            if (lanWake is null) throw new NotSupportedException("Use the browser remote on a PC with local network connections enabled.");
            return Results.Ok(new { accepted = true, feedback = await lanWake.WakeAsync(request.Mac, cancellation) });
        });
        app.MapGet("/api/v1/monitoring", async (CancellationToken cancellation) =>
        {
            var snapshot = monitoring is null ? null : await monitoring.ReadAsync(cancellation);
            return Results.Ok(new { snapshot, stale = snapshot?.IsStaleAt(DateTimeOffset.UtcNow) ?? false });
        });
        app.MapPut("/api/v1/audio/volume", (VolumeRequest request) =>
        {
            return Results.Ok(new { accepted = true, feedback = commands.SetVolume(request.Volume) });
        });
        app.MapPut("/api/v1/audio/mute", (MuteRequest request) => Results.Ok(new { accepted = true, feedback = commands.SetMute(request.Muted) }));
        app.MapPost("/api/v1/audio/step", (VolumeStepRequest request) => Results.Ok(new { accepted = true, feedback = commands.StepVolume(request.Direction) }));
        app.MapPost("/api/v1/media", (MediaRequest request) =>
        {
            return Results.Ok(new { accepted = true, feedback = commands.Media(request.Action) });
        });
        app.MapPost("/api/v1/display/off", () => Results.Ok(new { accepted = true, feedback = commands.DisplaysOff() }));
        app.MapPut("/api/v1/bluetooth", async (BluetoothRequest request) =>
        {
            if (transport == RemoteTransport.Bluetooth) throw new NotSupportedException("Switch to local network or Tailscale to change the PC's Bluetooth radio.");
            if (bluetooth is null) throw new NotSupportedException("Bluetooth control is unavailable.");
            return Results.Ok(new { accepted = true, feedback = await new BluetoothCommands(bluetooth, scheduler.Activity).SetEnabledAsync(request.Enabled) });
        });
        var hardware = new HardwareCommands(scheduler.Activity);
        app.MapGet("/api/v1/audio/outputs", () => Results.Ok(outputs?.List() ?? Array.Empty<AudioOutput>()));
        app.MapPut("/api/v1/audio/output", async (AudioOutputRequest request) =>
        {
            if (outputs is null) throw new NotSupportedException("Audio output switching is unavailable.");
            return Results.Ok(new { accepted = true, feedback = await hardware.SelectOutputAsync(outputs, request.Id ?? "") });
        });
        app.MapGet("/api/v1/shortcuts", () => Results.Ok(shortcuts?.List() ?? Array.Empty<ShortcutSummary>()));
        app.MapPost("/api/v1/shortcuts/{id:guid}/launch", (Guid id) =>
        {
            if (shortcuts is null) throw new NotSupportedException("Shortcuts are unavailable.");
            return Results.Ok(new { accepted = true, feedback = shortcuts.Launch(id) });
        });
        app.MapGet("/api/v1/monitors", async () => Results.Ok(monitors is null ? Array.Empty<MonitorStatus>() : await monitors.ListAsync()));
        app.MapPut("/api/v1/monitors/brightness", async (MonitorBrightnessRequest request) =>
        {
            if (monitors is null) throw new NotSupportedException("Monitor controls are unavailable.");
            return Results.Ok(new { accepted = true, feedback = await hardware.SetBrightnessAsync(monitors, request.Id ?? "", request.Brightness) });
        });
        app.MapPut("/api/v1/monitors/power", async (MonitorPowerRequest request) =>
        {
            if (monitors is null) throw new NotSupportedException("Monitor controls are unavailable.");
            return Results.Ok(new { accepted = true, feedback = await hardware.SetMonitorPowerAsync(monitors, request.Id ?? "", request.Enabled) });
        });
        app.MapPost("/api/v1/power", (PowerRequest request, HttpResponse response) =>
        {
            if (!request.Confirmed) throw new ArgumentException("Power actions require explicit confirmation.");
            if (request.DelaySeconds == 0)
            {
                var (feedback, dispatch) = scheduler.PrepareImmediate(request.Action);
                // Sleep and hibernate may drop the connection as soon as Windows accepts the request.
                response.OnCompleted(() => { _ = Task.Run(dispatch); return Task.CompletedTask; });
                return Results.Accepted(value: new { accepted = true, feedback });
            }
            return Results.Accepted(value: scheduler.Schedule(request.Action, request.DelaySeconds));
        });
        app.MapDelete("/api/v1/power/{id:guid}", (Guid id) => scheduler.Cancel(id) ? Results.Ok(new { canceled = true }) : Results.NotFound(new { error = "Timer is no longer pending." }));
        try { await app.StartAsync(cancellationToken); return app; }
        catch { await app.DisposeAsync(); throw; }
    }
}
