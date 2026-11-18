Option Explicit
Dim shell, files, folder, command, code, action
Set shell = CreateObject("WScript.Shell")
Set files = CreateObject("Scripting.FileSystemObject")
folder = files.GetParentFolderName(WScript.ScriptFullName)
action = "start"
If WScript.Arguments.Count > 0 Then action = WScript.Arguments(0)
If action <> "start" And action <> "stop" Then WScript.Quit 2
command = Chr(34) & folder & "\runtime\node.exe" & Chr(34) & " " & Chr(34) & folder & "\launcher.cjs" & Chr(34) & " " & action
code = shell.Run(command, 0, True)
If code <> 0 Then MsgBox "LabOS could not " & action & ". See last-launch-error.txt in the installation folder, or the Logs shortcut.", vbExclamation, "LabOS Art Test"
WScript.Quit code
