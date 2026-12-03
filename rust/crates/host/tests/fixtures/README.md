# Frozen comparison fixtures

`csharp-v0.19.16-firewall-change.ps1` is the `RuleChangeScript` from
`src/TapMyPC.Windows/Settings/LanFirewall.cs` at C# reference commit
`260c46d0d407b61ea857103f42cc031dd87da878` (Windows 0.19.16, build 56).
The project license applies. Its purpose is to preserve the regression-tested
firewall ownership predicate while keeping Rust tests independent of the C#
source tree. It is test data, not a runtime helper.

Do not regenerate this fixture from the current Rust script. An intentional
firewall-policy change requires reviewing its safety and updating the relevant
behavioral tests and reference expectations.
