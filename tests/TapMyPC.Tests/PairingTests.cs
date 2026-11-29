using Microsoft.Extensions.Time.Testing;
using TapMyPC.Core.Devices;

namespace TapMyPC.Tests;

public class PairingTests
{
    [Fact]
    public void AutomaticEnrollmentIsConsumedAcrossExpiryClosureAndReload()
    {
        var store = new MemoryStore();
        var clock = new FakeTimeProvider();
        var service = new PairingService(store, clock);
        Assert.NotNull(service.TryOpenInitialPairing());
        for (var i = 0; i < 20; i++) Assert.Null(service.TryOpenInitialPairing());
        clock.Advance(TimeSpan.FromMinutes(6));
        Assert.False(service.IsPairingOpen);
        Assert.Null(service.TryOpenInitialPairing());
        service = new PairingService(store, clock);
        Assert.Null(service.TryOpenInitialPairing());
        service.OpenPairingSession();
        service.ClosePairing();
        Assert.Null(service.TryOpenInitialPairing());
    }

    [Fact]
    public void RegeneratedInvitationsAndRestartShareTheFailureBudget()
    {
        var store = new MemoryStore();
        var clock = new FakeTimeProvider();
        var service = new PairingService(store, clock);
        for (var i = 0; i < 5; i++)
        {
            service.OpenPairingSession();
            Assert.Throws<UnauthorizedAccessException>(() => service.PairQr("wrong", "Phone"));
            service = new PairingService(store, clock);
        }
        Assert.Throws<InvalidOperationException>(() => service.OpenPairingSession());
        clock.Advance(PairingService.PairingAttemptWindow);
        Assert.Null(service.TryOpenInitialPairing());
        var session = service.OpenPairingSession();
        Assert.NotEmpty(service.PairQr(session.QrSecret, "Phone"));
    }

    [Fact]
    public void CredentialSurvivesReloadAndRevocationInvalidatesIt()
    {
        var store = new MemoryStore(); var clock = new FakeTimeProvider(); var pairing = new PairingService(store, clock);
        var token = pairing.Pair(pairing.OpenPairing().Code, "Android");
        Assert.True(pairing.Authorize(token));
        Assert.DoesNotContain(token, store.Devices.Select(d => d.TokenHash));
        var reloaded = new PairingService(store, clock);
        Assert.True(reloaded.Authorize(token));
        reloaded.Revoke(Assert.Single(reloaded.Clients).Id);
        Assert.False(reloaded.Authorize(token));
    }

    [Fact]
    public void PairingCodeIsSingleUseAndExpires()
    {
        var clock = new FakeTimeProvider(); var pairing = new PairingService(new MemoryStore(), clock);
        var code = pairing.OpenPairing().Code; pairing.Pair(code, "Phone");
        Assert.Throws<UnauthorizedAccessException>(() => pairing.Pair(code, "Other"));
        code = pairing.OpenPairing().Code; clock.Advance(TimeSpan.FromMinutes(5));
        Assert.Throws<UnauthorizedAccessException>(() => pairing.Pair(code, "Phone"));
    }

    [Fact]
    public void SlowFailuresStillCloseTheInvitationAfterFiveAttempts()
    {
        var clock = new FakeTimeProvider();
        var service = new PairingService(new MemoryStore(), clock);
        service.OpenPairingSession();
        for (var i = 0; i < 5; i++)
        {
            Assert.Throws<UnauthorizedAccessException>(() => service.Pair("wrong", "Phone"));
            clock.Advance(TimeSpan.FromSeconds(50));
        }
        Assert.False(service.IsPairingOpen);
        Assert.Null(service.TryOpenInitialPairing());
    }

    [Fact]
    public void LocalSettingsPreservesLockoutAndExistingCredentials()
    {
        var path = Path.Combine(Path.GetTempPath(), "TapMyPC-pairing-test-" + Guid.NewGuid().ToString("N"));
        try
        {
            var clock = new FakeTimeProvider();
            var store = new TapMyPC.Windows.Settings.LocalSettings(path, path);
            var service = new PairingService(store, clock);
            var token = service.Pair(service.OpenPairing().Code, "Existing phone");
            service.OpenPairingSession();
            for (var i = 0; i < 5; i++)
                Assert.Throws<UnauthorizedAccessException>(() => service.Pair("wrong", "New phone"));
            service = new PairingService(new TapMyPC.Windows.Settings.LocalSettings(path, path), clock);
            Assert.True(service.Authorize(token));
            Assert.Null(service.TryOpenInitialPairing());
            Assert.Throws<InvalidOperationException>(() => service.OpenPairingSession());
        }
        finally { if (Directory.Exists(path)) Directory.Delete(path, true); }
    }

    [Fact]
    public void FiveWrongAttemptsClosePairingWindow()
    {
        var clock = new FakeTimeProvider();
        var pairing = new PairingService(new MemoryStore(), clock); var code = pairing.OpenPairing().Code;
        for (var i = 0; i < 5; i++) Assert.Throws<UnauthorizedAccessException>(() => pairing.Pair("wrong", "Phone"));
        Assert.Throws<UnauthorizedAccessException>(() => pairing.Pair(code, "Phone"));
        Assert.Throws<InvalidOperationException>(() => pairing.OpenPairing());
        clock.Advance(PairingService.PairingAttemptWindow);
        Assert.False(pairing.IsPairingOpen);
        Assert.Null(pairing.TryOpenInitialPairing());
        Assert.NotEmpty(pairing.Pair(pairing.OpenPairing().Code, "Phone"));
    }
}
