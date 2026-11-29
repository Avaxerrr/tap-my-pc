using System.Collections;
using System.Net;
using System.Net.NetworkInformation;
using System.Runtime.InteropServices;
using TapMyPC.Core.Networking;

namespace TapMyPC.Windows.Settings;

public static class NetworkTrust
{
    private static readonly object profileGate = new();

    public static (string Profile, string? Key) Describe(IPAddress address)
    {
        // COM can return the same wrapper to simultaneous requests; serialize its release.
        lock (profileGate) return ReadProfile(address);
    }

    private static (string Profile, string? Key) ReadProfile(IPAddress address)
    {
        if (IPAddress.IsLoopback(address)) return ("Loopback", null);
        var adapter = NetworkInterface.GetAllNetworkInterfaces().FirstOrDefault(n =>
            n.GetIPProperties().UnicastAddresses.Any(a => a.Address.Equals(address)));
        if (adapter is null || adapter.OperationalStatus != OperationalStatus.Up) return ("Unknown", null);
        if (TailscaleNetwork.IsAdapter(address.ToString(), adapter.Name, adapter.Description)) return ("Tailscale", null);
        if (!Guid.TryParse(adapter.Id, out var adapterId)) return ("Unknown", null);
        object? manager = null, networks = null;
        try
        {
            var type = Type.GetTypeFromCLSID(new Guid("DCB00C01-570F-4A9B-8D69-199FDBA5723B"), true)!;
            manager = Activator.CreateInstance(type)!;
            networks = ((dynamic)manager).GetNetworks(1); // connected networks
            foreach (var network in (IEnumerable)networks)
            {
                object? connections = null;
                try
                {
                    var category = (int)((dynamic)network).GetCategory();
                    connections = ((dynamic)network).GetNetworkConnections();
                    foreach (var connection in (IEnumerable)connections)
                    {
                        try
                        {
                            Marshal.ThrowExceptionForHR(((INetworkConnection)connection).GetAdapterId(out var currentAdapter));
                            if (currentAdapter == adapterId)
                            {
                                if (category == 1) return ("Private", null);
                                if (category == 2) return ("Domain", null);
                                if (category == 0 && ((INetwork)network).GetNetworkId(out var id) == 0 && id != Guid.Empty)
                                    return ("Public", $"{adapterId:D}/{id:D}");
                                return ("Unknown", null);
                            }
                        }
                        finally { Release(connection); }
                    }
                }
                finally { Release(connections); Release(network); }
            }
            return ("Unknown", null);
        }
        catch (Exception ex) when (ex is COMException or ArgumentException or InvalidCastException or Microsoft.CSharp.RuntimeBinder.RuntimeBinderException)
        { return ("Unknown", null); }
        finally { Release(networks); Release(manager); }
    }
    [ComImport, Guid("DCB00002-570F-4A9B-8D69-199FDBA5723B"), InterfaceType(ComInterfaceType.InterfaceIsDual)]
    private interface INetwork
    {
        [PreserveSig] int GetName();
        [PreserveSig] int SetName();
        [PreserveSig] int GetDescription();
        [PreserveSig] int SetDescription();
        [PreserveSig] int GetNetworkId(out Guid id);
    }

    // GetAdapterId returns a GUID, which the Automation binder cannot marshal.
    // Use the typed dual-interface vtable from the Windows SDK instead.
    [ComImport, Guid("DCB00005-570F-4A9B-8D69-199FDBA5723B"), InterfaceType(ComInterfaceType.InterfaceIsDual)]
    private interface INetworkConnection
    {
        [PreserveSig] int GetNetwork();
        [PreserveSig] int GetIsConnectedToInternet();
        [PreserveSig] int GetIsConnected();
        [PreserveSig] int GetConnectivity();
        [PreserveSig] int GetConnectionId();
        [PreserveSig] int GetAdapterId(out Guid adapterId);
    }
    private static void Release(object? value) { if (value is not null && Marshal.IsComObject(value)) Marshal.ReleaseComObject(value); }
}
