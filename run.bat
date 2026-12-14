@echo off
rem Start Chess Position Analyzer without a console window.
setlocal
cd /d "%~dp0"

where pythonw >nul 2>nul
if %errorlevel%==0 (
    start "" pythonw "%~dp0position_analyzer.py" %*
) else (
    start "" python "%~dp0position_analyzer.py" %*
)
