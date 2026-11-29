using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using Microsoft.AspNetCore.Http;
using Microsoft.AspNetCore.Builder;
using TapMyPC.Core.Devices;

namespace TapMyPC.Api;

internal sealed class BrowserAuthentication(X509Certificate2 certificate)
{
    private readonly string identity = Convert.ToHexString(SHA256.HashData(certificate.PublicKey.ExportSubjectPublicKeyInfo()))[..24];
    private string CookieName(HttpContext context) => $"__Host-TapMyPC-{identity}-{context.Connection.LocalPort}";
    internal static bool IsBrowserRequest(HttpContext context) =>
        context.Request.Headers["X-TapMyPC-Browser"] == "1" &&
        (HttpMethods.IsGet(context.Request.Method) ||
         context.Request.Headers.Origin == $"https://{context.Request.Host}");

    internal string? Read(HttpContext context) => IsBrowserRequest(context)
        ? context.Request.Cookies[CookieName(context)] : null;

    private static CookieOptions Options => new()
    {
        Secure = true, HttpOnly = true, SameSite = SameSiteMode.Strict, Path = "/",
        MaxAge = TimeSpan.FromDays(365), IsEssential = true
    };

    private void Save(HttpContext context, string credential) =>
        context.Response.Cookies.Append(CookieName(context), credential, Options);

    internal void Map(WebApplication app, PairingService pairing)
    {
        app.MapPost("/api/v1/browser/pair", (HttpContext context, Contracts.PairRequest request) =>
        {
            if (!IsBrowserRequest(context)) return Results.StatusCode(403);
            Save(context, pairing.Pair(request.Code ?? "", request.Name ?? ""));
            return Results.Ok(new { paired = true });
        });
        app.MapPost("/api/v1/browser/session", (HttpContext context) =>
        {
            if (!IsBrowserRequest(context)) return Results.StatusCode(403);
            var authorization = context.Request.Headers.Authorization.ToString();
            if (!authorization.StartsWith("Bearer ", StringComparison.Ordinal)) return Results.StatusCode(401);
            // Retain the existing credential so a lost migration response can be retried safely.
            // The shared authentication middleware has already verified it against current pairing state.
            Save(context, authorization[7..]);
            return Results.Ok(new { paired = true });
        });
        app.MapGet("/api/v1/browser/session", () => Results.Ok(new { paired = true }));
        app.MapDelete("/api/v1/browser/session", (HttpContext context) =>
        {
            if (!IsBrowserRequest(context)) return Results.StatusCode(403);
            context.Response.Cookies.Delete(CookieName(context), Options);
            return Results.Ok(new { forgotten = true });
        });
    }
}
