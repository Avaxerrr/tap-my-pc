using System.ComponentModel;
using System.Windows;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Threading;
using TapMyPC.Desktop.Features.Settings;
using TapMyPC.Desktop.Presentation;
using System.Windows.Controls;
using System.Windows.Media.Animation;

namespace TapMyPC.Desktop;

public partial class MainWindow : Window
{
    private IInputElement? returnFocus;
    private bool switchingDrawer;

    private readonly HashSet<TapMyPC.Windows.Settings.LanFirewall> prompted = [];
    private bool showingFirewall;
    private ConnectionDiagnosticsWindow? diagnosticsWindow;
    private bool connectionPulsing;
    public MainWindow()
    {
        InitializeComponent();
        AppearanceViewModel.Apply(Resources, null);
        Activated += (_, _) => QueueFirewallPrompt();
        SizeChanged += (_, _) => UpdateDashboardLayout();
        IsVisibleChanged += (_, _) =>
        {
            UpdateConnectionPulse();
            if (!IsVisible) diagnosticsWindow?.Close();
        };
        SettingsPanel.IsVisibleChanged += (_, _) => UpdateMonitoringVisibility();
        StateChanged += (_, _) =>
        {
            UpdateConnectionPulse();
            UpdateMonitoringVisibility();
        };
    }

    private void OpenDiagnostics_Click(object sender, RoutedEventArgs e)
    {
        if (DataContext is not SettingsViewModel settings) return;
        settings.ReadDiagnostics.Execute(null);
        if (diagnosticsWindow is { } existing)
        {
            if (existing.WindowState == WindowState.Minimized) existing.WindowState = WindowState.Normal;
            existing.Activate();
            return;
        }
        var dialog = new ConnectionDiagnosticsWindow { Owner = this, DataContext = settings };
        diagnosticsWindow = dialog;
        dialog.Closed += (_, _) => diagnosticsWindow = null;
        foreach (var resource in Resources.MergedDictionaries) dialog.Resources.MergedDictionaries.Add(resource);
        foreach (var key in Resources.Keys) dialog.Resources[key] = Resources[key];
        dialog.Show();
    }

    private void QueueFirewallPrompt()
    {
        if (!IsActive || !IsVisible || DataContext is not SettingsViewModel settings ||
            settings.FirewallTarget is not { } target || !settings.FirewallRuleMissing || prompted.Contains(target)) return;
        Dispatcher.BeginInvoke(DispatcherPriority.ContextIdle, () =>
        {
            if (IsActive && IsVisible && settings.FirewallTarget == target && settings.FirewallRuleMissing && !prompted.Contains(target))
                ShowFirewallPrompt(settings);
        });
    }

    private void Firewall_Click(object sender, RoutedEventArgs e)
    {
        if (DataContext is SettingsViewModel settings) ShowFirewallPrompt(settings);
    }

    private void ShowFirewallPrompt(SettingsViewModel settings)
    {
        if (showingFirewall || settings.FirewallTarget is not { } target || !settings.CanConfigureFirewall) return;
        showingFirewall = true;
        prompted.Add(target);
        try
        {
            var profile = target.Profile switch { 1 => "Domain", 2 => "Private", _ => "Public" };
            var message = $"Allow phones on your local subnet to reach TapMyPC through Windows Firewall?\n\n" +
                $"{target.Adapter} · {profile} network\n{target.Address} · TCP port {target.Port}\n\n" +
                "Yes requests administrator approval for this app. Phones still need to pair. " +
                "Choose No to skip and set it up later in Configure → Connections.";
            if (MessageBox.Show(this, message, "TapMyPC · Set up firewall access", MessageBoxButton.YesNo,
                MessageBoxImage.Question, MessageBoxResult.No) == MessageBoxResult.Yes && settings.FirewallTarget == target &&
                settings.ConfigureFirewall.CanExecute(null)) settings.ConfigureFirewall.Execute(null);
        }
        finally { showingFirewall = false; }
    }

    private void UpdateDashboardLayout()
    {
        var wide = ActualWidth >= 1120;
        Dashboard.ColumnDefinitions[0].Width = new GridLength(wide ? 1.4 : 1, GridUnitType.Star);
        Dashboard.ColumnDefinitions[1].Width = new GridLength(wide ? 24 : 0);
        Dashboard.ColumnDefinitions[2].Width = wide ? new GridLength(1, GridUnitType.Star) : new GridLength(0);
        Grid.SetColumn(Preferences, wide ? 2 : 0);
        Grid.SetRow(Preferences, wide ? 0 : 3);
        Grid.SetRowSpan(Preferences, wide ? 3 : 1);
    }

    private ToggleButton[] DrawerToggles => [PairDrawerToggle, ActivityDrawerToggle, SettingsDrawerToggle];

    // Drawer state and keyboard navigation are presentation-only; commands stay in the view model.
    private void Drawer_Checked(object sender, RoutedEventArgs e)
    {
        if (switchingDrawer || sender is not ToggleButton selected) return;
        if (selected == SettingsDrawerToggle) ShowConfigureContent();
        switchingDrawer = true;
        try
        {
            returnFocus ??= Keyboard.FocusedElement;
            foreach (var toggle in DrawerToggles)
                if (toggle != selected) toggle.IsChecked = false;
        }
        finally { switchingDrawer = false; }
        if (selected == SettingsDrawerToggle && DataContext is SettingsViewModel settings)
            _ = settings.RemoteDesktop.PollAsync();
        var panel = selected == PairDrawerToggle ? PairPanel : selected == ActivityDrawerToggle ? ActivityPanel : SettingsPanel;
        Dispatcher.BeginInvoke(DispatcherPriority.Input, new Action(() =>
        {
            if (selected.IsChecked != true) return;
            panel.Focus();
            panel.MoveFocus(new TraversalRequest(FocusNavigationDirection.First));
        }));
    }

    private void Drawer_Unchecked(object sender, RoutedEventArgs e)
    {
        if (switchingDrawer) return;
        Dispatcher.BeginInvoke(DispatcherPriority.Input, new Action(() =>
        {
            if (DrawerToggles.Any(toggle => toggle.IsChecked == true)) return;
            if (returnFocus is UIElement { IsVisible: true, IsEnabled: true } element) element.Focus();
            else PairAction.Focus();
            returnFocus = null;
        }));
    }

    private void OpenRemoteDesktopSettings_Click(object sender, RoutedEventArgs e)
    {
        ShowConfigureContent();
        SettingsDrawerToggle.IsChecked = true;
        Dispatcher.BeginInvoke(DispatcherPriority.Background, new Action(() =>
        {
            if (SettingsDrawerToggle.IsChecked == true) RemoteDesktopSettingsCard.BringIntoView();
        }));
    }

    private void OpenAbout_Click(object sender, RoutedEventArgs e)
    {
        if (DataContext is not SettingsViewModel settings) return;
        AboutPage.Prepare(settings.VersionLabel);
        ConfigureContent.Visibility = Visibility.Hidden;
        AboutPage.Visibility = Visibility.Visible;
        AboutPage.FocusBack();
    }

    private void About_BackRequested(object? sender, EventArgs e)
    {
        ShowConfigureContent();
        AboutAction.Focus();
    }

    private void ShowConfigureContent()
    {
        AboutPage.Visibility = Visibility.Collapsed;
        ConfigureContent.Visibility = Visibility.Visible;
    }

    private void CloseDrawers()
    {
        foreach (var toggle in DrawerToggles) toggle.IsChecked = false;
    }

    private void Backdrop_Click(object sender, MouseButtonEventArgs e)
    {
        CloseDrawers();
        e.Handled = true;
    }

    private void Window_PreviewKeyDown(object sender, KeyEventArgs e)
    {
        if (e.Key != Key.Escape || !DrawerToggles.Any(toggle => toggle.IsChecked == true)) return;
        // Let an open network dropdown consume Escape before dismissing its panel.
        if (Keyboard.FocusedElement is System.Windows.Controls.ComboBox { IsDropDownOpen: true }) return;
        if (SettingsDrawerToggle.IsChecked == true && AboutPage.IsVisible)
            AboutPage.GoBack();
        else
            CloseDrawers();
        e.Handled = true;
    }

    private void Window_DataContextChanged(object sender, DependencyPropertyChangedEventArgs e)
    {
        if (e.OldValue is SettingsViewModel previous)
        {
            previous.SetMonitoringVisible(false);
            previous.PropertyChanged -= SettingsChanged;
            previous.Appearance.PropertyChanged -= AppearanceChanged;
        }
        if (e.NewValue is SettingsViewModel current)
        {
            current.PropertyChanged += SettingsChanged;
            current.Appearance.PropertyChanged += AppearanceChanged;
            AppearanceViewModel.Apply(Resources, current.Appearance);
            if (current.HasPairingQr) PairDrawerToggle.IsChecked = true;
        }
        UpdateConnectionPulse();
        UpdateMonitoringVisibility();
    }

    private void UpdateMonitoringVisibility()
    {
        if (DataContext is SettingsViewModel settings)
            settings.SetMonitoringVisible(SettingsPanel.IsVisible && WindowState != WindowState.Minimized);
    }

    private void UpdateConnectionPulse()
    {
        var active = DataContext is SettingsViewModel { HasConnectedClients: true };
        var animate = active
            && IsVisible && WindowState != WindowState.Minimized;
        if (animate == connectionPulsing)
        {
            if (!animate) ConnectionHalo.Opacity = active ? 0.18 : 0;
            return;
        }
        connectionPulsing = animate;
        ConnectionHalo.BeginAnimation(OpacityProperty, null);
        if (animate)
            ConnectionHalo.BeginAnimation(OpacityProperty, new DoubleAnimation(0.12, 0.45, TimeSpan.FromMilliseconds(1200))
            { AutoReverse = true, RepeatBehavior = RepeatBehavior.Forever, EasingFunction = new SineEase() });
        else ConnectionHalo.Opacity = active ? 0.18 : 0;
    }

    private void AppearanceChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (e.PropertyName is nameof(AppearanceViewModel.Theme) or nameof(AppearanceViewModel.Accent)
            && sender is AppearanceViewModel appearance)
            AppearanceViewModel.Apply(Resources, appearance);
    }

    private void SettingsChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (e.PropertyName == nameof(SettingsViewModel.CanConfigureFirewall) && sender is SettingsViewModel model)
        {
            if (!model.CanConfigureFirewall && model.FirewallTarget is { } covered) prompted.Remove(covered);
            QueueFirewallPrompt();
        }
        if (e.PropertyName == nameof(SettingsViewModel.HasConnectedClients)) UpdateConnectionPulse();
        // First-time setup generates its QR automatically; keep it discoverable in the new layout.
        if (e.PropertyName == nameof(SettingsViewModel.HasPairingQr) && DataContext is SettingsViewModel { HasPairingQr: true })
            PairDrawerToggle.IsChecked = true;
    }

    private void Minimize_Click(object sender, RoutedEventArgs e) => SystemCommands.MinimizeWindow(this);
    private void Maximize_Click(object sender, RoutedEventArgs e)
    {
        if (WindowState == WindowState.Maximized) SystemCommands.RestoreWindow(this);
        else SystemCommands.MaximizeWindow(this);
    }
    private void Hide_Click(object sender, RoutedEventArgs e) => Close();
    protected override void OnClosing(CancelEventArgs e)
    {
        e.Cancel = true;
        CloseDrawers();
        Hide();
    }
}
