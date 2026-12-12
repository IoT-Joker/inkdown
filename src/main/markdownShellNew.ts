import { execFile } from 'node:child_process'
import { join } from 'node:path'
import { promisify } from 'node:util'

import type { MarkdownShellNewStatus } from '../shared/shellIntegration'
type ShellNewAction = 'status' | 'enable' | 'disable'

const execFileAsync = promisify(execFile)

// Use the same NullFile value and ownership marker as the NSIS installer.
const shellNewScript = String.raw`
$ErrorActionPreference = 'Stop'
$extensionName = '.md'
$classesPath = 'Software\Classes'
$relativePath = "$extensionName\ShellNew"
$ownerName = 'InkdownCreated'
$creationValues = @('NullFile', 'FileName', 'Data', 'Command')
$registry = [Microsoft.Win32.Registry]
$extension = $registry::ClassesRoot.OpenSubKey($extensionName)

function HasCreationMethod([Microsoft.Win32.RegistryKey] $key) {
  if (!$key) { return $false }
  try {
    foreach ($name in $key.GetValueNames()) {
      if ($creationValues -contains $name) { return $true }
    }
    return $false
  } finally { $key.Close() }
}

function GetStatus {
  $current = $registry::CurrentUser.OpenSubKey("$classesPath\$relativePath")
  if ($current) {
    try {
      $nullFile = $current.GetValue('NullFile')
      if ($current.GetValue($ownerName) -eq 1 -and
          $nullFile -is [string] -and $nullFile -ceq '') { return 'enabled' }
    } finally { $current.Close() }
  }
  if (!$extension) { return 'unassociated' }
  if (HasCreationMethod ($extension.OpenSubKey('ShellNew'))) { return 'external' }

  foreach ($subKey in $extension.GetSubKeyNames()) {
    if (HasCreationMethod ($extension.OpenSubKey("$subKey\ShellNew"))) { return 'external' }
  }

  $progId = $extension.GetValue('')
  if (!$progId) { return 'unassociated' }
  $class = $registry::ClassesRoot.OpenSubKey($progId)
  if (!$class) { return 'unassociated' }
  $class.Close()
  return 'disabled'
}

$status = GetStatus
if (($action -eq 'enable' -and $status -eq 'disabled') -or
    ($action -eq 'disable' -and $status -eq 'enabled')) {
  $classes = $registry::CurrentUser.OpenSubKey($classesPath, $true)
  try {
    $key = if ($action -eq 'enable') { $classes.CreateSubKey($relativePath) } else {
      $classes.OpenSubKey($relativePath, $true)
    }
    try {
      if ($action -eq 'enable') {
        $key.SetValue($ownerName, 1, [Microsoft.Win32.RegistryValueKind]::DWord)
        $key.SetValue('NullFile', '', [Microsoft.Win32.RegistryValueKind]::String)
      } else {
        $key.DeleteValue('NullFile', $false)
        $key.DeleteValue($ownerName, $false)
      }
    } finally { $key.Close() }

    if ($action -eq 'disable') {
      # DeleteSubKey removes only an empty registration. Preserve other values.
      $check = $classes.OpenSubKey($relativePath)
      $isEmpty = $check.ValueCount -eq 0 -and $check.SubKeyCount -eq 0
      $check.Close()
      if ($isEmpty) { $classes.DeleteSubKey($relativePath, $false) }
    }
  } finally { $classes.Close() }

  Add-Type -Namespace Inkdown -Name Explorer -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("shell32.dll")]
public static extern void SHChangeNotify(int eventId, int flags, System.IntPtr item1, System.IntPtr item2);
'@
  [Inkdown.Explorer]::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero)
  $status = GetStatus
}
[Console]::WriteLine($status)
`

async function queryMarkdownShellNew(action: ShellNewAction): Promise<MarkdownShellNewStatus> {
  const powershell = join(process.env.SystemRoot || 'C:\\Windows', 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe')
  const script = "$action = '" + action + "'\n" + shellNewScript
  const encoded = Buffer.from(script, 'utf16le').toString('base64')
  const { stdout } = await execFileAsync(powershell, ['-NoProfile', '-NonInteractive', '-EncodedCommand', encoded], {
    windowsHide: true,
    timeout: 15000
  })
  const status = stdout.trim()
  if (status === 'enabled' || status === 'disabled' || status === 'external' || status === 'unassociated') return status
  throw new Error('Invalid Explorer Markdown menu status')
}

let pending: Promise<unknown> = Promise.resolve()

export function manageMarkdownShellNew(enable?: boolean): Promise<MarkdownShellNewStatus> {
  if (process.platform !== 'win32') return Promise.resolve('unsupported')
  const action = enable === true ? 'enable' : enable === false ? 'disable' : 'status'
  const request = pending.then(() => queryMarkdownShellNew(action))
  pending = request.catch(() => {})
  return request
}
