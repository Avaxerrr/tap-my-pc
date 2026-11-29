namespace TapMyPC.Windows.Settings;

public sealed class ConnectionDiagnostics(string directory)
{
    private readonly string path = Path.Combine(directory, "connection.log");
    private readonly object gate = new();
    private string last = "";
    private DateTimeOffset verboseUntil;
    public DateTimeOffset VerboseUntil { get { lock (gate) return verboseUntil; } }
    public void ToggleVerbose()
    {
        lock (gate)
        {
            bool enable = verboseUntil <= DateTimeOffset.UtcNow;
            verboseUntil = enable ? DateTimeOffset.UtcNow.AddMinutes(15) : default;
            RecordLocked(enable ? "Verbose logging enabled for 15 minutes." : "Verbose logging stopped.", false);
        }
    }

    public void Record(string entry, bool detail = false)
    {
        lock (gate) RecordLocked(entry, detail);
    }

    private void RecordLocked(string entry, bool detail)
    {
        if (verboseUntil <= DateTimeOffset.UtcNow && (entry == last || detail)) return;
        last = entry;
        try
        {
            Directory.CreateDirectory(directory);
            if (File.Exists(path) && new FileInfo(path).Length >= 32768)
                File.Move(path, path + ".previous", true);
            File.AppendAllText(path, $"{DateTimeOffset.UtcNow:O} {entry}{Environment.NewLine}");
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
    }

    public void Clear()
    {
        lock (gate)
        {
            File.Delete(path + ".previous");
            File.Delete(path);
            last = "";
        }
    }

    // Export only structured fields; free-form errors, addresses and names stay in the local full log.
    public string EventSummary()
    {
        var pattern = new System.Text.RegularExpressions.Regex(
            @"^(?<time>\d{4}-\d{2}-\d{2}T[0-9:.]+\+00:00) (?<route>WiFi|Tailscale|Bluetooth) (?<operation>Status|Pairing) HTTP (?<status>[0-9]{3}) request=(?<id>[0-9a-f]{32}) (?:from=[^\r\n ]+ listener=[^\r\n ]+|via=RFCOMM) elapsedMs=(?<elapsed>[0-9]+)$");
        var rows = Report().Split(['\r', '\n'], StringSplitOptions.RemoveEmptyEntries)
            .Select(line => pattern.Match(line)).Where(match => match.Success)
            .Select(m => $"{m.Groups["time"].Value} {m.Groups["route"].Value} {m.Groups["operation"].Value} HTTP {m.Groups["status"].Value} request={m.Groups["id"].Value} elapsedMs={m.Groups["elapsed"].Value}");
        return "Connection event summary. Addresses, names and free-form details omitted." + Environment.NewLine + string.Join(Environment.NewLine, rows);
    }

    public string Report()
    {
        lock (gate) return string.Concat(new[] { path + ".previous", path }
            .Where(File.Exists).Select(File.ReadAllText));
    }
}
