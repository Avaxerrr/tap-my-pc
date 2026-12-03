import 'package:flutter/material.dart';
import 'connection_diagnostics_tile.dart';
import '../connection.dart';
import '../pc_stats_cache.dart';
import 'about_page.dart';
import 'app_theme.dart';
import 'widgets.dart';
import 'remote_controls.dart';
import 'pending_banner.dart';
import 'pc_welcome.dart';
import 'stats_panel.dart';

enum PcAvailability {
  connected('Connected', isOnline: true),
  available('Available', isOnline: true),
  offline('Offline / searching'),
  pairingRequired('Pairing required');

  const PcAvailability(this.label, {this.isOnline = false});

  final String label;
  final bool isOnline;
}

class RemoteDashboard extends StatefulWidget {
  final List<PcProfile> profiles;
  final PcProfile? selected;
  final Map<String, dynamic>? status, pending;
  final Map<String, dynamic>? lastKnownStatus;
  final String message, appVersion, discoveryMessage;
  final String? feedback, serverTime, connectionTransport;
  final bool busy, feedbackError;
  final bool usingBluetooth;
  final PcApi? monitoringApi;
  final PcStatsCache? monitoringCache;
  final List<dynamic> outputs, monitors, shortcuts;
  final Map<String, String> deviceErrors;
  final PcAvailability Function(PcProfile) profileStatus;
  final ValueChanged<PcProfile> onSelect;
  final Future<void> Function() onAdd, onForget, onRefresh;
  final Future<bool> Function()? onConnection;
  final Future<void> Function()? onRecover, onWakeSettings, onWake;
  final VoidCallback onHelp;
  final VoidCallback? onRemoteDesktop;
  final SendCommand send;
  final PowerCommand power;
  final Future<void> Function(bool) onBluetooth;
  final ValueChanged<double> onVolumePreview;
  final void Function(String, double) onBrightnessPreview;
  const RemoteDashboard({
    super.key,
    required this.profiles,
    required this.selected,
    required this.status,
    this.lastKnownStatus,
    required this.message,
    required this.appVersion,
    required this.discoveryMessage,
    required this.busy,
    required this.outputs,
    required this.monitors,
    required this.shortcuts,
    required this.profileStatus,
    required this.onSelect,
    required this.onAdd,
    required this.onForget,
    this.onRecover,
    this.usingBluetooth = false,
    this.monitoringApi,
    this.monitoringCache,
    this.connectionTransport,
    this.onConnection,
    this.onWakeSettings,
    this.onWake,
    this.onRemoteDesktop,
    required this.onRefresh,
    required this.onHelp,
    required this.send,
    required this.power,
    required this.onBluetooth,
    required this.onVolumePreview,
    required this.onBrightnessPreview,
    this.deviceErrors = const {},
    this.feedback,
    this.feedbackError = false,
    this.pending,
    this.serverTime,
  });
  @override
  State<RemoteDashboard> createState() => _RemoteDashboardState();
}

class _RemoteDashboardState extends State<RemoteDashboard> {
  int tab = 0;
  Future<void> choosePc() => showAppSheet(
    context,
    title: 'Your PCs',
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const Text(
          'Commands always go to the selected PC.',
          style: TextStyle(color: AppColors.secondary),
        ),
        const SizedBox(height: 12),
        for (final profile in widget.profiles)
          ListTile(
            contentPadding: EdgeInsets.zero,
            leading: const Icon(Icons.desktop_windows_outlined),
            title: Text(profile.name),
            subtitle: _PcStatusLabel(widget.profileStatus(profile)),
            trailing: profile.pin == widget.selected?.pin
                ? Icon(
                    Icons.check,
                    color: Theme.of(context).colorScheme.primary,
                  )
                : null,
            onTap: widget.busy
                ? null
                : () {
                    Navigator.pop(context);
                    widget.onSelect(profile);
                  },
          ),
        const Divider(),
        FilledButton.icon(
          onPressed: widget.busy
              ? null
              : () {
                  Navigator.pop(context);
                  widget.onAdd();
                },
          icon: const Icon(Icons.add, size: 18),
          label: const Text('Add another PC'),
        ),
      ],
    ),
  );
  Future<void> settings() async {
    final appearance = AppearanceScope.of(context);
    await showAppSheet(
      context,
      title: 'Settings',
      child: ListenableBuilder(
        listenable: appearance,
        builder: (context, _) => Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text('APPEARANCE', style: Theme.of(context).textTheme.bodySmall),
            const SizedBox(height: 10),
            const Text(
              'Accent color',
              style: TextStyle(fontWeight: FontWeight.w600),
            ),
            const SizedBox(height: 12),
            Wrap(
              spacing: 8,
              runSpacing: 8,
              children: [
                for (final palette in AccentPalette.choices)
                  Semantics(
                    selected: palette.name == appearance.palette.name,
                    child: Tooltip(
                      message: palette.name,
                      child: OutlinedButton(
                        onPressed: () => appearance.setAccent(palette),
                        style: OutlinedButton.styleFrom(
                          backgroundColor:
                              palette.name == appearance.palette.name
                              ? palette.soft
                              : AppColors.elevated,
                          side: BorderSide(
                            color: palette.name == appearance.palette.name
                                ? palette.fill
                                : AppColors.border,
                          ),
                        ),
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Container(
                              width: 12,
                              height: 12,
                              decoration: BoxDecoration(
                                color: palette.fill,
                                shape: BoxShape.circle,
                              ),
                            ),
                            const SizedBox(width: 8),
                            Text(palette.name),
                          ],
                        ),
                      ),
                    ),
                  ),
              ],
            ),
            const SizedBox(height: 10),
            const Text(
              'Match the desktop palette. This phone’s appearance is saved independently.',
              style: TextStyle(color: AppColors.secondary, fontSize: 12),
            ),
            if (appearance.error.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(top: 12),
                child: Text(
                  appearance.error,
                  style: const TextStyle(color: AppColors.error),
                ),
              ),
            const Divider(),
            Text('CONNECTIONS', style: Theme.of(context).textTheme.bodySmall),
            if (widget.selected != null && widget.onConnection != null)
              StatefulBuilder(
                builder: (context, refreshTile) => ListTile(
                  contentPadding: EdgeInsets.zero,
                  leading: const Icon(Icons.settings_input_antenna),
                  title: const Text('Connection'),
                  subtitle: Text(
                    connectionModeLabel(widget.selected!.connectionMode),
                  ),
                  onTap: widget.busy
                      ? null
                      : () async {
                          final choseMode = await widget.onConnection!();
                          if (!context.mounted) return;
                          if (choseMode &&
                              ModalRoute.of(context)?.isCurrent == true) {
                            Navigator.pop(context);
                          } else {
                            refreshTile(() {});
                          }
                        },
                ),
              ),
            if (widget.selected != null && widget.onWakeSettings != null)
              ListTile(
                contentPadding: EdgeInsets.zero,
                leading: const Icon(Icons.power_settings_new),
                title: const Text('Wake PC'),
                subtitle: Text(widget.selected!.name),
                onTap: widget.busy ? null : widget.onWakeSettings,
              ),
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.add),
              title: const Text('Add a PC'),
              onTap: widget.busy
                  ? null
                  : () {
                      Navigator.pop(context);
                      widget.onAdd();
                    },
            ),
            if (widget.selected != null) ...[
              ListTile(
                contentPadding: EdgeInsets.zero,
                leading: const Icon(Icons.refresh),
                title: const Text('Refresh devices'),
                onTap: widget.busy
                    ? null
                    : () {
                        Navigator.pop(context);
                        widget.onRefresh();
                      },
              ),
              ListTile(
                contentPadding: EdgeInsets.zero,
                leading: const Icon(Icons.link_off, color: AppColors.error),
                title: const Text(
                  'Forget selected PC',
                  style: TextStyle(color: AppColors.error),
                ),
                onTap: widget.busy
                    ? null
                    : () {
                        Navigator.pop(context);
                        widget.onForget();
                      },
              ),
            ],
            if (widget.selected != null && widget.onRecover != null)
              ListTile(
                contentPadding: EdgeInsets.zero,
                leading: const Icon(Icons.qr_code_scanner),
                title: const Text('Re-pair selected PC'),
                onTap: widget.busy
                    ? null
                    : () {
                        Navigator.pop(context);
                        widget.onRecover!();
                      },
              ),
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.help_outline),
              title: const Text('Connection help'),
              onTap: () {
                Navigator.pop(context);
                widget.onHelp();
              },
            ),
            Text(
              widget.discoveryMessage,
              style: Theme.of(context).textTheme.bodySmall,
            ),
            if (widget.selected != null)
              Padding(
                padding: const EdgeInsets.only(top: 10),
                child: SelectableText(
                  widget.selected!.address,
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ),
            const ConnectionDiagnosticsTile(),
            const Divider(),
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.info_outline),
              title: const Text('About TapMyPC'),
              trailing: const Icon(Icons.chevron_right),
              onTap: () => showAboutPage(
                context,
                appVersion: widget.appVersion,
                hostVersion: widget.status?['serverVersion']?.toString(),
              ),
            ),
          ],
        ),
      ),
    );
  }

  Future<void> activity() => showAppSheet(
    context,
    title: 'Recent activity',
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if ((widget.status?['activity'] as List? ?? []).isEmpty)
          const Padding(
            padding: EdgeInsets.symmetric(vertical: 20),
            child: Text(
              'Commands and their results will appear here.',
              style: TextStyle(color: AppColors.secondary),
            ),
          ),
        for (final item in widget.status?['activity'] ?? [])
          Padding(
            padding: const EdgeInsets.only(bottom: 16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  item['message'] ?? '',
                  style: TextStyle(
                    color: item['phase'] == 'Failed'
                        ? AppColors.error
                        : AppColors.text,
                  ),
                ),
                const SizedBox(height: 4),
                Text(
                  item['phase'] ?? '',
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ],
            ),
          ),
      ],
    ),
  );
  @override
  Widget build(BuildContext context) {
    final connected = widget.status != null;
    final (connectionLabel, connectionIcon) = connected
        ? ('Connected', Icons.link)
        : widget.busy
        ? ('Working', Icons.hourglass_empty)
        : ('Offline', Icons.link_off);
    final largeText = MediaQuery.textScalerOf(context).scale(14) / 14 > 1.4;
    return Scaffold(
      appBar: AppBar(
        toolbarHeight: widget.profiles.isEmpty
            ? (largeText ? 80 : 64)
            : (largeText ? 96 : 72),
        title: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            const Text(
              'TapMyPC',
              style: TextStyle(
                fontSize: 18,
                fontWeight: FontWeight.w600,
                letterSpacing: -0.4,
              ),
            ),
            if (widget.profiles.isNotEmpty)
              Text(
                widget.appVersion.isEmpty
                    ? 'Reading version…'
                    : widget.appVersion,
                key: const Key('app-version'),
                style: const TextStyle(
                  fontSize: 10.5,
                  color: AppColors.secondary,
                ),
              ),
          ],
        ),
        actions: [
          if (widget.selected != null)
            IconButton(
              onPressed: activity,
              tooltip: 'Recent activity',
              icon: const Icon(Icons.history_outlined, size: 21),
            ),
          IconButton(
            onPressed: widget.onHelp,
            tooltip: 'How connections work',
            icon: const Icon(Icons.help_outline, size: 21),
          ),
          IconButton(
            onPressed: settings,
            tooltip: 'Settings',
            icon: const Icon(Icons.settings_outlined, size: 21),
          ),
          const SizedBox(width: 6),
        ],
      ),
      body: SafeArea(
        bottom: false,
        child: Align(
          alignment: Alignment.topCenter,
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 760),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (widget.selected != null)
                  Padding(
                    padding: const EdgeInsets.fromLTRB(16, 4, 16, 0),
                    child: Card(
                      clipBehavior: Clip.antiAlias,
                      child: InkWell(
                        onTap: widget.busy ? null : choosePc,
                        child: Padding(
                          padding: const EdgeInsets.all(16),
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Row(
                                children: [
                                  Text(
                                    'YOUR PC',
                                    style: Theme.of(
                                      context,
                                    ).textTheme.bodySmall,
                                  ),
                                  const Spacer(),
                                  StatusBadge(
                                    text: connectionLabel,
                                    statusIcon: connectionIcon,
                                    localAdapterKind: switch (widget
                                        .status?['networkConnection']) {
                                      {'localAdapterKind': final String kind} =>
                                        kind,
                                      _ => null,
                                    },
                                    transport: connected
                                        ? widget.connectionTransport
                                        : null,
                                  ),
                                ],
                              ),
                              const SizedBox(height: 12),
                              Row(
                                children: [
                                  const Icon(
                                    Icons.desktop_windows_outlined,
                                    size: 20,
                                  ),
                                  const SizedBox(width: 10),
                                  Expanded(
                                    child: Text(
                                      widget.selected!.name,
                                      maxLines: 2,
                                      overflow: TextOverflow.ellipsis,
                                      style: Theme.of(
                                        context,
                                      ).textTheme.titleLarge,
                                    ),
                                  ),
                                  const Icon(
                                    Icons.keyboard_arrow_down,
                                    size: 20,
                                    color: AppColors.secondary,
                                  ),
                                ],
                              ),
                              if (widget.message.isNotEmpty) ...[
                                const SizedBox(height: 7),
                                Text(
                                  widget.message,
                                  key: const Key('connection-status'),
                                  style: Theme.of(context).textTheme.bodySmall,
                                ),
                              ],
                            ],
                          ),
                        ),
                      ),
                    ),
                  ),
                if (widget.status == null && widget.lastKnownStatus != null)
                  const Padding(
                    padding: EdgeInsets.fromLTRB(32, 0, 32, 14),
                    child: Text('Last known readings · checking this PC…'),
                  ),
                if (widget.busy || widget.feedback != null)
                  Padding(
                    padding: const EdgeInsets.fromLTRB(32, 0, 32, 14),
                    child: Semantics(
                      liveRegion: true,
                      child: Row(
                        key: const Key('command-feedback'),
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          if (widget.busy)
                            const Padding(
                              padding: EdgeInsets.only(top: 2),
                              child: SizedBox(
                                width: 14,
                                height: 14,
                                child: CircularProgressIndicator(
                                  strokeWidth: 2,
                                ),
                              ),
                            )
                          else
                            Icon(
                              widget.feedbackError
                                  ? Icons.error_outline
                                  : Icons.check_circle_outline,
                              size: 16,
                              color: widget.feedbackError
                                  ? AppColors.error
                                  : Theme.of(
                                      context,
                                    ).colorScheme.onPrimaryContainer,
                            ),
                          const SizedBox(width: 9),
                          Expanded(
                            child: Text(
                              widget.busy
                                  ? 'Sending to ${widget.selected?.name ?? 'PC'}…'
                                  : widget.feedback!,
                              style: TextStyle(
                                fontSize: 12,
                                color: widget.feedbackError
                                    ? AppColors.error
                                    : AppColors.secondary,
                              ),
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                Expanded(
                  child: RefreshIndicator(
                    onRefresh: widget.onRefresh,
                    child: ListView(
                      key: PageStorageKey('controls-$tab'),
                      physics: const AlwaysScrollableScrollPhysics(),
                      padding: const EdgeInsets.fromLTRB(16, 0, 16, 24),
                      children: [
                        if (widget.profiles.isEmpty) ...[
                          const SizedBox(height: 20),
                          PcWelcome(
                            onAdd: widget.busy ? null : widget.onAdd,
                            message: widget.message,
                          ),
                        ] else if (widget.selected != null) ...[
                          if (tab < 3)
                            Padding(
                              padding: const EdgeInsets.fromLTRB(4, 0, 4, 12),
                              child: Text(
                                [
                                  'EVERYDAY CONTROLS',
                                  'DISPLAYS & CONNECTIONS',
                                  'POWER & TIMERS',
                                ][tab],
                                style: Theme.of(context).textTheme.bodySmall
                                    ?.copyWith(
                                      fontSize: 10.5,
                                      letterSpacing: 1,
                                    ),
                              ),
                            ),
                          AnimatedSwitcher(
                            duration: MediaQuery.disableAnimationsOf(context)
                                ? Duration.zero
                                : const Duration(milliseconds: 180),
                            layoutBuilder: (current, previous) => Stack(
                              alignment: Alignment.topCenter,
                              children: [
                                for (final child in previous)
                                  ExcludeSemantics(
                                    child: IgnorePointer(child: child),
                                  ),
                                ?current,
                              ],
                            ),
                            child: KeyedSubtree(
                              key: ValueKey(tab),
                              child: switch (tab) {
                                0 => RemoteControls(
                                  status:
                                      widget.status ?? widget.lastKnownStatus,
                                  outputsError:
                                      widget.deviceErrors['/audio/outputs'],
                                  shortcutsError:
                                      widget.deviceErrors['/shortcuts'],
                                  outputs: widget.outputs,
                                  shortcuts: widget.shortcuts,
                                  busy: widget.busy || widget.status == null,
                                  send: widget.send,
                                  onVolumePreview: widget.onVolumePreview,
                                ),
                                1 => DeviceControls(
                                  usingBluetooth: widget.usingBluetooth,
                                  status:
                                      widget.status ?? widget.lastKnownStatus,
                                  monitorsError:
                                      widget.deviceErrors['/monitors'],
                                  monitors: widget.monitors,
                                  busy: widget.busy || widget.status == null,
                                  send: widget.send,
                                  onBluetooth: widget.onBluetooth,
                                  onBrightnessPreview:
                                      widget.onBrightnessPreview,
                                ),
                                2 => PowerControls(
                                  status: widget.status,
                                  busy: widget.busy,
                                  power: widget.power,
                                  wakeConfigured: widget.selected!.canWake,
                                  onWake: widget.onWake,
                                  onRemoteDesktop: widget.onRemoteDesktop,
                                ),
                                _ => StatsPanel(
                                  key: ValueKey(widget.selected?.pin),
                                  api: widget.monitoringApi,
                                  cache: widget.monitoringCache,
                                ),
                              },
                            ),
                          ),
                        ],
                      ],
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
      bottomNavigationBar: widget.profiles.isEmpty
          ? null
          : Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                if (widget.pending != null)
                  PendingActionBanner(
                    pending: widget.pending!,
                    serverTime: widget.serverTime,
                    pcName: widget.selected?.name ?? 'PC',
                    connected: connected,
                    onCancel: !widget.busy && connected
                        ? () => widget.send(
                            '/power/${widget.pending!['id']}',
                            'DELETE',
                            null,
                          )
                        : null,
                  ),
                NavigationBar(
                  selectedIndex: tab,
                  onDestinationSelected: (value) => setState(() => tab = value),
                  destinations: const [
                    NavigationDestination(
                      icon: Icon(Icons.tune_outlined),
                      selectedIcon: Icon(Icons.tune),
                      label: 'Remote',
                    ),
                    NavigationDestination(
                      icon: Icon(Icons.devices_outlined),
                      selectedIcon: Icon(Icons.devices),
                      label: 'Devices',
                    ),
                    NavigationDestination(
                      icon: Icon(Icons.power_settings_new),
                      label: 'Power',
                    ),
                    NavigationDestination(
                      icon: Icon(Icons.monitor_heart_outlined),
                      selectedIcon: Icon(Icons.monitor_heart),
                      label: 'Stats',
                    ),
                  ],
                ),
              ],
            ),
    );
  }
}

class _PcStatusLabel extends StatelessWidget {
  const _PcStatusLabel(this.availability);

  final PcAvailability availability;

  @override
  Widget build(BuildContext context) => Row(
    children: [
      Icon(
        Icons.circle,
        size: 7,
        color: availability.isOnline ? AppColors.online : AppColors.offline,
        applyTextScaling: false,
      ),
      const SizedBox(width: 6),
      Flexible(child: Text(availability.label)),
    ],
  );
}
