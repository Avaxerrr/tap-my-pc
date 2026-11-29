using System.Windows;
using System.Windows.Threading;
using TapMyPC.Desktop.Features.Settings;

namespace TapMyPC.Desktop.Presentation;

public partial class ConnectionDiagnosticsWindow : Window
{
    private readonly DispatcherTimer liveTimer;
    public ConnectionDiagnosticsWindow()
    {
        InitializeComponent();
        liveTimer = new DispatcherTimer(TimeSpan.FromSeconds(1), DispatcherPriority.Background,
            (_, _) => RefreshLive(), Dispatcher);
        IsVisibleChanged += (_, _) => { if (IsVisible) liveTimer.Start(); else liveTimer.Stop(); };
        Closed += (_, _) => liveTimer.Stop();
    }

    private void RefreshLive()
    {
        // Newest events are at the top. Freeze the snapshot while someone reads/copies older text.
        var reading = Events.VerticalOffset > 1 || Events.SelectionLength > 0;
        LiveStatus.Text = reading ? "Paused while reading · return to the top and deselect to resume" : "Live · updates every second";
        if (!reading && DataContext is SettingsViewModel settings) settings.RefreshDiagnosticsLive();
    }
}
