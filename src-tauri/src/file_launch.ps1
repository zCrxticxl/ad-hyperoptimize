$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;
public static class LaunchFileIdentity {
    [StructLayout(LayoutKind.Sequential)]
    struct Info {
        public uint attributes;
        public System.Runtime.InteropServices.ComTypes.FILETIME created, accessed, written;
        public uint volume, sizeHi, sizeLo, links, indexHi, indexLo;
    }
    [DllImport("kernel32", SetLastError=true)]
    static extern bool GetFileInformationByHandle(SafeFileHandle h, out Info i);
    [DllImport("kernel32", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern uint GetFinalPathNameByHandle(SafeFileHandle h, StringBuilder b, uint size, uint flags);
    public static string Check(SafeFileHandle h, string path) {
        Info i;
        var buffer = new StringBuilder(32768);
        uint n = GetFinalPathNameByHandle(h, buffer, (uint)buffer.Capacity, 0);
        if (n == 0 || !GetFileInformationByHandle(h, out i)) throw new Win32Exception();
        if (n >= buffer.Capacity || !String.Equals(buffer.ToString(), @"\\?\" + path, StringComparison.OrdinalIgnoreCase)
            || (i.attributes & (0x10 | 0x400 | 0x4)) != 0 || i.links != 1)
            throw new InvalidOperationException("Select an ordinary local executable without links.");
        return String.Format("{0:X8}-{1:X8}-{2:X8}-{3:X8}{4:X8}", i.volume, i.indexHi, i.indexLo, i.created.dwHighDateTime, i.created.dwLowDateTime);
    }
}
'@
$rights = [Security.AccessControl.FileSystemRights]'Read, ChangePermissions'
$stream = [IO.FileStream]::new($target, [IO.FileMode]::Open, $rights, [IO.FileShare]::Read, 4096, [IO.FileOptions]::None)
try {
    $identity = [LaunchFileIdentity]::Check($stream.SafeFileHandle, $target)
    if ($expected -and $expected -ne $identity) { throw 'The executable was replaced. Its permissions were preserved.' }
    $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User
    $acl = $stream.GetAccessControl()
    if ($acl.GetOwner([Security.Principal.SecurityIdentifier]) -ne $sid) { throw 'Select an executable owned by your Windows account.' }
    $execute = [Security.AccessControl.FileSystemRights]::ExecuteFile
    $rule = [Security.AccessControl.FileSystemAccessRule]::new($sid, $execute, 'Deny')
    $denies = @($acl.GetAccessRules($true,$false,[Security.Principal.SecurityIdentifier]) | Where-Object {
        $_.IdentityReference -eq $sid -and $_.AccessControlType -eq 'Deny'
    })
    if ($mode -eq 'restore') {
        if ($denies.Count -eq 1 -and $denies[0].FileSystemRights -eq $execute) {
            $acl.RemoveAccessRuleSpecific($rule)
            $stream.SetAccessControl($acl)
        } elseif ($denies.Count) { throw 'File permissions changed externally. No permissions were removed.' }
    } else {
        if ($denies.Count) { throw 'An explicit deny rule already exists for this account.' }
        if ($mode -eq 'block') { $acl.AddAccessRule($rule); $stream.SetAccessControl($acl) }
    }
    if ($mode -ne 'inspect') {
        $actual = @($stream.GetAccessControl().GetAccessRules($true,$false,[Security.Principal.SecurityIdentifier]) | Where-Object {
            $_.IdentityReference -eq $sid -and $_.AccessControlType -eq 'Deny' -and $_.FileSystemRights -eq $execute
        })
        if (($actual.Count -eq 1) -ne ($mode -eq 'block')) { throw 'Windows did not confirm the requested permission.' }
    }
    $identity
} finally { $stream.Dispose() }
