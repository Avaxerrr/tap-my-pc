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

    public string Report()
    {
        lock (gate) return string.Concat(new[] { path + ".previous", path }
            .Where(File.Exists).Select(File.ReadAllText));
    }
}
