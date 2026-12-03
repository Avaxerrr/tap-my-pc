using System.Diagnostics;
using System.Net.Security;
using System.Net.Sockets;
using System.Net.WebSockets;
using System.Security.Authentication;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using System.Text.Json;

// Isolated fixture: never reads production settings or enumerates unrelated keys.
var audioMode = args.Length == 2 && args[0] == "--host-audio";
var hardwareMode = args.Length == 2 && args[0] == "--host-hardware";
var pairingMode = args.Length == 2 && args[0] == "--host-pairing";
var viewerAudioMode = args.Length == 2 && args[0] == "--host-viewer-audio";
var nativeCaptureMode = args.Length == 2 && args[0] == "--host-native-capture";
var provisionMode = args.Length == 2 && args[0] == "--host-provision";
var serviceMode = args.Length == 2 && args[0] == "--host-service";
var idleMode = args.Length == 2 && args[0] == "--host-idle";
var idleSeconds = int.TryParse(Environment.GetEnvironmentVariable("TAPMYPC_RUST_IDLE_SECONDS"), out var requestedIdle) && requestedIdle is >= 60 and <= 300 ? requestedIdle : 60;
var identityMode = args.Length == 2 && args[0] == "--host-identity";
var ownedDashboardMode = args.Length == 2 && args[0] == "--host-owned-dashboard";
var viewerMode = args.Length == 2 && (args[0] == "--host-viewer" || viewerAudioMode);
var lifecycleMode = pairingMode || viewerMode;
var previewMode = args.Length == 2 && args[0] == "--preview";
var dashboardMode = previewMode || args.Length == 2 && args[0] == "--host-dashboard";
var renewalMode = args.Length == 2 && args[0] == "--host-renewal";
var feedbackMode = args.Length == 2 && args[0] == "--host-feedback";
var controlsMode = args.Length == 2 && (args[0] == "--host-controls" || feedbackMode);
var hostMode = args.Length == 2 && (args[0] == "--host" || audioMode || hardwareMode || lifecycleMode || controlsMode || dashboardMode || renewalMode || nativeCaptureMode || provisionMode || serviceMode || idleMode || identityMode || ownedDashboardMode);
var controlsExercised = false;
var audioExercised = false;
if (args.Length != 1 && !hostMode) throw new ArgumentException("Pass probe executable, or --host host-executable.");
var executable = Path.GetFullPath(args[^1]);
if (!File.Exists(executable)) throw new FileNotFoundException("Build the Rust probe first.");
var directory = Path.Combine(Path.GetTempPath(), "TapMyPC-rust-tls-" + Guid.NewGuid().ToString("N"));
Directory.CreateDirectory(directory);
var owned = new List<X509Certificate2>();
var newIdentityNames = new List<string>();
var keyName = "TapMyPC-rust-fixture-" + Guid.NewGuid().ToString("N");
using var key = CngKey.Create(CngAlgorithm.Rsa, keyName, new CngKeyCreationParameters
{
    Provider = CngProvider.MicrosoftSoftwareKeyStorageProvider,
    ExportPolicy = CngExportPolicies.None,
    KeyUsage = CngKeyUsages.Signing | CngKeyUsages.Decryption,
    Parameters = { new CngProperty("Length", BitConverter.GetBytes(2048), CngPropertyOptions.None) }
});
using var rsa = new RSACng(key);
try
{
    if (key.ExportPolicy != CngExportPolicies.None) throw new Exception("Fixture key is exportable.");
    var initial = Issue(DateTimeOffset.UtcNow.AddDays(-350), DateTimeOffset.UtcNow.AddDays(15));
    if (serviceMode) { ReadService(); return; }
    if (identityMode) { LiveIdentity(initial); return; }
    if (ownedDashboardMode) { OwnedDashboard(initial); return; }
    if (idleMode || feedbackMode) { HostExchange(initial, Pin(initial)); return; }
    if (nativeCaptureMode) { NativeCapture(initial); return; }
    if (provisionMode) { RustProvision(abort: true); using var created = RustProvision() ?? throw new Exception("No provisioned identity"); HostExchange(created, Pin(created)); return; }
    var pin = Pin(initial);
    if (hostMode && !lifecycleMode && !renewalMode) HostExchange(initial, pin); else if (!lifecycleMode && !renewalMode) Exchange(initial, pin, true, "original leaf");
    if (previewMode) return;
    var renewed = Issue(DateTimeOffset.UtcNow.AddMinutes(-5), DateTimeOffset.UtcNow.AddYears(1));
    if (initial.Thumbprint == renewed.Thumbprint || !pin.SequenceEqual(Pin(renewed)))
        throw new Exception("Renewal did not replace leaf while retaining key.");
    if (renewalMode) { RustRenew(initial, abort: true); HostExchange(RustRenew(initial),pin); }
    else if (lifecycleMode) PairingLifecycle(initial, renewed, pin);
    else if (hostMode) HostExchange(renewed, pin);
    else { Exchange(renewed, pin, true, "renewed leaf, original SPKI pin"); Exchange(renewed, RandomNumberGenerator.GetBytes(32), false, "wrong pin"); }
    var expired = Issue(DateTimeOffset.UtcNow.AddDays(-365), DateTimeOffset.UtcNow.AddDays(-1));
    if (renewalMode) HostExchange(RustRenew(expired),pin);
    else if (hostMode && !lifecycleMode) HostExchange(expired, pin, true); else if (!lifecycleMode) Exchange(expired, pin, false, "expired leaf with matching pin");
    Console.WriteLine(hostMode ? "PASS: async HTTPS status host, renewal, pin/auth rejection, stalled peer recovery and shutdown checks." : "PASS: 3 handshake cases and expired-certificate preflight; non-exportable key; same-key renewal retained SPKI and changed leaf.");
}

finally
{
    using var store = new X509Store(StoreName.My, StoreLocation.CurrentUser);
    store.Open(OpenFlags.ReadWrite);
    foreach (var certificate in store.Certificates.OfType<X509Certificate2>().Where(c => c.Subject == "CN=" + keyName || newIdentityNames.Any(name => c.Subject == "CN=" + name)).ToArray())
    { store.Remove(certificate); certificate.Dispose(); }
    foreach (var certificate in owned) { store.Remove(certificate); certificate.Dispose(); }
    foreach (var name in newIdentityNames)
    {
        try { using var created = CngKey.Open(name, CngProvider.MicrosoftSoftwareKeyStorageProvider); created.Delete(); }
        catch (CryptographicException) { /* A failed, uncommitted Rust identity already cleans itself. */ }
    }
    key.Delete();
    // The fixture may own one isolated state subdirectory even on a failed test.
    var stateDirectory = Path.Combine(directory, "isolated-state");
    if (Directory.Exists(stateDirectory)) { foreach (var file in Directory.EnumerateFiles(stateDirectory)) File.Delete(file); Directory.Delete(stateDirectory); }
    foreach (var file in Directory.EnumerateFiles(directory)) File.Delete(file);
    Directory.Delete(directory);
    Console.WriteLine("Fixture certificates, key, and temporary files removed.");
}

void ReadService()
{
    var result = Path.Combine(directory, "service-result.json");
    var start = new ProcessStartInfo(executable) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardError = true };
    start.ArgumentList.Add("--service-status-isolated"); start.ArgumentList.Add(result);
    using var process = Process.Start(start) ?? throw new Exception("Service inventory did not start.");
    if (!process.WaitForExit(15000)) { process.Kill(); process.WaitForExit(); throw new Exception("Service inventory timed out."); }
    if (process.ExitCode != 0) throw new Exception("Service inventory failed: " + process.StandardError.ReadToEnd());
    using var json = JsonDocument.Parse(File.ReadAllText(result)); var actual = json.RootElement;
    var expected = TapMyPC.Windows.RemoteDesktop.RemoteDesktopSetup.ReadStatusAsync().GetAwaiter().GetResult();
    if (actual.GetProperty("installed").GetBoolean() != expected.Installed || actual.GetProperty("running").GetBoolean() != expected.Running
        || actual.GetProperty("configured").GetBoolean() != expected.Configured || actual.GetProperty("serviceState").GetString() != expected.ServiceState
        || actual.GetProperty("captureSettings").GetProperty("maxFps").GetInt32() != expected.CaptureSettings.MaxFps
        || actual.GetProperty("captureSettings").GetProperty("keepWallpaper").GetBoolean() != expected.CaptureSettings.KeepWallpaper)
        throw new Exception("Rust service/configuration inventory differs from existing C# implementation.");
    if (actual.GetProperty("hasLocalListener").GetBoolean() && !expected.HasLocalListener) throw new Exception("Rust incorrectly accepted a non-local VNC listener.");
    Console.WriteLine("PASS: read-only VNC service/path/configuration/settings match existing C# implementation; Rust additionally checks TCP listener process ownership. No service or firewall changes.");
}

void OwnedDashboard(X509Certificate2 certificate)
{
    foreach (var missing in new[] { false, true })
    {
        var host = executable;
        if (missing) { host = Path.Combine(directory, "missing-gui-host.exe"); File.Copy(executable, host); }
        var config = Path.Combine(directory, Guid.NewGuid() + ".json"); var ready = config + ".ready";
        var token = Convert.ToHexString(RandomNumberGenerator.GetBytes(32));
        File.WriteAllText(config, JsonSerializer.Serialize(new { fixtureOnly = true, certificateThumbprint = certificate.Thumbprint,
            tokenHash = Convert.ToHexString(SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(token))), runSeconds = 8 }));
        var start = new ProcessStartInfo(host) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardError = true };
        start.ArgumentList.Add("--fixture"); start.ArgumentList.Add(config); start.ArgumentList.Add(ready);
        using var process = Process.Start(start) ?? throw new Exception("Owned GUI fixture did not start.");
        try
        {
            JsonElement? info = null; var watch = Stopwatch.StartNew();
            while (info is null && !process.HasExited && watch.Elapsed < TimeSpan.FromSeconds(5)) {
                try { using var doc = JsonDocument.Parse(File.ReadAllText(ready)); info = doc.RootElement.Clone(); }
                catch (Exception error) when (error is IOException or JsonException) { Thread.Sleep(10); }
            }
            if (info is null) throw new Exception("Owned GUI readiness failed.");
            var pipeName = info.Value.GetProperty("localPipe").GetString()![9..];
            using (var pipe = new System.IO.Pipes.NamedPipeClientStream(".", pipeName, System.IO.Pipes.PipeDirection.InOut, System.IO.Pipes.PipeOptions.Asynchronous)) {
                pipe.Connect(2000); CheckOwnerOnlyAcl(System.IO.Pipes.PipesAclExtensions.GetAccessControl(pipe));
                using var writer = new StreamWriter(pipe, new System.Text.UTF8Encoding(false), leaveOpen: true) { AutoFlush = true };
                writer.WriteLine("{\"command\":\"openDashboard\"}");
                using var reader = new StreamReader(pipe, leaveOpen: true);
                using var reply = JsonDocument.Parse(reader.ReadLineAsync().WaitAsync(TimeSpan.FromSeconds(3)).GetAwaiter().GetResult()!);
                if (!reply.RootElement.GetProperty("ok").GetBoolean()) throw new Exception("Open dashboard IPC denied.");
            }
            using var handler = new HttpClientHandler { UseProxy = false, ServerCertificateCustomValidationCallback = (_, leaf, _, _) => leaf is not null && Pin(leaf).SequenceEqual(Pin(certificate)) };
            using var client = new HttpClient(handler) { BaseAddress = new Uri(info.Value.GetProperty("address").GetString()!), Timeout = TimeSpan.FromSeconds(3) };
            JsonElement Status() {
                using var request = new HttpRequestMessage(HttpMethod.Get, "/api/v1/status"); request.Headers.TryAddWithoutValidation("Authorization", "Bearer " + token);
                using var response = client.Send(request); response.EnsureSuccessStatusCode();
                using var doc = JsonDocument.Parse(response.Content.ReadAsStringAsync().GetAwaiter().GetResult()); return doc.RootElement.Clone();
            }
            if (missing)
            {
                watch.Restart();
                while (!Status().GetProperty("activity").EnumerateArray().Any(n => n.GetProperty("title").GetString() == "Settings" && n.GetProperty("phase").GetString() == "Failed")) {
                    if (watch.Elapsed > TimeSpan.FromSeconds(4)) throw new Exception("Missing GUI did not report a failure while retaining API."); Thread.Sleep(100);
                }
                if (process.HasExited) throw new Exception("Missing GUI terminated the host.");
            }
            else
            {
                int? childId = null; watch.Restart();
                while (childId is null) {
                    using var search = new System.Management.ManagementObjectSearcher($"SELECT ProcessId FROM Win32_Process WHERE ParentProcessId={process.Id} AND Name='tapmypc-desktop.exe'");
                    using var results = search.Get();
                    foreach (System.Management.ManagementObject row in results) { using (row) childId = Convert.ToInt32(row["ProcessId"]); }
                    if (watch.Elapsed > TimeSpan.FromSeconds(4)) throw new Exception("Owned settings child did not start.");
                    if (childId is null) Thread.Sleep(50);
                }
                using var child = Process.GetProcessById(childId.Value);
                watch.Restart();
                while (Directory.GetFiles(directory, "owned-dashboard-*.json").Length == 0) {
                    if (watch.Elapsed > TimeSpan.FromSeconds(4)) throw new Exception("Owned hidden renderer did not connect/render."); Thread.Sleep(50);
                }
                using var rendered = JsonDocument.Parse(File.ReadAllText(Directory.GetFiles(directory, "owned-dashboard-*.json").Single()));
                if (!rendered.RootElement.GetProperty("connected").GetBoolean() || child.HasExited) throw new Exception("Owned renderer did not remain alive for lifetime test.");
                Status();
                if (!process.WaitForExit(12000) || process.ExitCode != 0 || !child.WaitForExit(3000)) throw new Exception("Host exit orphaned its settings renderer.");
            }
            if (!process.WaitForExit(12000) || process.ExitCode != 0) throw new Exception("Owned GUI host failed to stop.");
        }
        finally { if (!process.HasExited) { process.Kill(); process.WaitForExit(); } if (process.ExitCode != 0) Console.Error.WriteLine(process.StandardError.ReadToEnd()); }
    }
    Console.WriteLine("PASS: hidden owned renderer renders with IPC, host exit terminates only its owned GUI, and missing GUI reports failure without stopping authenticated API. No production state.");
}

void LiveIdentity(X509Certificate2 original)
{
    using var backend = new MockVncBackend(true);
    var resetName = "TapMyPC-Rust-" + Guid.NewGuid(); newIdentityNames.Add(resetName);
    var statePath = Path.Combine(directory, "isolated-state");
    var config = Path.Combine(directory, "live-identity.json"); var ready = config + ".ready";
    File.WriteAllText(config, JsonSerializer.Serialize(new { fixtureOnly = true, identityFixture = true, newIdentityName = resetName,
        certificateThumbprint = original.Thumbprint, pairingDirectory = statePath, initializePairing = true,
        simulatedControls = true, viewerPort = backend.Port, runSeconds = 35 }));
    var start = new ProcessStartInfo(executable) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardError = true };
    start.ArgumentList.Add("--fixture"); start.ArgumentList.Add(config); start.ArgumentList.Add(ready);
    using var process = Process.Start(start) ?? throw new Exception("Live identity fixture did not start.");
    try
    {
        JsonElement? readiness = null; var watch = Stopwatch.StartNew();
        while (readiness is null && !process.HasExited && watch.Elapsed < TimeSpan.FromSeconds(10)) {
            try { using var doc = JsonDocument.Parse(File.ReadAllText(ready)); readiness = doc.RootElement.Clone(); }
            catch (Exception error) when (error is IOException or JsonException) { Thread.Sleep(10); }
        }
        if (readiness is null) throw new Exception("Live identity readiness failed.");
        var address = readiness.Value.GetProperty("address").GetString()!;
        var pipeName = readiness.Value.GetProperty("localPipe").GetString()![9..];
        JsonElement Local(object command, bool expected = true) {
            using var pipe = new System.IO.Pipes.NamedPipeClientStream(".", pipeName, System.IO.Pipes.PipeDirection.InOut, System.IO.Pipes.PipeOptions.Asynchronous);
            pipe.Connect(2000); CheckOwnerOnlyAcl(System.IO.Pipes.PipesAclExtensions.GetAccessControl(pipe));
            using var writer = new StreamWriter(pipe, new System.Text.UTF8Encoding(false), leaveOpen: true) { AutoFlush = true };
            writer.WriteLine(JsonSerializer.Serialize(command));
            using var reader = new StreamReader(pipe, leaveOpen: true);
            using var doc = JsonDocument.Parse(reader.ReadLineAsync().WaitAsync(TimeSpan.FromSeconds(5)).GetAwaiter().GetResult()!);
            if (doc.RootElement.GetProperty("ok").GetBoolean() != expected) throw new Exception("Unexpected local identity result.");
            return doc.RootElement.Clone();
        }
        var oldPin = Pin(original); var rejectedOldPin = false; string? observedThumbprint = null;
        HttpClient Client(byte[] expected) {
            var handler = new HttpClientHandler { UseProxy = false };
            handler.ServerCertificateCustomValidationCallback = (_, leaf, _, _) => {
                var matches = leaf is not null && CryptographicOperations.FixedTimeEquals(Pin(leaf), expected)
                    && leaf.NotBefore.ToUniversalTime() <= DateTime.UtcNow && leaf.NotAfter.ToUniversalTime() > DateTime.UtcNow;
                if (!matches && expected.SequenceEqual(oldPin)) rejectedOldPin = true;
                if (matches) observedThumbprint = leaf!.Thumbprint;
                return matches;
            };
            return new HttpClient(handler) { BaseAddress = new Uri(address), Timeout = TimeSpan.FromSeconds(5) };
        }
        JsonElement Send(HttpClient client, string path, object? body = null, string? token = null, int expected = 200) {
            using var request = new HttpRequestMessage(body is null ? HttpMethod.Get : HttpMethod.Post, path);
            if (token is not null) request.Headers.TryAddWithoutValidation("Authorization", "Bearer " + token);
            if (body is not null) request.Content = new StringContent(JsonSerializer.Serialize(body), System.Text.Encoding.UTF8, "application/json");
            using var response = client.Send(request);
            if ((int)response.StatusCode != expected) throw new Exception("Unexpected live identity HTTP result: " + (int)response.StatusCode);
            using var doc = JsonDocument.Parse(response.Content.ReadAsStringAsync().GetAwaiter().GetResult()); return doc.RootElement.Clone();
        }
        using var oldClient = Client(oldPin);
        var state = Local(new { command = "state" }).GetProperty("result");
        var invitation = state.GetProperty("invitation");
        var token = Send(oldClient, "/api/v1/pair/qr", new { secret = invitation.GetProperty("secret").GetString(), name = "Identity fixture" }).GetProperty("token").GetString()!;
        var clientId = Local(new { command = "state" }).GetProperty("result").GetProperty("clients")[0].GetProperty("id").GetString();
        Local(new { command = "permissions", id = clientId, desktop = true, audio = false });
        var pending = Send(oldClient, "/api/v1/power", new { action = "Lock", delaySeconds = 60, confirmed = true }, token, 202);
        var timerId = pending.GetProperty("id").GetString();
        using var viewer = OpenViewer(address, oldPin, token); ViewerBytes(viewer, 12);
        using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(15));
        viewer.SendAsync(new ArraySegment<byte>(System.Text.Encoding.UTF8.GetBytes("viewer-ready")), WebSocketMessageType.Text, true, deadline.Token).GetAwaiter().GetResult();
        var renewed = Local(new { command = "renewIdentity" }).GetProperty("result").GetProperty("identity");
        if (renewed.GetProperty("keyPin").GetString() != Convert.ToHexString(oldPin) || renewed.GetProperty("certificateThumbprint").GetString() == original.Thumbprint) throw new Exception("Live renewal changed key or retained old leaf.");
        var status = Send(oldClient, "/api/v1/status", token: token);
        if (observedThumbprint != renewed.GetProperty("certificateThumbprint").GetString() || status.GetProperty("scheduler").GetProperty("pending").GetProperty("id").GetString() != timerId) throw new Exception("Live TLS or timer did not retain renewal state.");
        void Echo() {
            var bytes = System.Text.Encoding.ASCII.GetBytes("PING");
            viewer.SendAsync(new ArraySegment<byte>(bytes), WebSocketMessageType.Binary, true, deadline.Token).GetAwaiter().GetResult();
            if (!ViewerBytes(viewer, 4).SequenceEqual(bytes)) throw new Exception("Viewer did not survive same-key operation.");
        }
        Echo();
        var oldKeyPin = Convert.ToHexString(oldPin);
        Local(new { command = "resetIdentity", confirmed = false, expectedKeyPin = oldKeyPin }, false);
        Local(new { command = "resetIdentity", confirmed = true, expectedKeyPin = new string('0', 64) }, false);
        var stateFile = Path.Combine(statePath, "pairing-state.json"); var savedFile = stateFile + ".held";
        File.Move(stateFile, savedFile); Directory.CreateDirectory(stateFile);
        try { Local(new { command = "resetIdentity", confirmed = true, expectedKeyPin = oldKeyPin }, false); }
        finally { Directory.Delete(stateFile); File.Move(savedFile, stateFile); }
        if (CngKey.Exists(resetName, CngProvider.MicrosoftSoftwareKeyStorageProvider)) throw new Exception("Failed reset left a new key behind.");
        if (Send(oldClient, "/api/v1/status", token: token).GetProperty("scheduler").GetProperty("pending").GetProperty("id").GetString() != timerId) throw new Exception("Failed reset changed timer.");
        Echo();
        var reset = Local(new { command = "resetIdentity", confirmed = true, expectedKeyPin = oldKeyPin }).GetProperty("result");
        var next = reset.GetProperty("identity"); var nextPin = Convert.FromHexString(next.GetProperty("keyPin").GetString()!);
        if (nextPin.SequenceEqual(oldPin) || reset.GetProperty("keyName").GetString() != resetName) throw new Exception("Explicit reset did not publish a new owned key.");
        ViewerClosed(viewer);
        using var current = Client(nextPin);
        Send(current, "/api/v1/status", token: token, expected: 401);
        try { oldClient.GetAsync("/api/v1/status").GetAwaiter().GetResult().Dispose(); throw new Exception("Old SPKI accepted after reset."); }
        catch (HttpRequestException) when (rejectedOldPin) { }
        Local(new { command = "resetIdentity", confirmed = true, expectedKeyPin = oldKeyPin }, false);
        var after = Local(new { command = "state" }).GetProperty("result");
        if (after.GetProperty("clients").GetArrayLength() != 0 || after.GetProperty("invitation").ValueKind != JsonValueKind.Null
            || after.GetProperty("scheduler").GetProperty("pending").GetProperty("id").GetString() != timerId) throw new Exception("Reset revived access/invitation or interrupted timer.");
        var fresh = Local(new { command = "openPairing" }).GetProperty("result").GetProperty("invitation");
        using var browserRequest = new HttpRequestMessage(HttpMethod.Post, "/api/v1/browser/pair");
        browserRequest.Headers.TryAddWithoutValidation("X-TapMyPC-Browser", "1"); browserRequest.Headers.TryAddWithoutValidation("Origin", address);
        browserRequest.Content = new StringContent(JsonSerializer.Serialize(new { code = fresh.GetProperty("code").GetString(), name = "Repaired browser" }), System.Text.Encoding.UTF8, "application/json");
        using var paired = current.Send(browserRequest); paired.EnsureSuccessStatusCode();
        var cookie = paired.Headers.GetValues("Set-Cookie").Single();
        if (!cookie.StartsWith("__Host-TapMyPC-" + Convert.ToHexString(nextPin)[..24] + "-", StringComparison.Ordinal)) throw new Exception("Browser cookie identity did not rotate.");
        var repaired = cookie.Split(';')[0].Split('=', 2)[1];
        if (Send(current, "/api/v1/status", token: repaired).GetProperty("scheduler").GetProperty("pending").GetProperty("id").GetString() != timerId) throw new Exception("Repaired client lost timer.");
        Local(new { command = "cancelTimer", id = timerId });
        if (!process.WaitForExit(40000) || process.ExitCode != 0) throw new Exception("Live identity host did not stop cleanly.");
        // Delete only the known disposable reset key, retaining its public cert/state.
        using (var lost = CngKey.Open(resetName, CngProvider.MicrosoftSoftwareKeyStorageProvider)) lost.Delete();
        var recoveryName = "TapMyPC-Rust-" + Guid.NewGuid(); newIdentityNames.Add(recoveryName);
        var reservation = new TcpListener(System.Net.IPAddress.Loopback, 0); reservation.Start();
        var extraPort = ((System.Net.IPEndPoint)reservation.LocalEndpoint).Port; reservation.Stop();
        var recoveryConfig = Path.Combine(directory, "recovery.json"); var recoveryReady = recoveryConfig + ".ready";
        File.WriteAllText(recoveryConfig, JsonSerializer.Serialize(new { fixtureOnly = true, identityFixture = true,
            newIdentityName = recoveryName, certificateThumbprint = next.GetProperty("certificateThumbprint").GetString(),
            pairingDirectory = statePath, initializePairing = false, runSeconds = 12,
            network = new { enabled = true, selected = "127.0.0.1", port = extraPort, tailscale = false, bluetooth = false } }));
        var recoveryStart = new ProcessStartInfo(executable) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardError = true };
        recoveryStart.ArgumentList.Add("--fixture"); recoveryStart.ArgumentList.Add(recoveryConfig); recoveryStart.ArgumentList.Add(recoveryReady);
        using var recovery = Process.Start(recoveryStart) ?? throw new Exception("Recovery fixture did not start.");
        try
        {
            JsonElement? recoveredReady = null; watch.Restart();
            while (recoveredReady is null && !recovery.HasExited && watch.Elapsed < TimeSpan.FromSeconds(8)) {
                try { using var doc = JsonDocument.Parse(File.ReadAllText(recoveryReady)); recoveredReady = doc.RootElement.Clone(); }
                catch (Exception error) when (error is IOException or JsonException) { Thread.Sleep(10); }
            }
            if (recoveredReady is null) throw new Exception("Missing key prevented local recovery startup.");
            address = recoveredReady.Value.GetProperty("address").GetString()!;
            pipeName = recoveredReady.Value.GetProperty("localPipe").GetString()![9..];
            var unavailable = Local(new { command = "state" }).GetProperty("result");
            if (unavailable.GetProperty("identity").GetProperty("ready").GetBoolean()
                || unavailable.GetProperty("clients").GetArrayLength() != 1
                || unavailable.GetProperty("network").GetProperty("snapshot").GetProperty("localAddress").ValueKind != JsonValueKind.Null)
                throw new Exception("Missing key enabled listeners or silently revoked/replaced authority.");
            Local(new { command = "openPairing" }, false);
            Local(new { command = "renewIdentity" }, false);
            if (CngKey.Exists(recoveryName, CngProvider.MicrosoftSoftwareKeyStorageProvider)) throw new Exception("Recovery silently created a key.");
            using var unavailableClient = Client(nextPin);
            try { unavailableClient.GetAsync("/api/v1/status").GetAwaiter().GetResult().Dispose(); throw new Exception("Broken identity served HTTPS."); }
            catch (HttpRequestException) { }
            var recovered = Local(new { command = "resetIdentity", confirmed = true, expectedKeyPin = Convert.ToHexString(nextPin) }).GetProperty("result").GetProperty("identity");
            var recoveredPin = Convert.FromHexString(recovered.GetProperty("keyPin").GetString()!);
            using var recoveredClient = Client(recoveredPin);
            var newInvite = Local(new { command = "openPairing" }).GetProperty("result").GetProperty("invitation");
            var recoveredToken = Send(recoveredClient, "/api/v1/pair/qr", new { secret = newInvite.GetProperty("secret").GetString(), name = "Recovered fixture" }).GetProperty("token").GetString()!;
            Send(recoveredClient, "/api/v1/status", token: repaired, expected: 401);
            Send(recoveredClient, "/api/v1/status", token: recoveredToken);
            watch.Restart();
            while (Local(new { command = "state" }).GetProperty("result").GetProperty("network").GetProperty("snapshot").GetProperty("localAddress").ValueKind == JsonValueKind.Null) {
                if (watch.Elapsed > TimeSpan.FromSeconds(3)) throw new Exception("Listeners did not recover after explicit reset.");
                Thread.Sleep(50);
            }
            Send(recoveredClient, "https://127.0.0.1:" + extraPort + "/api/v1/status", token: recoveredToken);
            if (!recovery.WaitForExit(15000) || recovery.ExitCode != 0) throw new Exception("Recovery fixture did not stop.");
            Console.WriteLine("PASS: missing private key retains local recovery and saved authority with HTTPS/listeners closed; no silent key/enrollment; explicit local reset restores TLS/listeners and requires re-pairing.");
        }
        finally { if (!recovery.HasExited) { recovery.Kill(); recovery.WaitForExit(); } if (recovery.ExitCode != 0) Console.Error.WriteLine(recovery.StandardError.ReadToEnd()); }
        Console.WriteLine("PASS: live same-key renewal updates TLS while viewer/timer survive; failed reset preserves access and cleans new key; explicit reset changes pin/cookie, closes viewer and revokes old clients while timer survives; stale/unconfirmed reset denied; re-pair succeeds. All power simulated, no production state.");
    }
    finally { if (!process.HasExited) { process.Kill(); process.WaitForExit(); } if (process.ExitCode != 0) Console.Error.WriteLine(process.StandardError.ReadToEnd()); }
}

X509Certificate2? RustProvision(bool abort = false)
{
    var name = "TapMyPC-Rust-" + Guid.NewGuid(); newIdentityNames.Add(name);
    var config = Path.Combine(directory, Guid.NewGuid() + ".json"); var result = config + ".result";
    File.WriteAllText(config, JsonSerializer.Serialize(new { fixtureOnly = true, certificateThumbprint = new string('0', 40), tokenHash = new string('0', 64), runSeconds = 5, newIdentityName = name }));
    var start = new ProcessStartInfo(executable) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardError = true };
    start.ArgumentList.Add(abort ? "--provision-abort-isolated" : "--provision-isolated"); start.ArgumentList.Add(config); start.ArgumentList.Add(result);
    using var process = Process.Start(start) ?? throw new Exception("Rust provisioning did not start.");
    if (!process.WaitForExit(10000)) { process.Kill(); process.WaitForExit(); throw new Exception("Rust provisioning timed out."); }
    if (process.ExitCode != 0) throw new Exception("Rust provisioning failed: " + process.StandardError.ReadToEnd());
    using var document = JsonDocument.Parse(File.ReadAllText(result)); var info = document.RootElement;
    if (info.GetProperty("keyName").GetString() != name) throw new Exception("Unexpected new key ownership.");
    using var store = new X509Store(StoreName.My, StoreLocation.CurrentUser); store.Open(OpenFlags.ReadOnly);
    if (abort)
    {
        if (store.Certificates.OfType<X509Certificate2>().Any(c => c.Subject == "CN=" + name)
            || CngKey.Exists(name, CngProvider.MicrosoftSoftwareKeyStorageProvider)) throw new Exception("Abandoned provisioning left its certificate/key behind.");
        Console.WriteLine("PASS: abandoned provisioning removed its owned certificate and persisted key.");
        return null;
    }
    var certificate = store.Certificates.OfType<X509Certificate2>().Single(c => c.Thumbprint == info.GetProperty("certificateThumbprint").GetString());
    using var privateKey = certificate.GetRSAPrivateKey();
    if (certificate.Subject != "CN=" + name || privateKey is not RSACng cng || cng.Key.ExportPolicy != CngExportPolicies.None || privateKey.KeySize != 2048
        || Convert.ToHexString(Pin(certificate)) != info.GetProperty("keyPin").GetString() || certificate.SignatureAlgorithm.Value != "1.2.840.113549.1.1.11")
        throw new Exception("New identity key/pin/policy mismatch.");
    var constraints = certificate.Extensions.OfType<X509BasicConstraintsExtension>().Single();
    var usage = certificate.Extensions.OfType<X509KeyUsageExtension>().Single();
    var eku = certificate.Extensions.OfType<X509EnhancedKeyUsageExtension>().Single();
    if (constraints.CertificateAuthority || !constraints.Critical || usage.KeyUsages != (X509KeyUsageFlags.DigitalSignature | X509KeyUsageFlags.KeyEncipherment)
        || !eku.EnhancedKeyUsages.Cast<Oid>().Any(oid => oid.Value == "1.3.6.1.5.5.7.3.1")) throw new Exception("New certificate extensions invalid.");
    var reader = new System.Formats.Asn1.AsnReader(certificate.RawData, System.Formats.Asn1.AsnEncodingRules.DER);
    var sequence = reader.ReadSequence(); var signed = sequence.ReadEncodedValue(); sequence.ReadEncodedValue();
    var signature = sequence.ReadBitString(out var unused);
    using var publicKey = certificate.GetRSAPublicKey()!;
    if (unused != 0 || !publicKey.VerifyData(signed.Span, signature, HashAlgorithmName.SHA256, RSASignaturePadding.Pkcs1)) throw new Exception("New self-signature invalid.");
    Console.WriteLine("PASS: Rust-created persisted RSA-2048 CNG identity is non-exportable, has matching SPKI, server extensions and verified SHA-256 RSA self-signature.");
    return certificate;
}

void NativeCapture(X509Certificate2 certificate)
{
    var config = Path.Combine(directory, Guid.NewGuid() + ".json"); var result = config + ".result";
    File.WriteAllText(config, JsonSerializer.Serialize(new { fixtureOnly = true, certificateThumbprint = certificate.Thumbprint, tokenHash = new string('0', 64), runSeconds = 5, viewerPort = 45832, viewerAudio = true }));
    var start = new ProcessStartInfo(executable) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardError = true };
    start.ArgumentList.Add("--capture-native-isolated"); start.ArgumentList.Add(config); start.ArgumentList.Add(result);
    using var process = Process.Start(start) ?? throw new Exception("Native capture test did not start.");
    if (!process.WaitForExit(10000)) { process.Kill(); process.WaitForExit(); throw new Exception("Native capture test timed out."); }
    if (process.ExitCode != 0) throw new Exception("Native capture failed: " + process.StandardError.ReadToEnd());
    using var json = JsonDocument.Parse(File.ReadAllText(result));
    var value = json.RootElement;
    if (!value.GetProperty("nativeReady").GetBoolean() || !value.GetProperty("stopped").GetBoolean() || value.GetProperty("rawAudioSaved").GetBoolean()) throw new Exception("Native capture did not initialize/stop correctly.");
    Console.WriteLine($"PASS: native WASAPI render-loopback initialized and stopped; {value.GetProperty("packetCount").GetInt32()} validated 20 ms Opus packets. No audio data saved.");
}

X509Certificate2 RustRenew(X509Certificate2 certificate, bool abort = false)
{
    var config=Path.Combine(directory,Guid.NewGuid()+".json");var result=config+".result";
    File.WriteAllText(config,JsonSerializer.Serialize(new{fixtureOnly=true,certificateThumbprint=certificate.Thumbprint,tokenHash=new string('0',64),runSeconds=5}));
    var start=new ProcessStartInfo(executable){UseShellExecute=false,CreateNoWindow=true,RedirectStandardError=true,RedirectStandardOutput=true};
    start.ArgumentList.Add(abort ? "--renew-abort-isolated" : "--renew-isolated");start.ArgumentList.Add(config);start.ArgumentList.Add(result);
    using var process=Process.Start(start)??throw new Exception("Renewal process did not start.");
    if(!process.WaitForExit(10000)){process.Kill();process.WaitForExit();throw new Exception("Rust renewal timed out.");}
    if(process.ExitCode!=0)throw new Exception("Rust renewal failed: "+process.StandardError.ReadToEnd());
    using var doc=JsonDocument.Parse(File.ReadAllText(result));var thumb=doc.RootElement.GetProperty("certificateThumbprint").GetString();
    using var store=new X509Store(StoreName.My,StoreLocation.CurrentUser);store.Open(OpenFlags.ReadOnly);
    if (!doc.RootElement.GetProperty("renewalNeeded").GetBoolean()) throw new Exception("Near-expiry/expired fixture was not selected for renewal.");
    if (abort)
    {
        var leftover = store.Certificates.OfType<X509Certificate2>().SingleOrDefault(c => c.Thumbprint == thumb);
        if (leftover is not null) { owned.Add(leftover); throw new Exception("Uncommitted renewal left a certificate behind."); }
        using var retained = store.Certificates.OfType<X509Certificate2>().Single(c => c.Thumbprint == certificate.Thumbprint);
        using var retainedKey = retained.GetRSAPrivateKey() ?? throw new Exception("Original key was deleted by abort.");
        var challenge = RandomNumberGenerator.GetBytes(32);
        using var publicKey = retained.GetRSAPublicKey()!;
        if (!publicKey.VerifyData(challenge, retainedKey.SignData(challenge, HashAlgorithmName.SHA256, RSASignaturePadding.Pkcs1), HashAlgorithmName.SHA256, RSASignaturePadding.Pkcs1)) throw new Exception("Retained identity cannot sign.");
        Console.WriteLine("PASS: abandoned renewal removed its new leaf and retained the original certificate and signing key.");
        return certificate;
    }
    var renewed=store.Certificates.OfType<X509Certificate2>().Single(c=>c.Thumbprint==thumb);owned.Add(renewed);
    if(renewed.Thumbprint==certificate.Thumbprint||!Pin(renewed).SequenceEqual(Pin(certificate))||!renewed.HasPrivateKey||renewed.SignatureAlgorithm.Value!="1.2.840.113549.1.1.11"||renewed.NotAfter.ToUniversalTime()<=DateTime.UtcNow.AddDays(360))throw new Exception("Rust renewal identity/validity/signature mismatch.");
    if (renewed.Subject != certificate.Subject || renewed.Extensions.Count != certificate.Extensions.Count
        || certificate.Extensions.Cast<X509Extension>().Any(old => !renewed.Extensions.Cast<X509Extension>().Any(next => old.Oid?.Value == next.Oid?.Value && old.Critical == next.Critical && old.RawData.SequenceEqual(next.RawData))))
        throw new Exception("Rust renewal changed the subject or certificate extensions.");
    using var renewedKey=renewed.GetRSAPrivateKey();
    if(renewedKey is not RSACng cng||cng.Key.ExportPolicy!=CngExportPolicies.None)throw new Exception("Renewal did not retain a non-exportable CNG key.");
    Console.WriteLine("PASS: Rust-side certificate renewal retained non-exportable key/SPKI, key association and extensions with SHA-256 RSA signature.");
    return renewed;
}

void PairingLifecycle(X509Certificate2 initial, X509Certificate2 renewed, byte[] pin)
{
    using var backend = new MockVncBackend(viewerMode);
    var statePath = Path.Combine(directory, "isolated-state");
    string? retainedToken = null;
    foreach (var stage in new[] { 0, 1, 2 })
    {
        var identity = stage == 0 ? initial : renewed;
        var config = Path.Combine(directory, Guid.NewGuid() + ".json"); var ready = config + ".ready";
        File.WriteAllText(config, JsonSerializer.Serialize(new { fixtureOnly = true, certificateThumbprint = identity.Thumbprint, pairingDirectory = statePath, initializePairing = stage == 0, viewerPort = backend.Port, simulatedViewerAudio = viewerAudioMode, runSeconds = viewerMode && stage == 0 ? 40 : 7 }));
        var start = new ProcessStartInfo(executable) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true };
        start.ArgumentList.Add("--fixture"); start.ArgumentList.Add(config); start.ArgumentList.Add(ready);
        using var process = Process.Start(start) ?? throw new Exception("Host did not start.");
        try
        {
            var watch = Stopwatch.StartNew();
            string? address = null; string? pipeName = null;
            while (address is null && !process.HasExited && watch.Elapsed < TimeSpan.FromSeconds(10))
            {
                try { using var doc = JsonDocument.Parse(File.ReadAllText(ready)); address = doc.RootElement.GetProperty("address").GetString(); pipeName = doc.RootElement.GetProperty("localPipe").GetString()![9..]; }
                catch (Exception error) when (error is IOException or JsonException) { Thread.Sleep(10); }
            }
            if (address is null || pipeName is null) throw new Exception("Pairing host readiness failed.");
            JsonElement Local(object command, bool expected = true)
            {
                using var pipe = new System.IO.Pipes.NamedPipeClientStream(".", pipeName, System.IO.Pipes.PipeDirection.InOut, System.IO.Pipes.PipeOptions.Asynchronous);
                pipe.Connect(2000);
                var pipeAcl = System.IO.Pipes.PipesAclExtensions.GetAccessControl(pipe);
                CheckOwnerOnlyAcl(pipeAcl);
                using var writer = new StreamWriter(pipe, new System.Text.UTF8Encoding(false), leaveOpen: true) { AutoFlush = true };
                writer.WriteLine(JsonSerializer.Serialize(command));
                using var reader = new StreamReader(pipe, leaveOpen: true);
                var line = reader.ReadLineAsync().WaitAsync(TimeSpan.FromSeconds(4)).GetAwaiter().GetResult() ?? throw new Exception("No IPC reply.");
                using var doc = JsonDocument.Parse(line);
                if (doc.RootElement.GetProperty("ok").GetBoolean() != expected) throw new Exception("Unexpected IPC result: " + line);
                return doc.RootElement.Clone();
            }
            using var handler = new HttpClientHandler { UseProxy = false };
            handler.ServerCertificateCustomValidationCallback = (_, leaf, _, _) => leaf is not null && CryptographicOperations.FixedTimeEquals(Pin(leaf), pin)
                && leaf.NotAfter.ToUniversalTime() > DateTime.UtcNow && leaf.NotBefore.ToUniversalTime() <= DateTime.UtcNow;
            using var client = new HttpClient(handler) { BaseAddress = new Uri(address), Timeout = TimeSpan.FromSeconds(4) };
            (int code, JsonElement body) Send(string path, object? body = null, string? token = null)
            {
                using var request = new HttpRequestMessage(body is null ? HttpMethod.Get : HttpMethod.Post, path);
                if (token is not null) request.Headers.TryAddWithoutValidation("Authorization", "Bearer " + token);
                if (body is not null) request.Content = new StringContent(JsonSerializer.Serialize(body), System.Text.Encoding.UTF8, "application/json");
                using var response = client.Send(request);
                using var doc = JsonDocument.Parse(response.Content.ReadAsStringAsync().GetAwaiter().GetResult());
                return ((int)response.StatusCode, doc.RootElement.Clone());
            }
            var local = Local(new { command = "state" }).GetProperty("result");
            CheckOwnerOnlyAcl(System.IO.FileSystemAclExtensions.GetAccessControl(new DirectoryInfo(statePath)));
            if (stage == 0)
            {
                Local(new { command = "appearance", value = new { Theme = "Forest", Accent = "Mint" } });
                Local(new { command = "preferences", value = new { Address = "auto", Port = 45832, ShowNotifications = false, ConnectionsEnabled = false, TailscaleEnabled = false, BluetoothEnabled = false } });
                Local(new { command = "addShortcut", name = "Fixture docs", kind = "Website", target = "https://example.com/migration-private-target" });
                Local(new { command = "addShortcut", name = "Invalid", kind = "App", target = "relative.exe" }, false);
                var networks = Local(new { command = "networks" }).GetProperty("result").GetProperty("networks");
                foreach (var network in networks.EnumerateArray())
                {
                    var ip = System.Net.IPAddress.Parse(network.GetProperty("address").GetString()!);
                    var observed = TapMyPC.Windows.Settings.NetworkTrust.Describe(ip);
                    if (network.GetProperty("profile").GetString() != observed.Profile) throw new Exception("Rust network category differs from existing Windows adapter.");
                    var key = network.GetProperty("networkKey");
                    if (observed.Key is not null && (key.ValueKind != JsonValueKind.String || !string.Equals(key.GetString(), observed.Key, StringComparison.OrdinalIgnoreCase))) throw new Exception("Public network identity differs.");
                }
                Console.WriteLine("PASS: read-only Rust adapter profiles/Public identities match existing Windows implementation; no listener/firewall/network changes.");
                var invite = local.GetProperty("invitation");
                var code = invite.GetProperty("code").GetString(); var secret = invite.GetProperty("secret").GetString();
                var manual = Send("/api/v1/pair", new { code, name = "Manual fixture" });
                if (manual.code != 200) throw new Exception("Manual pairing failed.");
                var token = manual.body.GetProperty("token").GetString()!;
                if (Send("/api/v1/status", token: token).code != 200 || Send("/api/v1/pair/qr", new { secret, name = "Replay" }).code != 401) throw new Exception("Pairing single use failed.");
                if (Local(new { command = "state" }).GetProperty("result").GetProperty("clients")[0].GetProperty("transport").GetString() != "WiFi") throw new Exception("Authenticated presence not visible locally.");
                var id = Local(new { command = "state" }).GetProperty("result").GetProperty("clients")[0].GetProperty("id").GetString();
                Local(new { command = "revoke", id });
                if (Send("/api/v1/status", token: token).code != 401) throw new Exception("Revocation failed.");
                var next = Local(new { command = "openPairing" }).GetProperty("result").GetProperty("invitation");
                var outcomes = Enumerable.Range(0, 6).Select(i => Task.Run(() => Send(i % 2 == 0 ? "/api/v1/pair" : "/api/v1/pair/qr",
                    i % 2 == 0 ? (object)new { code = next.GetProperty("code").GetString(), name = "Race" } : new { secret = next.GetProperty("secret").GetString(), name = "Race" }))).ToArray();
                Task.WaitAll(outcomes);
                if (outcomes.Count(x => x.Result.code == 200) != 1 || outcomes.Any(x => x.Result.code is not (200 or 401))) throw new Exception("Concurrent enrollment was not one-use.");
                retainedToken = outcomes.Single(x => x.Result.code == 200).Result.body.GetProperty("token").GetString();
                var devices = Local(new { command = "state" }).GetProperty("result").GetProperty("clients");
                id = devices[0].GetProperty("id").GetString();
                Local(new { command = "rename", id, name = "Retained name" });
                Local(new { command = "permissions", id, desktop = true, audio = true });
                Local(new { command = "permissions", id, desktop = false, audio = true }, false);
                if (viewerMode) ExerciseViewer(address, pin, retainedToken!, id!, Local, () => Send("/api/v1/status", token: retainedToken).body, backend);
                // Exercise reconciliation only on loopback, never on a LAN adapter.
                var reservation = new TcpListener(System.Net.IPAddress.Loopback, 0);
                reservation.Start(); var extraPort = ((System.Net.IPEndPoint)reservation.LocalEndpoint).Port; reservation.Stop();
                Local(new { command = "configureNetwork", options = new { enabled = true, selected = "127.0.0.1", port = extraPort, tailscale = false, bluetooth = false } });
                var extraAddress = "https://127.0.0.1:" + extraPort;
                var rebound = Stopwatch.StartNew();
                while (Local(new { command = "state" }).GetProperty("result").GetProperty("network").GetProperty("snapshot").GetProperty("localAddress").GetString() != extraAddress)
                {
                    if (rebound.Elapsed > TimeSpan.FromSeconds(3)) throw new Exception("Additional loopback listener did not reconcile.");
                    Thread.Sleep(20);
                }
                using (var extra = new HttpRequestMessage(HttpMethod.Get, extraAddress + "/api/v1/status"))
                {
                    extra.Headers.TryAddWithoutValidation("Authorization", "Bearer " + retainedToken);
                    using var response = client.Send(extra); response.EnsureSuccessStatusCode();
                }
                using (var stalled = new TcpClient())
                {
                    using var scopedViewer = viewerMode ? OpenViewer(extraAddress, pin, retainedToken!) : null;
                    if (scopedViewer is not null) ViewerBytes(scopedViewer, 12);
                    stalled.Connect(System.Net.IPAddress.Loopback, extraPort);
                    Local(new { command = "configureNetwork", options = new { enabled = false, selected = "auto", port = 45832, tailscale = false, bluetooth = false } });
                    var stopped = Stopwatch.StartNew();
                    while (Local(new { command = "state" }).GetProperty("result").GetProperty("network").GetProperty("snapshot").GetProperty("localAddress").ValueKind != JsonValueKind.Null)
                    {
                        if (stopped.Elapsed > TimeSpan.FromSeconds(3)) throw new Exception("Listener stop did not reconcile.");
                        Thread.Sleep(20);
                    }
                    stalled.ReceiveTimeout = 1000;
                    try { if (stalled.GetStream().ReadByte() != -1) throw new Exception("Stopped listener retained its active connection."); }
                    catch (IOException error) when (error.InnerException is SocketException socket && socket.SocketErrorCode is SocketError.ConnectionReset or SocketError.ConnectionAborted) { }
                    if (scopedViewer is not null) ViewerClosed(scopedViewer);
                }
                Console.WriteLine("PASS: additional loopback listener start/auth/stop and stalled-connection teardown; no LAN exposure.");
                if (Local(new { command = "state" }).GetProperty("result").GetProperty("clients")[0].GetProperty("transport").ValueKind != JsonValueKind.Null) throw new Exception("Stopped connections retained phone presence.");
                if (Send("/api/v1/status", token: new string('0', 64)).code != 401
                    || Local(new { command = "state" }).GetProperty("result").GetProperty("clients")[0].GetProperty("transport").ValueKind != JsonValueKind.Null) throw new Exception("Unauthorized traffic created presence.");
                if (Send("/api/v1/power", new { action = "Lock", delaySeconds = 0, confirmed = false }, retainedToken).code != 400
                    || Local(new { command = "state" }).GetProperty("result").GetProperty("clients")[0].GetProperty("transport").GetString() != "WiFi") throw new Exception("Authenticated failed operation did not count as presence.");
                var stored = File.ReadAllText(Path.Combine(statePath, "pairing-state.json"));
                if (stored.Contains(retainedToken!, StringComparison.Ordinal) || stored.Contains(secret!, StringComparison.Ordinal)) throw new Exception("Secret persisted.");
                Console.WriteLine("PASS: local-only management, manual/QR one-use including concurrent redemption, immediate revocation, rename/permissions, hashes-only persistence.");
            }
            else
            {
                if (local.GetProperty("invitation").ValueKind != JsonValueKind.Null) throw new Exception("Restart reopened enrollment.");
                if (local.GetProperty("clients").EnumerateArray().Any(c => c.GetProperty("transport").ValueKind != JsonValueKind.Null)) throw new Exception("Presence persisted across restart.");
                if (stage == 1)
                {
                    if (local.GetProperty("appearance").GetProperty("Theme").GetString() != "Forest"
                        || local.GetProperty("appearance").GetProperty("Accent").GetString() != "Mint"
                        || local.GetProperty("preferences").GetProperty("Port").GetInt32() != 45832
                        || local.GetProperty("preferences").GetProperty("ShowNotifications").GetBoolean()
                        || local.GetProperty("shortcuts").GetArrayLength() != 1) throw new Exception("Local preferences/shortcuts did not persist.");
                    if (Send("/api/v1/status", token: retainedToken).code != 200) throw new Exception("Credential lost across renewal/restart.");
                    var list = Send("/api/v1/shortcuts", token: retainedToken);
                    if (list.code != 200 || list.body.GetArrayLength() != 1 || list.body.GetRawText().Contains("migration-private-target", StringComparison.Ordinal)) throw new Exception("Remote shortcut list exposed targets or lost approved entry.");
                    Local(new { command = "removeShortcut", id = local.GetProperty("shortcuts")[0].GetProperty("Id").GetString() });
                    if (Send("/api/v1/shortcuts", token: retainedToken).body.GetArrayLength() != 0) throw new Exception("Shortcut removal not visible remotely.");
                    Console.WriteLine("PASS: host preferences, appearance and approved shortcuts survive restart; remote list conceals targets and reflects local removal.");
                    if (local.GetProperty("clients")[0].GetProperty("name").GetString() != "Retained name" || !local.GetProperty("clients")[0].GetProperty("remoteDesktopAudioEnabled").GetBoolean()) throw new Exception("Client metadata did not persist.");
                    Local(new { command = "revokeAll" });
                    if (Send("/api/v1/status", token: retainedToken).code != 401) throw new Exception("Revoke all failed.");
                    Local(new { command = "openPairing" });
                    for (var i = 0; i < 5; i++) if (Send("/api/v1/pair", new { code = "wrong", name = "Attacker" }).code != 401) throw new Exception("Wrong attempt response.");
                    Local(new { command = "openPairing" }, false);
                    Console.WriteLine("PASS: same-key renewed certificate retains clients; revoke-all and five-attempt lockout enforced.");
                }
                else
                {
                    Local(new { command = "openPairing" }, false);
                    if (Send("/api/v1/status", token: retainedToken).code != 401) throw new Exception("Revoked credential revived.");
                    Console.WriteLine("PASS: restart retains revocation and lockout without reopening invitations.");
                }
            }
            if (!process.WaitForExit(viewerMode ? 45000 : 10000) || process.ExitCode != 0) throw new Exception("Pairing host exit failed.");
        }
        finally { if (!process.HasExited) { process.Kill(); process.WaitForExit(); } if (process.ExitCode != 0) Console.Error.WriteLine(process.StandardError.ReadToEnd()); }
    }
    // Only the new, known fixture directory is cleaned; never enumerate production.
    foreach (var file in Directory.EnumerateFiles(statePath)) File.Delete(file);
    Directory.Delete(statePath);
}

void HostExchange(X509Certificate2 certificate, byte[] pin, bool expired = false)
{
    var token = Convert.ToHexString(RandomNumberGenerator.GetBytes(32));
    var configPath = Path.Combine(directory, Guid.NewGuid() + ".json");
    var readyPath = configPath + ".ready";
    var dashboardState = dashboardMode ? Path.Combine(directory, "dashboard-state-" + Guid.NewGuid().ToString("N")) : null;
    File.WriteAllText(configPath, JsonSerializer.Serialize(new {
        fixtureOnly = true, certificateThumbprint = certificate.Thumbprint,
        tokenHash = dashboardMode ? null : Convert.ToHexString(SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(token))),
        pairingDirectory = dashboardState, initializePairing = dashboardMode,
        runSeconds = previewMode ? 300 : idleMode ? idleSeconds : feedbackMode ? 25 : dashboardMode ? 30 : hardwareMode ? 90 : audioMode || controlsMode ? 15 : 10,
        windowsAudio = !previewMode && (audioMode || hardwareMode || idleMode || dashboardMode), windowsMonitors = hardwareMode || idleMode,
        windowsControls = idleMode, simulatedControls = controlsMode, tray = !previewMode && (dashboardMode || idleMode || feedbackMode),
        viewerPort = idleMode ? (int?)5900 : null, viewerAudio = idleMode
    }));
    var start = new ProcessStartInfo(executable) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true };
    start.ArgumentList.Add("--fixture"); start.ArgumentList.Add(configPath); start.ArgumentList.Add(readyPath);
    using var process = Process.Start(start) ?? throw new Exception("Host did not start.");
    try
    {
        var watch = Stopwatch.StartNew();
        while (!File.Exists(readyPath) && !process.HasExited && watch.Elapsed < TimeSpan.FromSeconds(10)) Thread.Sleep(10);
        if (expired)
        {
            if (!process.WaitForExit(5000) || process.ExitCode == 0 || File.Exists(readyPath)
                || !process.StandardError.ReadToEnd().Contains("Certificate not currently valid", StringComparison.Ordinal)) throw new Exception("Expired identity unexpectedly started.");
            Console.WriteLine("PASS: async host refuses expired identity before listening."); return;
        }
        if (!File.Exists(readyPath)) throw new Exception("Host readiness failed.");
        string? address = null;
        while (address is null && watch.Elapsed < TimeSpan.FromSeconds(10))
        {
            try { using var ready = JsonDocument.Parse(File.ReadAllText(readyPath)); address = ready.RootElement.GetProperty("address").GetString(); }
            catch (Exception error) when (error is IOException or JsonException) { Thread.Sleep(10); }
        }
        if (address is null) throw new Exception("Invalid host readiness file.");
        if (previewMode)
        {
            using var readyInfo = JsonDocument.Parse(File.ReadAllText(readyPath));
            var theme=Environment.GetEnvironmentVariable("TAPMYPC_RUST_PREVIEW_THEME")??"Dark";
            var accent=Environment.GetEnvironmentVariable("TAPMYPC_RUST_PREVIEW_ACCENT")??"Blue";
            if(new[]{"Dark","Light","Midnight","Forest","Plum"}.Contains(theme) && new[]{"Blue","Mint","Purple","Teal","Amber"}.Contains(accent)) {
                var localPipe=readyInfo.RootElement.GetProperty("localPipe").GetString()![9..];
                using var stylePipe=new System.IO.Pipes.NamedPipeClientStream(".",localPipe,System.IO.Pipes.PipeDirection.InOut,System.IO.Pipes.PipeOptions.Asynchronous);
                stylePipe.Connect(2000);
                using var writer=new StreamWriter(stylePipe,new System.Text.UTF8Encoding(false),leaveOpen:true){AutoFlush=true};writer.WriteLine(JsonSerializer.Serialize(new{command="appearance",value=new{Theme=theme,Accent=accent}}));
                using var reader=new StreamReader(stylePipe,leaveOpen:true);using var response=JsonDocument.Parse(reader.ReadLineAsync().WaitAsync(TimeSpan.FromSeconds(4)).GetAwaiter().GetResult()!);
                if(!response.RootElement.GetProperty("ok").GetBoolean())throw new Exception("Preview appearance initialization failed.");
            }
            var dashboardPath = Path.Combine(Path.GetDirectoryName(executable)!, "tapmypc-desktop.exe");
            var launch = new ProcessStartInfo(dashboardPath) { UseShellExecute = false };
            launch.ArgumentList.Add("--connect");
            launch.ArgumentList.Add(readyInfo.RootElement.GetProperty("localPipe").GetString()!);
            using var dashboard = Process.Start(launch) ?? throw new Exception("Preview settings did not open.");
            Console.WriteLine("PREVIEW OPEN: isolated settings window, production host unchanged, native controls disabled; closes after five minutes.");
            if (!process.WaitForExit(310000)) throw new Exception("Preview fixture failed its bounded shutdown.");
            if (!dashboard.HasExited) { dashboard.CloseMainWindow(); dashboard.WaitForExit(5000); }
            if (process.ExitCode != 0) throw new Exception("Preview host stopped with an error.");
            return;
        }
        var uri = new Uri(address);
        var pinRejected = false;
        var tlsHandshakes = 0;
        using var handler = new HttpClientHandler { UseProxy = false };
        handler.ServerCertificateCustomValidationCallback = (_, leaf, _, _) => {
            Interlocked.Increment(ref tlsHandshakes);
            return leaf is not null
                && leaf.NotBefore.ToUniversalTime() <= DateTime.UtcNow && leaf.NotAfter.ToUniversalTime() > DateTime.UtcNow
                && CryptographicOperations.FixedTimeEquals(Pin(leaf), pin);
        };
        using var client = new HttpClient(handler) { BaseAddress = uri, Timeout = TimeSpan.FromSeconds(hardwareMode || idleMode ? 40 : 5) };
        if (dashboardMode)
        {
            using var readyInfo = JsonDocument.Parse(File.ReadAllText(readyPath));
            var pipe = readyInfo.RootElement.GetProperty("localPipe").GetString()![9..];
            using var connection = new System.IO.Pipes.NamedPipeClientStream(".", pipe, System.IO.Pipes.PipeDirection.InOut, System.IO.Pipes.PipeOptions.Asynchronous);
            connection.Connect(2000);
            CheckOwnerOnlyAcl(System.IO.Pipes.PipesAclExtensions.GetAccessControl(connection));
            using var writer = new StreamWriter(connection, new System.Text.UTF8Encoding(false), leaveOpen: true) { AutoFlush = true };
            writer.WriteLine("{\"command\":\"state\"}");
            using var reader = new StreamReader(connection, leaveOpen: true);
            using var state = JsonDocument.Parse(reader.ReadLineAsync().WaitAsync(TimeSpan.FromSeconds(4)).GetAwaiter().GetResult()!);
            var secret = state.RootElement.GetProperty("result").GetProperty("invitation").GetProperty("secret").GetString();
            using var paired = client.PostAsync("/api/v1/pair/qr", new StringContent(JsonSerializer.Serialize(new { secret, name = "Dashboard fixture" }), System.Text.Encoding.UTF8, "application/json")).GetAwaiter().GetResult();
            paired.EnsureSuccessStatusCode();
            using var pairedJson = JsonDocument.Parse(paired.Content.ReadAsStringAsync().GetAwaiter().GetResult());
            token = pairedJson.RootElement.GetProperty("token").GetString()!;
        }
        void Request(string path, int expected, string? bearer, string? host = null, string? origin = null)
        {
            using var request = new HttpRequestMessage(HttpMethod.Get, path);
            var requestId = Guid.NewGuid().ToString("N");
            request.Headers.TryAddWithoutValidation("X-TapMyPC-Request-Id", requestId.ToUpperInvariant());
            if (bearer is not null) request.Headers.TryAddWithoutValidation("Authorization", "Bearer " + bearer);
            if (host is not null) request.Headers.Host = host;
            if (origin is not null) request.Headers.TryAddWithoutValidation("Origin", origin);
            using var response = client.Send(request);
            if (path == "/api/v1/status" && (!response.Headers.TryGetValues("X-TapMyPC-Request-Id", out var returnedIds) || returnedIds.Single() != requestId)) throw new Exception("Connection diagnostic request ID was not retained/normalized.");
            if ((int)response.StatusCode != expected) throw new Exception("Unexpected HTTP response: " + (int)response.StatusCode);
            if (expected == 200)
            {
                using var status = JsonDocument.Parse(response.Content.ReadAsStringAsync().GetAwaiter().GetResult());
                if (status.RootElement.GetProperty("capabilities").GetProperty("audio").GetBoolean() != (audioMode || hardwareMode || idleMode || dashboardMode)
                    || status.RootElement.GetProperty("pcName").GetString() != "Rust migration fixture") throw new Exception("Invalid fixture status.");
            }
        }
        Request("/api/v1/status", 401, null);
        Request("/api/v1/status", 401, new string('0', 64));
        Request("/api/v1/status", 400, token, "evil.test");
        Request("/api/v1/status", 403, token, origin: "https://evil.test");
        Request("/api/v1/status", 200, token);
        var warmHandshakes = tlsHandshakes;
        Request("/api/v1/status", 200, token);
        Request("/api/v1/status", 200, token);
        if (warmHandshakes != tlsHandshakes) throw new Exception("Warm sequential status reads created new TLS connections.");
        Console.WriteLine("PASS: authenticated status requests reused the same TLS connection.");
        if (dashboardMode || idleMode) ExerciseDashboard(readyPath, process);
        Request("/api/v1/power", 405, token);
        if (audioMode && !audioExercised) { ExerciseAudio(client, token); audioExercised = true; }
        if (hardwareMode || idleMode) ExerciseHardware(client, token);
        if (controlsMode && !controlsExercised) { if (feedbackMode) ExerciseFeedback(client, token, process.Id); else ExerciseControls(client, token); controlsExercised = true; }
        using (var wrongHandler = new HttpClientHandler { UseProxy = false, ServerCertificateCustomValidationCallback = (_, _, _, _) => { pinRejected = true; return false; } })
        using (var wrongClient = new HttpClient(wrongHandler) { Timeout = TimeSpan.FromSeconds(5) })
        {
            try { using var unexpected = wrongClient.GetAsync(uri).GetAwaiter().GetResult(); throw new Exception("Wrong pin accepted."); }
            catch (HttpRequestException) when (pinRejected) { }
        }
        // A silent TLS peer must not block a concurrent authenticated request.
        using var stalled = new TcpClient(); stalled.Connect(uri.Host, uri.Port);
        Request("/api/v1/status", 200, token);
        Thread.Sleep(3200);
        Request("/api/v1/status", 200, token);
        process.Refresh();
        Console.WriteLine($"OBSERVATION: fixture working set {process.WorkingSet64 / 1048576.0:F2} MiB; private committed {process.PrivateMemorySize64 / 1048576.0:F2} MiB; threads {process.Threads.Count}; handles {process.HandleCount}.");
        if (!process.WaitForExit(idleMode ? (idleSeconds + 5) * 1000 : feedbackMode ? 30000 : dashboardMode ? 35000 : hardwareMode ? 95000 : 12000) || process.ExitCode != 0) throw new Exception("Host failed automatic shutdown.");
        using var after = new TcpClient();
        try { after.Connect(uri.Host, uri.Port); throw new Exception("Listener survived shutdown."); }
        catch (SocketException) { }
        Console.WriteLine("PASS: HTTPS status/auth/pin checks, stalled-peer recovery, automatic shutdown, listener release.");
    }
    finally
    {
        if (!process.HasExited) { process.Kill(); process.WaitForExit(); }
        if (process.ExitCode != 0 && !expired) Console.Error.WriteLine(process.StandardError.ReadToEnd());
        if (dashboardState is not null && Directory.Exists(dashboardState))
        {
            foreach (var file in Directory.GetFiles(dashboardState)) File.Delete(file);
            Directory.Delete(dashboardState);
        }
    }
}

void CheckOwnerOnlyAcl(System.Security.AccessControl.CommonObjectSecurity security)
{
    if (!security.AreAccessRulesProtected) throw new Exception("Fixture ACL inherits unapproved access.");
    var current = System.Security.Principal.WindowsIdentity.GetCurrent().User!;
    var system = new System.Security.Principal.SecurityIdentifier(System.Security.Principal.WellKnownSidType.LocalSystemSid, null);
    foreach (System.Security.AccessControl.AccessRule rule in security.GetAccessRules(true, true, typeof(System.Security.Principal.SecurityIdentifier)))
        if (!rule.IdentityReference.Equals(current) && !rule.IdentityReference.Equals(system)) throw new Exception("Fixture ACL grants another principal.");
}

void ExerciseDashboard(string readyPath, Process host)
{
    using var readiness = JsonDocument.Parse(File.ReadAllText(readyPath));
    var pipe = readiness.RootElement.GetProperty("localPipe").GetString()!;
    var desktop = Path.Combine(Path.GetDirectoryName(executable)!, "tapmypc-desktop.exe");
    if (!File.Exists(desktop)) throw new Exception("Build the desktop executable first.");
    JsonElement Owner(object command) {
        using var connection=new System.IO.Pipes.NamedPipeClientStream(".",pipe[9..],System.IO.Pipes.PipeDirection.InOut,System.IO.Pipes.PipeOptions.Asynchronous);
        connection.Connect(2000);
        using var writer=new StreamWriter(connection,new System.Text.UTF8Encoding(false),leaveOpen:true){AutoFlush=true};writer.WriteLine(JsonSerializer.Serialize(command));
        using var reader=new StreamReader(connection,leaveOpen:true);using var result=JsonDocument.Parse(reader.ReadLineAsync().WaitAsync(TimeSpan.FromSeconds(4)).GetAwaiter().GetResult()!);
        if(!result.RootElement.GetProperty("ok").GetBoolean())throw new Exception("Owner metadata request failed.");return result.RootElement.GetProperty("result").Clone();
    }
    var metadata=Owner(new{command="state"});
    if(!metadata.TryGetProperty("bluetoothConnection",out _))throw new Exception("Bluetooth drawer metadata missing.");
    var publicBytes=Owner(new{command="exportCertificate"}).GetProperty("publicCertificate").EnumerateArray().Select(b=>(byte)b.GetInt32()).ToArray();
    using(var leaf=X509CertificateLoader.LoadCertificate(publicBytes)) {
        if(leaf.HasPrivateKey || Convert.ToHexString(SHA256.HashData(leaf.RawData))!=metadata.GetProperty("identity").GetProperty("fingerprint").GetString())throw new Exception("Public certificate export mismatch.");
    }
    var generated=Owner(new{command="generateViewerPassword"}).GetProperty("viewerPassword").GetString()!;
    if(generated.Length!=8 || generated.Any(c=>c<32 || c>126))throw new Exception("Generated viewer password invalid.");
    Console.WriteLine("PASS: owner IPC exposes Bluetooth state, matching public DER certificate without private key, and valid generated viewer password.");
    for (var cycle = 0; cycle < 2; cycle++)
    {
        var result = Path.Combine(directory, Guid.NewGuid() + ".dashboard.json");
        var start = new ProcessStartInfo(desktop) { UseShellExecute = false, CreateNoWindow = true };
        start.Environment["TAPMYPC_RUST_SMOKE_PAGE"] = cycle == 0 ? "0" : "3";
        start.ArgumentList.Add("--connect"); start.ArgumentList.Add(pipe); start.ArgumentList.Add("--smoke-test"); start.ArgumentList.Add(result);
        using var dashboard = Process.Start(start) ?? throw new Exception("Dashboard did not start.");
        if (!dashboard.WaitForExit(10000)) { dashboard.Kill(); dashboard.WaitForExit(); throw new Exception("Dashboard failed to exit."); }
        if (dashboard.ExitCode != 0 || !File.Exists(result)) throw new Exception("Dashboard render/IPC failed.");
        using var evidence = JsonDocument.Parse(File.ReadAllText(result));
        if (!evidence.RootElement.GetProperty("connected").GetBoolean() || evidence.RootElement.GetProperty("renderedFrames").GetInt32() < 2 || !evidence.RootElement.GetProperty("screenshotSaved").GetBoolean()) throw new Exception("Dashboard never connected/rendered/captured.");
        if (Environment.GetEnvironmentVariable("TAPMYPC_RUST_FIXTURE_SCREENSHOTS") is { Length: > 0 } output)
        {
            Directory.CreateDirectory(output);
            File.Copy(Path.ChangeExtension(result, "png"), Path.Combine(output, $"dashboard-{cycle}-{Guid.NewGuid():N}.png"));
        }
        if (host.HasExited) throw new Exception("Dashboard closure terminated host.");
    }
    Console.WriteLine("PASS: tray-enabled host; dashboard launched, rendered with IPC state and exited twice while host stayed alive. Hidden smoke run, not a visual review.");
}

void ExerciseFeedback(HttpClient client, string token, int process)
{
    JsonElement Send(string path, object? body = null)
    {
        using var request = new HttpRequestMessage(body is null ? HttpMethod.Get : HttpMethod.Post, path);
        request.Headers.TryAddWithoutValidation("Authorization", "Bearer " + token);
        if (body is not null) request.Content = new StringContent(JsonSerializer.Serialize(body), System.Text.Encoding.UTF8, "application/json");
        using var response = client.Send(request); response.EnsureSuccessStatusCode();
        using var json = JsonDocument.Parse(response.Content.ReadAsStringAsync().GetAwaiter().GetResult()); return json.RootElement.Clone();
    }
    void Wait(Func<bool> predicate, int milliseconds, string message)
    {
        var watch = Stopwatch.StartNew();
        while (!predicate()) { if (watch.ElapsedMilliseconds > milliseconds) throw new Exception(message); Thread.Sleep(100); }
    }
    Send("/api/v1/power", new { action = "Lock", delaySeconds = 14, confirmed = true });
    Wait(() => FeedbackCheck.Find(process, "TapMyPC notification") != 0, 1500, "Native scheduling notification did not open.");
    FeedbackCheck.Notice(FeedbackCheck.Find(process, "TapMyPC notification"));
    Wait(() => FeedbackCheck.Find(process, "TapMyPC notification") == 0, 3500, "Routine notification did not expire.");
    if (FeedbackCheck.Find(process) != 0) throw new Exception("Countdown opened before its final ten seconds.");
    Wait(() => FeedbackCheck.Find(process) != 0, 6000, "Native countdown did not open.");
    FeedbackCheck.Cancel(FeedbackCheck.Find(process));
    Wait(() => Send("/api/v1/status").GetProperty("scheduler").GetProperty("pending").ValueKind == JsonValueKind.Null, 2000, "Native cancel did not cancel timer.");
    Wait(() => FeedbackCheck.Find(process) == 0, 2000, "Cancelled countdown retained its window.");
    var events = Send("/api/v1/status").GetProperty("activity");
    if (events.EnumerateArray().Any(e => e.GetProperty("title").GetString() == "Lock" && e.GetProperty("phase").GetString() == "Running")) throw new Exception("Cancelled timer executed.");
    Send("/api/v1/power", new { action = "Lock", delaySeconds = 3, confirmed = true });
    Wait(() => FeedbackCheck.Find(process) != 0, 2000, "Replacement countdown did not open.");
    Wait(() => Send("/api/v1/status").GetProperty("activity").EnumerateArray().Any(e => e.GetProperty("title").GetString() == "Lock" && e.GetProperty("phase").GetString() == "Running"), 5000, "Simulated timer did not dispatch.");
    Wait(() => FeedbackCheck.Find(process) == 0, 2000, "Completed countdown retained its window.");
    Console.WriteLine("PASS: native routine notification/expiry, final-ten-second countdown, real Cancel button, no focus activation, cancellation and completed-window cleanup. Fixture windows hidden/off-screen and all power operations simulated.");
}

void ExerciseControls(HttpClient client, string token)
{
    JsonElement Send(HttpMethod method, string path, string? body, int expected)
    {
        using var request = new HttpRequestMessage(method, path); request.Headers.TryAddWithoutValidation("Authorization", "Bearer " + token);
        if (body is not null) request.Content = new StringContent(body, System.Text.Encoding.UTF8, "application/json");
        using var response = client.Send(request);
        if ((int)response.StatusCode != expected) throw new Exception("Unexpected control response: " + (int)response.StatusCode);
        if (path == "/api/v1/power" && expected == 202 && body is not null) {
            using var command = JsonDocument.Parse(body);
            if (command.RootElement.GetProperty("delaySeconds").GetInt32() == 0 && response.Headers.ConnectionClose != true)
                throw new Exception("Immediate power acknowledgment must close before native dispatch.");
        }
        using var document = JsonDocument.Parse(response.Content.ReadAsStringAsync().GetAwaiter().GetResult()); return document.RootElement.Clone();
    }
    Send(HttpMethod.Post, "/api/v1/media", "{\"action\":123}", 400);
    Send(HttpMethod.Post, "/api/v1/media", "{\"action\":\"Unknown\"}", 400);
    foreach (var json in new[] { "{\"action\":\"Shutdown\",\"delaySeconds\":0,\"confirmed\":true}", "{\"action\":\"Restart\",\"delaySeconds\":9,\"confirmed\":true}", "{\"action\":\"Lock\",\"delaySeconds\":0,\"confirmed\":false}" }) Send(HttpMethod.Post, "/api/v1/power", json, 400);
    foreach (var action in new[] { "PlayPause", "Previous", "Next" }) Send(HttpMethod.Post, "/api/v1/media", JsonSerializer.Serialize(new { action }), 200);
    Send(HttpMethod.Post, "/api/v1/display/off", null, 200);
    Send(HttpMethod.Post, "/api/v1/audio/step", "{\"direction\":\"Down\"}", 200);
    var pending = Send(HttpMethod.Post, "/api/v1/power", "{\"action\":\"Lock\",\"delaySeconds\":3,\"confirmed\":true}", 202);
    Send(HttpMethod.Post, "/api/v1/power", "{\"action\":\"Lock\",\"delaySeconds\":3,\"confirmed\":true}", 409);
    Send(HttpMethod.Delete, "/api/v1/power/" + pending.GetProperty("id").GetString(), null, 200);
    Thread.Sleep(3200);
    var state = Send(HttpMethod.Get, "/api/v1/status", null, 200);
    if (state.GetProperty("scheduler").GetProperty("pending").ValueKind != JsonValueKind.Null) throw new Exception("Cancelled timer retained.");
    var runningBefore = state.GetProperty("activity").EnumerateArray().Count(n => n.GetProperty("title").GetString() == "Lock" && n.GetProperty("phase").GetString() == "Running");
    if (runningBefore != 0) throw new Exception("Cancelled timer dispatched.");
    Send(HttpMethod.Post, "/api/v1/power", "{\"action\":\"Lock\",\"delaySeconds\":0,\"confirmed\":true}", 202);
    Thread.Sleep(100);
    Send(HttpMethod.Post, "/api/v1/power", "{\"action\":\"Lock\",\"delaySeconds\":3,\"confirmed\":true}", 202);
    Thread.Sleep(3200);
    state = Send(HttpMethod.Get, "/api/v1/status", null, 200);
    var runs = state.GetProperty("activity").EnumerateArray().Count(n => n.GetProperty("title").GetString() == "Lock" && n.GetProperty("phase").GetString() == "Running");
    if (runs != 2 || state.GetProperty("scheduler").GetProperty("pending").ValueKind != JsonValueKind.Null) throw new Exception("Immediate/scheduled dispatch count wrong.");
    Console.WriteLine("PASS: simulated media/display/volume keys, typed validation, power confirmation/minimums, conflict, cancellation, immediate and scheduled dispatch. No disruptive Windows commands ran.");
}

ClientWebSocket OpenViewer(string address, byte[] pin, string token, int? rejected = null)
    => OpenSocket(address, pin, token, "/api/v1/remote-desktop", "tapmypc.viewer-status.v1", rejected);
ClientWebSocket OpenAudio(string address, byte[] pin, string token, int? rejected = null)
    => OpenSocket(address, pin, token, "/api/v1/remote-desktop/audio", "tapmypc.audio.opus.v1", rejected);
ClientWebSocket OpenSocket(string address, byte[] pin, string token, string path, string protocol, int? rejected = null)
{
    var socket = new ClientWebSocket();
    socket.Options.CollectHttpResponseDetails = true;
    socket.Options.SetRequestHeader("Authorization", "Bearer " + token);
    socket.Options.AddSubProtocol(protocol);
    socket.Options.RemoteCertificateValidationCallback = (_, leaf, _, _) => leaf is X509Certificate2 certificate
        && certificate.NotBefore.ToUniversalTime() <= DateTime.UtcNow && certificate.NotAfter.ToUniversalTime() > DateTime.UtcNow
        && CryptographicOperations.FixedTimeEquals(Pin(certificate), pin);
    var uri = new UriBuilder(address) { Scheme = "wss", Path = path }.Uri;
    using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(5));
    try
    {
        socket.ConnectAsync(uri, deadline.Token).GetAwaiter().GetResult();
        if (rejected is not null) throw new Exception("Unexpected viewer upgrade.");
        if (socket.SubProtocol != protocol) throw new Exception("Viewer subprotocol was lost.");
        return socket;
    }
    catch (WebSocketException) when (rejected is not null && (int)socket.HttpStatusCode == rejected)
    {
        socket.Dispose();
        return socket;
    }
    catch { socket.Dispose(); throw; }
}
byte[] ViewerBytes(ClientWebSocket socket, int count)
{
    var bytes = new byte[count]; var offset = 0;
    using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(3));
    while (offset < count)
    {
        var result = socket.ReceiveAsync(new ArraySegment<byte>(bytes, offset, count - offset), deadline.Token).GetAwaiter().GetResult();
        if (result.MessageType != WebSocketMessageType.Binary || result.Count == 0) throw new Exception("Viewer binary stream ended early.");
        offset += result.Count;
    }
    return bytes;
}
void ViewerClosed(ClientWebSocket socket)
{
    using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(3));
    try
    {
        var result = socket.ReceiveAsync(new ArraySegment<byte>(new byte[1]), deadline.Token).GetAwaiter().GetResult();
        if (result.MessageType != WebSocketMessageType.Close) throw new Exception("Viewer was not closed.");
        try { socket.CloseOutputAsync(WebSocketCloseStatus.NormalClosure, null, deadline.Token).GetAwaiter().GetResult(); }
        catch (WebSocketException) { }
    }
    catch (WebSocketException) { /* An aborted transport also terminates the session. */ }
}
void AudioClosed(ClientWebSocket socket)
{
    using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(3));
    try
    {
        while (socket.ReceiveAsync(new ArraySegment<byte>(new byte[1275]), deadline.Token).GetAwaiter().GetResult().MessageType != WebSocketMessageType.Close) { }
    }
    catch (WebSocketException) { }
}
void ExerciseViewer(string address, byte[] pin, string token, string id, Func<object, bool, JsonElement> local, Func<JsonElement> status, MockVncBackend backend)
{
    var initialConnections = backend.Accepted;
    OpenViewer(address, pin, new string('0', 64), 401);
    local(new { command = "permissions", id, desktop = false, audio = false }, true);
    OpenViewer(address, pin, token, 403);
    if (backend.Accepted != initialConnections) throw new Exception("Unauthorized viewer reached backend.");
    local(new { command = "permissions", id, desktop = true, audio = true }, true);
    using (var viewer = OpenViewer(address, pin, token))
    {
        if (System.Text.Encoding.ASCII.GetString(ViewerBytes(viewer, 12)) != "RFB 003.008\n") throw new Exception("Viewer greeting changed.");
        OpenViewer(address, pin, token, 409);
        if (backend.Accepted != initialConnections + 1) throw new Exception("Concurrent viewer reached backend.");
        if (viewerAudioMode) OpenAudio(address, pin, token, 409);
        using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(3));
        viewer.SendAsync(new ArraySegment<byte>(System.Text.Encoding.UTF8.GetBytes("viewer-ready")), WebSocketMessageType.Text, true, deadline.Token).GetAwaiter().GetResult();
        var watch = Stopwatch.StartNew();
        while (!status().GetProperty("activity").EnumerateArray().Any(n => n.GetProperty("title").GetString() == "Remote Desktop" && n.GetProperty("message").GetString()!.StartsWith("Remote Desktop connected", StringComparison.Ordinal)))
        {
            if (watch.Elapsed > TimeSpan.FromSeconds(2)) throw new Exception("Viewer readiness did not reach PC activity.");
            Thread.Sleep(20);
        }
        var state = status();
        if (!state.GetProperty("remoteDesktopEnabled").GetBoolean() || state.GetProperty("remoteDesktopAudioEnabled").GetBoolean() != viewerAudioMode) throw new Exception("Viewer/audio capabilities do not match implementation.");
        if (viewerAudioMode) ExerciseViewerAudio(address, pin, token, id, local, status);
        var input = System.Text.Encoding.ASCII.GetBytes("PING");
        viewer.SendAsync(new ArraySegment<byte>(input), WebSocketMessageType.Binary, true, deadline.Token).GetAwaiter().GetResult();
        if (!ViewerBytes(viewer, 4).SequenceEqual(input)) throw new Exception("Viewer binary transport changed input/output.");
        local(new { command = "permissions", id, desktop = false, audio = false }, true);
        ViewerClosed(viewer);
        if (status().GetProperty("remoteDesktopEnabled").GetBoolean()) throw new Exception("Revoked viewer capability remained enabled.");
    }
    local(new { command = "permissions", id, desktop = true, audio = true }, true);
    using (var malformed = OpenViewer(address, pin, token))
    {
        ViewerBytes(malformed, 12);
        using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(3));
        malformed.SendAsync(new ArraySegment<byte>(System.Text.Encoding.UTF8.GetBytes("unexpected-text")), WebSocketMessageType.Text, true, deadline.Token).GetAwaiter().GetResult();
        ViewerClosed(malformed);
    }
    using (var oversized = OpenViewer(address, pin, token))
    {
        ViewerBytes(oversized, 12);
        using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(3));
        try { oversized.SendAsync(new ArraySegment<byte>(new byte[80 * 1024]), WebSocketMessageType.Binary, true, deadline.Token).GetAwaiter().GetResult(); }
        catch (WebSocketException) { }
        ViewerClosed(oversized);
    }
    if (backend.InputBytes != 4) throw new Exception("Text/control/oversized payload reached the TCP backend.");
    Console.WriteLine("PASS: authenticated pinned WebSocket viewer, permission gating, one session, ready activity, binary forwarding, live revocation, malformed/oversized input and lease cleanup. Backend is a loopback echo fixture, not desktop capture.");
}

void ExerciseViewerAudio(string address, byte[] pin, string token, string id, Func<object, bool, JsonElement> local, Func<JsonElement> status)
{
    long EndSequence() => status().GetProperty("activity").EnumerateArray()
        .Where(n => n.GetProperty("title").GetString() == "Remote Desktop audio" && n.GetProperty("message").GetString()!.StartsWith("PC playback sharing ended", StringComparison.Ordinal))
        .Select(n => n.GetProperty("sequence").GetInt64()).DefaultIfEmpty().Max();
    void WaitEnded(long before)
    {
        var watch = Stopwatch.StartNew();
        while (EndSequence() <= before)
        {
            if (watch.Elapsed > TimeSpan.FromSeconds(3)) throw new Exception("Audio worker did not finish after socket closure.");
            Thread.Sleep(100);
        }
    }
    OpenSocket(address, pin, token, "/api/v1/remote-desktop/audio", "invalid-protocol", 400);
    var ended = EndSequence();
    using (var audio = OpenAudio(address, pin, token))
    {
        OpenAudio(address, pin, token, 409);
        using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(3));
        var bytes = new byte[1275]; var offset = 0; WebSocketReceiveResult result;
        do
        {
            result = audio.ReceiveAsync(new ArraySegment<byte>(bytes, offset, bytes.Length - offset), deadline.Token).GetAwaiter().GetResult();
            if (result.MessageType != WebSocketMessageType.Binary || result.Count == 0) throw new Exception("Missing raw Opus packet.");
            offset += result.Count;
        } while (!result.EndOfMessage && offset < bytes.Length);
        if (!result.EndOfMessage || offset == 0) throw new Exception("Opus packet exceeds contract bound.");
        using var decoder = Concentus.OpusCodecFactory.CreateDecoder(48000, 2);
        if (decoder.Decode(bytes.AsSpan(0, offset), new short[1920].AsSpan(), 960, false) != 960) throw new Exception("Independent Opus decoder rejected Rust packets.");
        local(new { command = "permissions", id, desktop = true, audio = false }, true);
        AudioClosed(audio); WaitEnded(ended);
        if (status().GetProperty("remoteDesktopAudioEnabled").GetBoolean()) throw new Exception("Revoked audio permission stayed enabled.");
    }
    local(new { command = "permissions", id, desktop = true, audio = true }, true);
    ended = EndSequence();
    using (var invalidInput = OpenAudio(address, pin, token))
    {
        using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(3));
        invalidInput.SendAsync(new ArraySegment<byte>(new byte[] { 1 }), WebSocketMessageType.Binary, true, deadline.Token).GetAwaiter().GetResult();
        // Drain any in-flight server packets until the send-only channel closes.
        var closed = false;
        while (!closed)
        {
            try { closed = invalidInput.ReceiveAsync(new ArraySegment<byte>(new byte[1275]), deadline.Token).GetAwaiter().GetResult().MessageType == WebSocketMessageType.Close; }
            catch (WebSocketException) { closed = true; }
        }
        WaitEnded(ended);
    }
    Console.WriteLine("PASS: Opus WebSocket subprotocol, ready-viewer/one-audio ownership, independent C# decode at 48 kHz stereo/20 ms, audio-only revocation, rejected application input and worker cleanup. Source is encoded synthetic silence, not live PC playback.");
}

void ExerciseHardware(HttpClient client, string token)
{
    JsonElement Get(string path)
    {
        using var request = new HttpRequestMessage(HttpMethod.Get, path);
        request.Headers.TryAddWithoutValidation("Authorization", "Bearer " + token);
        using var response = client.Send(request); response.EnsureSuccessStatusCode();
        using var json = JsonDocument.Parse(response.Content.ReadAsStringAsync().GetAwaiter().GetResult());
        return json.RootElement.Clone();
    }
    var outputs = Get("/api/v1/audio/outputs").EnumerateArray().ToArray();
    var expectedOutputs = new TapMyPC.Windows.Audio.WindowsAudioOutputs().List();
    if (outputs.Length != expectedOutputs.Count) throw new Exception("Audio output count differs from C# implementation.");
    foreach (var expected in expectedOutputs)
    {
        var item = outputs.Single(o => o.GetProperty("id").GetString() == expected.Id);
        if (item.GetProperty("name").GetString() != expected.Name || item.GetProperty("isDefault").GetBoolean() != expected.IsDefault)
            throw new Exception("Audio output metadata differs from C# implementation.");
    }
    var watch = Stopwatch.StartNew();
    var monitors = Get("/api/v1/monitors").EnumerateArray().ToArray();
    Console.WriteLine($"OBSERVATION: Rust monitor enumeration took {watch.Elapsed.TotalSeconds:F2} seconds.");
    var expectedMonitors = new TapMyPC.Windows.Display.WindowsMonitorController().ListAsync().GetAwaiter().GetResult();
    if (monitors.Length != expectedMonitors.Count) throw new Exception("Monitor count differs from C# implementation.");
    foreach (var expected in expectedMonitors)
    {
        var item = monitors.Single(m => m.GetProperty("id").GetString() == expected.Id);
        var brightness = item.GetProperty("brightness").ValueKind == JsonValueKind.Null ? (int?)null : item.GetProperty("brightness").GetInt32();
        if (item.GetProperty("name").GetString() != expected.Name || brightness != expected.Brightness
            || item.GetProperty("canSetBrightness").GetBoolean() != expected.CanSetBrightness
            || item.GetProperty("canSetPower").GetBoolean() != expected.CanSetPower)
            throw new Exception("Monitor metadata differs from C# implementation.");
    }
    foreach (var (path, payload) in new[] {
        ("/api/v1/monitors/brightness", new { id = "missing-monitor", brightness = 101 } as object),
        ("/api/v1/monitors/brightness", new { id = "missing-monitor", brightness = 50 } as object),
        ("/api/v1/audio/output", new { id = "missing-output" } as object) })
    {
        using var request = new HttpRequestMessage(HttpMethod.Put, path);
        request.Headers.TryAddWithoutValidation("Authorization", "Bearer " + token);
        request.Content = new StringContent(JsonSerializer.Serialize(payload), System.Text.Encoding.UTF8, "application/json");
        using var response = client.Send(request);
        if ((int)response.StatusCode != 400) throw new Exception("Unknown device/invalid brightness was accepted.");
    }
    if (Get("/api/v1/status").GetProperty("activity").GetArrayLength() != 0) throw new Exception("Rejected hardware requests created activity.");
    Console.WriteLine("PASS: audio output and monitor IDs/names/capabilities/brightness match independent C# reads; invalid requests rejected without activity. No output/brightness/power changes ran.");
}

void ExerciseAudio(HttpClient client, string token)
{
    // Keep the original endpoint object alive so cleanup restores that endpoint
    // even if the Windows default device changes during the test.
    TapMyPC.Windows.Audio.EndpointAudio.WithEndpoint(endpoint =>
    {
        System.Runtime.InteropServices.Marshal.ThrowExceptionForHR(endpoint.GetMasterVolumeLevelScalar(out var original));
        System.Runtime.InteropServices.Marshal.ThrowExceptionForHR(endpoint.GetMute(out var originalMuted));
        var originalState = ReadStatus();
        if (Math.Abs(originalState.volume - (int)Math.Round(original * 100)) > 1 || originalState.muted != originalMuted)
            throw new Exception("Rust audio status differs from independent Windows read.");
        JsonElement Put(string json, int expected, bool authorized = true, string path = "/api/v1/audio/volume")
        {
            using var request = new HttpRequestMessage(HttpMethod.Put, path);
            if (authorized) request.Headers.TryAddWithoutValidation("Authorization", "Bearer " + token);
            request.Content = new StringContent(json, System.Text.Encoding.UTF8, "application/json");
            using var response = client.Send(request);
            if ((int)response.StatusCode != expected) throw new Exception("Unexpected volume response: " + (int)response.StatusCode);
            using var document = JsonDocument.Parse(response.Content.ReadAsStringAsync().GetAwaiter().GetResult());
            return document.RootElement.Clone();
        }
        (int volume, bool muted, JsonElement activity) ReadStatus()
        {
            using var request = new HttpRequestMessage(HttpMethod.Get, "/api/v1/status");
            request.Headers.TryAddWithoutValidation("Authorization", "Bearer " + token);
            using var response = client.Send(request); response.EnsureSuccessStatusCode();
            using var document = JsonDocument.Parse(response.Content.ReadAsStringAsync().GetAwaiter().GetResult());
            var audio = document.RootElement.GetProperty("audio");
            return (audio.GetProperty("volume").GetInt32(), audio.GetProperty("muted").GetBoolean(), document.RootElement.GetProperty("activity").Clone());
        }
        try
        {
            Put("{\"volume\":0}", 401, false);
            foreach (var json in new[] { "{}", "null", "{\"volume\":-1}", "{\"volume\":101}", "{\"volume\":1.5}", "{\"volume\":true}", "{\"volume\":10,\"volume\":20}", "{" }) Put(json, 400);
            Put("{\"volume\":0,\"padding\":\"" + new string('x', 4100) + "\"}", 413);
            var unchanged = ReadStatus();
            if (unchanged.volume != originalState.volume || unchanged.muted != originalMuted || unchanged.activity.GetArrayLength() != 0)
                throw new Exception("Rejected audio requests modified state/activity.");
            // Lower by at most one percentage point; never unmute or increase volume.
            var target = Math.Max(0, originalState.volume - 1);
            var result = Put(JsonSerializer.Serialize(new { volume = target }), 200);
            var feedback = result.GetProperty("feedback");
            if (!result.GetProperty("accepted").GetBoolean() || feedback.GetProperty("phase").GetString() != "Succeeded"
                || feedback.GetProperty("audio").GetProperty("muted").GetBoolean() != originalMuted)
                throw new Exception("Invalid volume completion feedback.");
            var after = ReadStatus();
            System.Runtime.InteropServices.Marshal.ThrowExceptionForHR(endpoint.GetMasterVolumeLevelScalar(out var actual));
            System.Runtime.InteropServices.Marshal.ThrowExceptionForHR(endpoint.GetMute(out var actualMuted));
            if (Math.Abs(actual * 100 - target) > 1 || after.volume != (int)Math.Round(actual * 100) || actualMuted != originalMuted)
                throw new Exception("Native audio did not confirm Rust command.");
            if (after.activity[0].GetProperty("phase").GetString() != "Succeeded" || after.activity[1].GetProperty("phase").GetString() != "Running")
                throw new Exception("Audio activity ordering incorrect.");
            var mute = Put(JsonSerializer.Serialize(new { muted = originalMuted }), 200, path: "/api/v1/audio/mute");
            System.Runtime.InteropServices.Marshal.ThrowExceptionForHR(endpoint.GetMute(out var afterMute));
            if (afterMute != originalMuted || mute.GetProperty("feedback").GetProperty("phase").GetString() != "Succeeded") throw new Exception("Explicit mute request/readback failed.");
            Console.WriteLine("PASS: real Windows audio read/write, independent native readback, malformed/auth/body bounds, command activity, mute preserved.");
        }
        finally
        {
            var context = Guid.Empty;
            System.Runtime.InteropServices.Marshal.ThrowExceptionForHR(endpoint.SetMasterVolumeLevelScalar(original, ref context));
            System.Runtime.InteropServices.Marshal.ThrowExceptionForHR(endpoint.GetMasterVolumeLevelScalar(out var restored));
            System.Runtime.InteropServices.Marshal.ThrowExceptionForHR(endpoint.GetMute(out var restoredMuted));
            if (Math.Abs(restored - original) > 0.0001 || restoredMuted != originalMuted) throw new Exception("Original audio state was not restored.");
            Console.WriteLine("Original endpoint volume restored and mute unchanged.");
        }
        return 0;
    });
}

X509Certificate2 Issue(DateTimeOffset from, DateTimeOffset to)
{
    var request = new CertificateRequest("CN=" + keyName, rsa, HashAlgorithmName.SHA256, RSASignaturePadding.Pkcs1);
    var names = new SubjectAlternativeNameBuilder(); names.AddDnsName("localhost");
    request.CertificateExtensions.Add(names.Build());
    request.CertificateExtensions.Add(new X509BasicConstraintsExtension(false, false, 0, true));
    request.CertificateExtensions.Add(new X509KeyUsageExtension(X509KeyUsageFlags.DigitalSignature | X509KeyUsageFlags.KeyEncipherment, true));
    request.CertificateExtensions.Add(new X509EnhancedKeyUsageExtension(new OidCollection { new("1.3.6.1.5.5.7.3.1") }, false));
    var certificate = request.CreateSelfSigned(from, to);
    owned.Add(certificate);
    using var store = new X509Store(StoreName.My, StoreLocation.CurrentUser);
    store.Open(OpenFlags.ReadWrite); store.Add(certificate);
    return certificate;
}

static byte[] Pin(X509Certificate2 certificate) => SHA256.HashData(certificate.PublicKey.ExportSubjectPublicKeyInfo());

void Exchange(X509Certificate2 certificate, byte[] expectedPin, bool expectedSuccess, string scenario)
{
    var identityPath = Path.Combine(directory, Guid.NewGuid() + ".json");
    var readyPath = identityPath + ".ready";
    File.WriteAllText(identityPath, JsonSerializer.Serialize(new { CertificateThumbprint = certificate.Thumbprint }));
    var start = new ProcessStartInfo(executable) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true };
    start.ArgumentList.Add("--serve-once"); start.ArgumentList.Add(identityPath); start.ArgumentList.Add(readyPath);
    using var process = Process.Start(start) ?? throw new Exception("Rust process did not start.");
    var accepted = false;
    var validationSeen = false;
    var validationRejected = false;
    var applicationSent = false;
    try
    {
        var watch = Stopwatch.StartNew();
        while (!File.Exists(readyPath) && !process.HasExited && watch.Elapsed < TimeSpan.FromSeconds(10)) Thread.Sleep(10);
        if (!File.Exists(readyPath))
        {
            if (process.HasExited && !expectedSuccess && scenario == "expired leaf with matching pin"
                && process.ExitCode != 0 && process.StandardError.ReadToEnd().Contains("Certificate not currently valid", StringComparison.Ordinal))
            {
                Console.WriteLine("PASS: expired leaf refused by Rust preflight before opening listener.");
                return;
            }
            throw new Exception("Rust fixture did not become ready.");
        }
        int port = 0;
        while (!int.TryParse(File.ReadAllText(readyPath).Trim(), out port) && watch.Elapsed < TimeSpan.FromSeconds(10)) Thread.Sleep(10);
        using var tcp = new TcpClient();
        tcp.ConnectAsync("127.0.0.1", port).WaitAsync(TimeSpan.FromSeconds(5)).GetAwaiter().GetResult();
        tcp.ReceiveTimeout = 5000; tcp.SendTimeout = 5000;
        using var tls = new SslStream(tcp.GetStream(), false, (_, peer, _, _) =>
        {
            validationSeen = true;
            if (peer is null) return false;
            using var leaf = X509CertificateLoader.LoadCertificate(peer.GetRawCertData());
            var valid = DateTime.UtcNow >= leaf.NotBefore.ToUniversalTime() && DateTime.UtcNow <= leaf.NotAfter.ToUniversalTime()
                && CryptographicOperations.FixedTimeEquals(Pin(leaf), expectedPin);
            validationRejected = !valid;
            return valid;
        });
        tls.ReadTimeout = 5000; tls.WriteTimeout = 5000;
        try
        {
            tls.AuthenticateAsClient(new SslClientAuthenticationOptions { TargetHost = "localhost", EnabledSslProtocols = SslProtocols.Tls12 });
            tls.Write("PING"u8); applicationSent = true;
            Span<byte> reply = stackalloc byte[4]; tls.ReadExactly(reply);
            if (!reply.SequenceEqual("PONG"u8)) throw new Exception("Bad TLS exchange response.");
            accepted = true;
        }
        catch (AuthenticationException) when (!expectedSuccess) { }
    }
    finally
    {
        if (!process.WaitForExit(7000)) { process.Kill(); process.WaitForExit(); throw new Exception("Fixture timed out."); }
        if (expectedSuccess && process.ExitCode != 0) Console.Error.WriteLine("Rust fixture failure: " + process.StandardError.ReadToEnd());
    }
    if (accepted != expectedSuccess || (!expectedSuccess && applicationSent)) throw new Exception("Unexpected outcome: " + scenario);
    if (!expectedSuccess && (!validationSeen || !validationRejected)) throw new Exception("Negative case did not exercise pin validation: " + scenario);
    // Expired certificates may be refused by the Rust preflight before a client connects.
    if (expectedSuccess && (!validationSeen || process.ExitCode != 0)) throw new Exception("Handshake/server failure: " + scenario);
    Console.WriteLine("PASS: " + scenario);
}
