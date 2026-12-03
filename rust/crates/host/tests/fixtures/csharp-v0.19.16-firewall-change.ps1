$policy = New-Object -ComObject HNetCfg.FwPolicy2
            function Test-OwnedRule($rule, $p) {
                $interfaces = @($rule.Interfaces)
                return $rule.Name -ceq $p.Name -and $rule.Grouping -ceq 'TapMyPC managed firewall v1' -and
                    $rule.Description -ceq ('TapMyPC-owned-v1:' + $p.Name) -and
                    $rule.ApplicationName -eq $p.Program -and $rule.Direction -eq 1 -and $rule.Action -eq 1 -and
                    $rule.Protocol -eq 6 -and $rule.Profiles -eq $p.Profile -and !$rule.EdgeTraversal -and
                    $rule.LocalPorts -eq [string]$p.Port -and
                    $rule.LocalAddresses -in @($p.Address, ($p.Address + '/255.255.255.255')) -and
                    $rule.RemoteAddresses -eq 'LocalSubnet' -and [string]$rule.RemotePorts -in @('', '*') -and
                    [string]$rule.ServiceName -eq '' -and $rule.InterfaceTypes -eq 'All' -and
                    $interfaces.Count -eq 1 -and $interfaces[0] -ceq $p.Adapter
            }
            foreach ($p in @($request.Obsolete)) {
                $matching = @($policy.Rules | Where-Object { $_.Name -eq $p.Name })
                if ($matching.Count -eq 0) { continue }
                # COM removal is by name, so decline removal if even one same-name rule is unrelated.
                foreach ($r in $matching) {
                    if (!(Test-OwnedRule $r $p)) { throw 'Rule ownership changed; no removal by this name is allowed.' }
                }
                foreach ($r in $matching) { $policy.Rules.Remove($p.Name) }
            }
            $p = $request.Target
            if ($null -ne $p) {
                if (@($policy.Rules | Where-Object { $_.Name -eq $p.Name }).Count -gt 0) {
                    throw 'Rule name already exists. Refresh firewall status.'
                }
                $rule = New-Object -ComObject HNetCfg.FWRule
                $rule.Name = $p.Name
                $rule.Grouping = 'TapMyPC managed firewall v1'
                $rule.Description = 'TapMyPC-owned-v1:' + $p.Name
                $rule.ApplicationName = $p.Program
                $rule.Direction = 1
                $rule.Action = 1
                $rule.Protocol = 6
                $rule.LocalPorts = [string]$p.Port
                $rule.LocalAddresses = $p.Address
                $rule.RemoteAddresses = 'LocalSubnet'
                $rule.Interfaces = [object[]]@([string]$p.Adapter)
                $rule.Profiles = [int]$p.Profile
                $rule.EdgeTraversal = $false
                $rule.Enabled = $true
                $policy.Rules.Add($rule)
            }
            exit 0
            } catch { exit 1 }
