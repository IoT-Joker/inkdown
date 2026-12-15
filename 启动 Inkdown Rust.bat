@echo off
setlocal
if not exist "%~dp0rust\dist\Inkdown.exe" (
    call "%~dp0rust\build.cmd"
    if errorlevel 1 (
        echo Could not build Inkdown. See rust\README.md.
        pause
        exit /b 1
    )
)
start "" "%~dp0rust\dist\Inkdown.exe" %*
