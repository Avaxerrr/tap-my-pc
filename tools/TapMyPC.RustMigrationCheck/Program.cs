using System.Diagnostics;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using System.Text.Json.Nodes;
using TapMyPC.Core.Devices;
using TapMyPC.Core.Shortcuts;
using TapMyPC.Windows.Settings;

if (args.Length != 1) throw new ArgumentException("Pass the built Rust host executable.");
var executable = Path.GetFullPath(args[0]);
if (!File.Exists(executable)) throw new FileNotFoundException("Rust host executable missing.");
var temporaryParent = Path.GetFullPath(Path.GetTempPath());
var root = Path.Combine(temporaryParent, "TapMyPC-RustMigration-" + Guid.NewGuid().ToString("N"));
Directory.CreateDirectory(root);
var keyName = "TapMyPC-RustMigration-" + Guid.NewGuid();
using var key = CngKey.Create(CngAlgorithm.Rsa, keyName, new CngKeyCreationParameters {
    Provider = CngProvider.MicrosoftSoftwareKeyStorageProvider, ExportPolicy = CngExportPolicies.None,
    KeyUsage = CngKeyUsages.Signing | CngKeyUsages.Decryption,
    Parameters = { new CngProperty("Length", BitConverter.GetBytes(2048), CngPropertyOptions.None) }
});
using var rsa = new RSACng(key);
using var certificate = new CertificateRequest("CN=" + keyName, rsa, HashAlgorithmName.SHA256, RSASignaturePadding.Pkcs1)
    .CreateSelfSigned(DateTimeOffset.UtcNow.AddDays(-1), DateTimeOffset.UtcNow.AddYears(1));
using var certificates = new X509Store(StoreName.My, StoreLocation.CurrentUser);
certificates.Open(OpenFlags.ReadWrite);
try
{
    certificates.Add(certificate);
    var source = Path.Combine(root, "source");
    var settings = new LocalSettings(source);
    settings.SaveIdentity(new(certificate.Thumbprint));
    settings.SaveHost(new(ShowNotifications: false, TailscaleEnabled: true));
    settings.SaveAppearance(new("Amber", "Plum"));
    var originalRule = new LanFirewall("TapMyPC managed (fixture) original", executable, "Fixture Ethernet", "192.0.2.10", 45831, 2);
    settings.SaveFirewallJournal(new[] { originalRule });
    var revoked = new PairedDevice(Guid.NewGuid(), "Revoked phone", Hash(), DateTimeOffset.UtcNow);
    var retained = new PairedDevice(Guid.NewGuid(), "Retained phone", Hash(), DateTimeOffset.UtcNow, true, true, false);
    settings.Save(new[] { revoked, retained });
    settings.SavePairingProtection(new(true));
    settings.SaveShortcuts(new[] {
        new ApprovedShortcut(Guid.NewGuid(), "Docs", ShortcutKind.Website, "https://example.com/private"),
        new ApprovedShortcut(Guid.NewGuid(), "Editor", ShortcutKind.App, Path.Combine(Environment.SystemDirectory, "cmd.exe"))
    });
    var original = Fingerprints(source);
    var candidate = Path.Combine(root, "candidate");
    Run(true, "--prepare-migration", source, candidate);
    if (!new LocalSettings(candidate).ReadFirewallJournal().SequenceEqual(new[] { originalRule })) throw new Exception("Migration lost the firewall ownership journal.");
    var currentRule = originalRule with { Name = "TapMyPC managed (fixture) current", Port = 45832 };
    new LocalSettings(candidate).SaveFirewallJournal(new[] { currentRule });
    var snapshotPath = Path.Combine(candidate, "pairing-state.json");
    var snapshot = JsonNode.Parse(File.ReadAllText(snapshotPath))!;
    snapshot["Pairing"]!["Devices"]!.AsArray().RemoveAt(0);
    snapshot["Pairing"]!["Host"]!["BluetoothEnabled"] = false;
    var resetAt = DateTimeOffset.UtcNow.AddMinutes(1);
    snapshot["Pairing"]!["Protection"]!["FailedAttempts"] = 5;
    snapshot["Pairing"]!["Protection"]!["AttemptsResetAt"] = resetAt;
    File.WriteAllText(snapshotPath, snapshot.ToJsonString());
    var sourceHash = Convert.ToHexString(SHA256.HashData(File.ReadAllBytes(snapshotPath)));
    var stateForFirstExport = File.ReadAllBytes(snapshotPath);
    var rollback = Path.Combine(root, "rollback");
    Run(true, "--prepare-rollback", candidate, rollback);
    var restored = new LocalSettings(rollback);
    if (!restored.ReadFirewallJournal().SequenceEqual(new[] { currentRule })) throw new Exception("Rollback restored stale firewall ownership.");
    var devices = restored.Load();
    if (devices.Count != 1 || devices[0] != retained || devices.Any(d => d.Id == revoked.Id)) throw new Exception("Rollback revived revoked authority or changed retained credentials/permissions.");
    var protection = restored.LoadPairingProtection();
    if (!protection.AutomaticEnrollmentUsed || protection.FailedAttempts != 5 || protection.AttemptsResetAt != resetAt) throw new Exception("Rollback lost pairing lockout.");
    if (restored.ReadIdentity()?.CertificateThumbprint != certificate.Thumbprint || restored.ReadAppearance() != settings.ReadAppearance()) throw new Exception("Rollback lost identity/appearance.");
    var host = restored.ReadHost();
    if (host.ConnectionsEnabled || host.ShowNotifications || !host.TailscaleEnabled) throw new Exception("Rollback enabled a disabled transport or lost preferences.");
    if (!restored.LoadShortcuts().SequenceEqual(settings.LoadShortcuts())) throw new Exception("Rollback shortcut kinds/targets changed.");
    var manifest = JsonNode.Parse(File.ReadAllText(Path.Combine(rollback, "rust-rollback.json")))!;
    if (manifest["sourceSha256"]!.GetValue<string>() != sourceHash || !manifest["connectionsDisabledForCompatibility"]!.GetValue<bool>()) throw new Exception("Rollback proof/compatibility notice missing.");
    var exportedFiles = manifest["files"]!.AsArray();
    if (exportedFiles.Count != 7) throw new Exception("Rollback file set incomplete.");
    foreach (var file in exportedFiles) {
        var filePath = Path.Combine(rollback, file!["name"]!.GetValue<string>());
        if (Convert.ToHexString(SHA256.HashData(File.ReadAllBytes(filePath))) != file["sha256"]!.GetValue<string>()) throw new Exception("Rollback file digest mismatch.");
    }
    if (Convert.ToHexString(SHA256.HashData(File.ReadAllBytes(snapshotPath))) != sourceHash) throw new Exception("Export modified candidate state.");
    var exported = Fingerprints(rollback);
    Run(false, "--prepare-rollback", candidate, rollback);
    if (!exported.SequenceEqual(Fingerprints(rollback))) throw new Exception("Existing rollback destination was overwritten.");
    using (var locked = new FileStream(Path.Combine(candidate, "state.lock"), FileMode.Open, FileAccess.ReadWrite, FileShare.None)) {
        var destination = Path.Combine(root, "locked-export");
        Run(false, "--prepare-rollback", candidate, destination);
        if (Directory.Exists(destination)) throw new Exception("Locked state published an export.");
    }
    snapshot["Pairing"]!["Protection"]!["FailedAttempts"] = 0;
    snapshot["Pairing"]!["Protection"]!["AttemptsResetAt"] = null;
    File.WriteAllText(snapshotPath, snapshot.ToJsonString());
    var emptyProtection = Path.Combine(root, "empty-protection");
    Run(true, "--prepare-rollback", candidate, emptyProtection);
    var empty = new LocalSettings(emptyProtection).LoadPairingProtection();
    if (empty.AttemptsResetAt != default || empty.FailedAttempts != 0 || !empty.AutomaticEnrollmentUsed) throw new Exception("Empty protection/date compatibility failed.");
    if (!original.SequenceEqual(Fingerprints(source))) throw new Exception("Original C# source files changed.");
    var appliedPath = Path.Combine(root, "applied-settings");
    File.WriteAllBytes(snapshotPath, stateForFirstExport);
    var exportedDevices = Path.Combine(rollback, "devices.json");
    var savedDevices = File.ReadAllBytes(exportedDevices);
    File.AppendAllText(exportedDevices, " ");
    Run(false, "--apply-rollback-isolated", candidate, rollback, appliedPath);
    if (Directory.Exists(appliedPath)) throw new Exception("Tampered export touched destination.");
    File.WriteAllBytes(exportedDevices, savedDevices);
    var savedState = File.ReadAllBytes(snapshotPath);
    File.AppendAllText(snapshotPath, " ");
    Run(false, "--apply-rollback-isolated", candidate, rollback, appliedPath);
    if (Directory.Exists(appliedPath)) throw new Exception("Stale export touched destination.");
    File.WriteAllBytes(snapshotPath, savedState);
    Run(true, "--apply-rollback-isolated", candidate, rollback, appliedPath);
    var applied = new LocalSettings(appliedPath);
    if (!applied.Load().SequenceEqual(new[] { retained }) || !applied.ReadFirewallJournal().SequenceEqual(new[] { currentRule })) throw new Exception("Applied settings lost current authority or firewall ownership.");
    applied.Save(Array.Empty<PairedDevice>());
    var appliedBefore = Fingerprints(appliedPath);
    Run(false, "--apply-rollback-isolated", candidate, rollback, appliedPath);
    if (!appliedBefore.SequenceEqual(Fingerprints(appliedPath))) throw new Exception("Repeated apply replayed old credentials.");
    var interruptedExport = Path.Combine(root, "interrupted-export");
    Run(true, "--prepare-rollback", candidate, interruptedExport);
    var interruptedTarget = Path.Combine(root, "interrupted-target"); Directory.CreateDirectory(interruptedTarget);
    var readOnlyAppearance = Path.Combine(interruptedTarget, "appearance.json"); File.WriteAllText(readOnlyAppearance, "{}");
    File.SetAttributes(readOnlyAppearance, FileAttributes.ReadOnly);
    try { Run(false, "--apply-rollback-isolated", candidate, interruptedExport, interruptedTarget); }
    finally { File.SetAttributes(readOnlyAppearance, FileAttributes.Normal); }
    var rejectedIncomplete = false;
    try { new LocalSettings(interruptedTarget).Load(); } catch (InvalidOperationException) { rejectedIncomplete = true; }
    if (!rejectedIncomplete) throw new Exception("Interrupted settings publication did not fail closed in actual C# reader.");
    Run(false, "--apply-rollback-isolated", candidate, interruptedExport, interruptedTarget);
    if (!original.SequenceEqual(Fingerprints(source))) throw new Exception("Rollback apply modified original C# fixture source.");
    Console.WriteLine("PASS: current-authority rollback applies to isolated C# settings; stale/tampered exports are rejected before writes, repeats cannot revive credentials, and an interrupted multi-file apply fails closed in the actual C# reader.");
    Console.WriteLine("PASS: actual C# LocalSettings reads current-state rollback; revocations, hashes, permissions, lockout, key locator, themes and numeric shortcuts survive. Disabled Bluetooth keeps C# connections off. Existing/locked outputs fail closed; source unchanged. No production settings applied.");
}
finally
{
    certificates.Remove(certificate);
    key.Delete();
    var resolved = Path.GetFullPath(root);
    if (Path.GetDirectoryName(resolved)?.TrimEnd(Path.DirectorySeparatorChar) != temporaryParent.TrimEnd(Path.DirectorySeparatorChar)
        || !Path.GetFileName(resolved).StartsWith("TapMyPC-RustMigration-", StringComparison.Ordinal)) throw new Exception("Refusing cleanup outside the owned temporary root.");
    Directory.Delete(resolved, recursive: true);
    Console.WriteLine("Owned migration fixtures/certificate/key removed.");
}

string Hash() => Convert.ToHexString(SHA256.HashData(RandomNumberGenerator.GetBytes(32)));
string[] Fingerprints(string directory) => Directory.GetFiles(directory).Order().Select(p => Path.GetFileName(p) + ":" + Convert.ToHexString(SHA256.HashData(File.ReadAllBytes(p)))).ToArray();
void Run(bool success, params string[] arguments)
{
    var start = new ProcessStartInfo(executable) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardError = true };
    foreach (var argument in arguments) start.ArgumentList.Add(argument);
    using var process = Process.Start(start) ?? throw new Exception("Rust migration tool did not start.");
    if (!process.WaitForExit(15000)) { process.Kill(); process.WaitForExit(); throw new Exception("Owned migration tool timed out."); }
    if ((process.ExitCode == 0) != success) throw new Exception("Unexpected migration result: " + process.StandardError.ReadToEnd());
}
