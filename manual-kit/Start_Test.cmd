@echo off
setlocal EnableExtensions DisableDelayedExpansion
set "PIANINO_TEST_ROOT=%~dp0"
set "PIANINO_TEST_APP=%PIANINO_TEST_ROOT%App"
set "PIANINO_TEST_PROFILE=%PIANINO_TEST_ROOT%Profile"

if not exist "%PIANINO_TEST_APP%\" goto missing_app
if not exist "%PIANINO_TEST_PROFILE%\" goto missing_folders
if not exist "%PIANINO_TEST_ROOT%Imported\" goto missing_folders
if not exist "%PIANINO_TEST_ROOT%Evidence\" goto missing_folders
if not exist "%PIANINO_TEST_APP%\Pianino_Studio.exe" goto missing_app
if exist "%PIANINO_TEST_APP%\Pianino_Studio.exe\" goto missing_app
if not exist "%PIANINO_TEST_APP%\pianino-profile.exe" goto missing_app
if exist "%PIANINO_TEST_APP%\pianino-profile.exe\" goto missing_app

set "LOCALAPPDATA=%PIANINO_TEST_PROFILE%"
set "APPDATA=%PIANINO_TEST_PROFILE%"
cd /d "%PIANINO_TEST_APP%"
if errorlevel 1 goto inaccessible_app
"%PIANINO_TEST_APP%\Pianino_Studio.exe"
set "PIANINO_TEST_EXIT=%ERRORLEVEL%"
endlocal & exit /b %PIANINO_TEST_EXIT%

:missing_app
echo ERROR: App must contain the complete verified Portable candidate.
echo Expected files include Pianino_Studio.exe and pianino-profile.exe.
echo Keep Start_Test.cmd beside App, not inside App.
goto refuse

:missing_folders
echo ERROR: Profile, Imported and Evidence folders must exist beside App.
echo Create these empty folders as described in Pianino_Manual_Test_C3_RU.md.
goto refuse

:inaccessible_app
echo ERROR: The App directory cannot be opened.

:refuse
echo Nothing was downloaded or changed by this launcher.
pause
endlocal & exit /b 2
