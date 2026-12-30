@echo off
rem clew-shim
setlocal
set "NoDefaultCurrentDirectoryInExePath=1"
py -3 -P -X utf8 "%~dp0run.py" %* && ((goto) 2>nul & cmd /c exit 0) || ((goto) 2>nul & cmd /c exit 1)
rem user custom note
