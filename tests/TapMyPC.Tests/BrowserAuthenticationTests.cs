using System.Net;
using System.Net.Http.Json;
using System.Text.Json;

namespace TapMyPC.Tests;

public sealed partial class ApiTests
{
    private HttpRequestMessage BrowserRequest(HttpMethod method, string path, object? body = null)
    {
        var request = new HttpRequestMessage(method, path);
        request.Headers.Add("X-TapMyPC-Browser", "1");
        if (method != HttpMethod.Get) request.Headers.Add("Origin", client.BaseAddress!.GetLeftPart(UriPartial.Authority));
        if (body is not null) request.Content = JsonContent.Create(body);
        return request;
    }

    private async Task<HttpResponseMessage> PairBrowser()
    {
        using var request = BrowserRequest(HttpMethod.Post, "/api/v1/browser/pair",
            new { code = pairing.OpenPairing().Code, name = "Browser" });
        var response = await client.SendAsync(request);
        response.EnsureSuccessStatusCode();
        return response;
    }

    [Fact]
    public async Task BrowserPairingUsesProtectedCookieAndRequiresExplicitSameOriginRequests()
    {
        using var response = await PairBrowser();
        var cookie = Assert.Single(response.Headers.GetValues("Set-Cookie"));
        Assert.StartsWith("__Host-TapMyPC-", cookie);
        Assert.Contains("secure", cookie); Assert.Contains("httponly", cookie);
        Assert.Contains("samesite=strict", cookie); Assert.Contains("path=/", cookie);
        Assert.DoesNotContain("domain=", cookie);
        var body = await response.Content.ReadFromJsonAsync<JsonElement>();
        Assert.False(body.TryGetProperty("token", out _));
        Assert.Single(pairing.Clients);
        using var status = BrowserRequest(HttpMethod.Get, "/api/v1/status");
        Assert.Equal(HttpStatusCode.OK, (await client.SendAsync(status)).StatusCode);
        // An ambient cookie alone cannot authorize a request.
        Assert.Equal(HttpStatusCode.Unauthorized, (await client.GetAsync("/api/v1/status")).StatusCode);
        using var missingOrigin = new HttpRequestMessage(HttpMethod.Post, "/api/v1/display/off");
        missingOrigin.Headers.Add("X-TapMyPC-Browser", "1");
        missingOrigin.Content = JsonContent.Create(new { });
        Assert.Equal(HttpStatusCode.Unauthorized, (await client.SendAsync(missingOrigin)).StatusCode);
        using var foreign = BrowserRequest(HttpMethod.Post, "/api/v1/display/off", new { });
        foreign.Headers.Remove("Origin"); foreign.Headers.Add("Origin", "https://unrelated.example");
        Assert.Equal(HttpStatusCode.Forbidden, (await client.SendAsync(foreign)).StatusCode);
        Assert.Equal(0, device.DisplaysOff);
        using var allowed = BrowserRequest(HttpMethod.Post, "/api/v1/display/off", new { });
        Assert.Equal(HttpStatusCode.OK, (await client.SendAsync(allowed)).StatusCode);
        Assert.Equal(1, device.DisplaysOff);
    }

    [Fact]
    public async Task LegacyMigrationPreservesPairingAndCanRepeatAfterLostReply()
    {
        await Authenticate();
        var id = pairing.Clients.Single().Id;
        pairing.SetRemoteDesktopAccess(id, true);
        for (var attempt = 0; attempt < 2; attempt++)
        {
            using var migration = BrowserRequest(HttpMethod.Post, "/api/v1/browser/session", new { });
            using var response = await client.SendAsync(migration);
            Assert.Equal(HttpStatusCode.OK, response.StatusCode);
            Assert.False((await response.Content.ReadFromJsonAsync<JsonElement>()).TryGetProperty("token", out _));
        }
        client.DefaultRequestHeaders.Authorization = null;
        using var status = BrowserRequest(HttpMethod.Get, "/api/v1/status");
        Assert.Equal(HttpStatusCode.OK, (await client.SendAsync(status)).StatusCode);
        Assert.Equal(id, Assert.Single(pairing.Clients).Id);
        Assert.True(pairing.AllowsRemoteDesktop(id));
        pairing.Revoke(id);
        using var revoked = BrowserRequest(HttpMethod.Get, "/api/v1/status");
        Assert.Equal(HttpStatusCode.Unauthorized, (await client.SendAsync(revoked)).StatusCode);
    }

    [Fact]
    public async Task ForgetClearsCookieWhileRetainingPcSideRevocationControl()
    {
        using var paired = await PairBrowser();
        using var forget = BrowserRequest(HttpMethod.Delete, "/api/v1/browser/session");
        Assert.Equal(HttpStatusCode.OK, (await client.SendAsync(forget)).StatusCode);
        using var status = BrowserRequest(HttpMethod.Get, "/api/v1/status");
        Assert.Equal(HttpStatusCode.Unauthorized, (await client.SendAsync(status)).StatusCode);
        Assert.Single(pairing.Clients);
    }

    [Fact]
    public async Task ForeignPortAndInvalidBearerCannotUseAnAmbientCookie()
    {
        using var paired = await PairBrowser();
        using var foreignPort = BrowserRequest(HttpMethod.Get, "/api/v1/status");
        foreignPort.Headers.Host = "127.0.0.1:1";
        Assert.Equal(HttpStatusCode.BadRequest, (await client.SendAsync(foreignPort)).StatusCode);
        using var badBearer = BrowserRequest(HttpMethod.Get, "/api/v1/status");
        badBearer.Headers.Authorization = new("Bearer", new string('0', 64));
        Assert.Equal(HttpStatusCode.Unauthorized, (await client.SendAsync(badBearer)).StatusCode);
    }

    [Fact]
    public async Task BrowserEnrollmentWithoutOriginCannotConsumeInvitation()
    {
        var code = pairing.OpenPairing().Code;
        Assert.Equal(HttpStatusCode.Forbidden, (await client.PostAsJsonAsync("/api/v1/browser/pair", new { code, name = "Browser" })).StatusCode);
        Assert.True(pairing.IsPairingOpen);
        Assert.Empty(pairing.Clients);
    }
}
