@echo off
rem clew V8-05 pure native Windows slot installer (ASCII only).
rem Verifies release/local bundle SHA-256, installs slot via bundled clew.exe, then runs clew init.
setlocal EnableExtensions DisableDelayedExpansion
set "NoDefaultCurrentDirectoryInExePath=1"

set "HAD_ARGS=0"
set "FIRST_CHK=%~1"
if defined FIRST_CHK set "HAD_ARGS=1"
set "FIRST_CHK="

set "CLEW_HOME=%USERPROFILE%"
if not defined CLEW_HOME set "CLEW_HOME=%HOME%"
if not defined CLEW_HOME (
  echo [clew] ERROR: USERPROFILE or HOME is not set. 1>&2
  set "RC=1"
  goto finish_no_stage
)

set "CLEW_BIN=%CLEW_HOME%\.clew\bin"

rem Recover mid-Step-4 interrupted binary swaps (.new left without target .exe).
if exist "%CLEW_BIN%\*" (
  for %%B in (clew-hook.exe clew-sh.exe clew.exe clew-ui.exe) do (
    if not exist "%CLEW_BIN%\%%B" if exist "%CLEW_BIN%\%%B.new" (
      move /y "%CLEW_BIN%\%%B.new" "%CLEW_BIN%\%%B" >nul 2>nul
      if exist "%CLEW_BIN%\%%B" (
        echo [clew] Recovered interrupted binary swap: %%B
      )
    )
  )
)

rem Warn about shadowing legacy GUI file or pipx/uv installations (never auto-delete, C3 M-01/02).
if exist "%CLEW_HOME%\Desktop\clew.exe" (
  echo [clew] WARNING: Legacy GUI file found at "%CLEW_HOME%\Desktop\clew.exe". Please delete or rename it manually ^(auto-delete disabled^).
)
if exist "%CLEW_HOME%\OneDrive\Desktop\clew.exe" (
  echo [clew] WARNING: Legacy GUI file found at "%CLEW_HOME%\OneDrive\Desktop\clew.exe". Please delete or rename it manually ^(auto-delete disabled^).
)
set "PIPX_VENV=%CLEW_HOME%\.local\pipx\venvs\clew"
if defined PIPX_HOME set "PIPX_VENV=%PIPX_HOME%\venvs\clew"
if exist "%PIPX_VENV%" (
  echo [clew] WARNING: Legacy pipx installation found at "%PIPX_VENV%". Run "pipx uninstall clew" manually ^(auto-delete disabled^).
)
if exist "%CLEW_HOME%\pipx\venvs\clew" (
  echo [clew] WARNING: Legacy pipx installation found at "%CLEW_HOME%\pipx\venvs\clew". Run "pipx uninstall clew" manually ^(auto-delete disabled^).
)
if defined APPDATA if exist "%APPDATA%\uv\tools\clew" (
  echo [clew] WARNING: Legacy uv installation found at "%APPDATA%\uv\tools\clew". Run "uv tool uninstall clew" manually ^(auto-delete disabled^).
)
if exist "%CLEW_HOME%\.local\share\uv\tools\clew" (
  echo [clew] WARNING: Legacy uv installation found at "%CLEW_HOME%\.local\share\uv\tools\clew". Run "uv tool uninstall clew" manually ^(auto-delete disabled^).
)

set "BUNDLE_PATH="
set "EXPECTED_SHA="
set "RELEASE_BASE_URL=https://github.com/DotoriLab/clew/releases"
set "RELEASE_TAG="
set "RECOVER_ONLY=0"
set "NO_PAUSE=0"
set "ASSUME_YES=0"
set "INIT_COUNT=0"

:parse_args
set "CUR_ARG=%~1"
if not defined CUR_ARG goto args_done
if /i "%CUR_ARG%"=="-h" goto show_help
if /i "%CUR_ARG%"=="--help" goto show_help
if /i "%CUR_ARG%"=="--recover-only" (
  set "RECOVER_ONLY=1"
  shift
  goto parse_args
)
if /i "%CUR_ARG%"=="--no-pause" (
  set "NO_PAUSE=1"
  shift
  goto parse_args
)
if /i "%CUR_ARG%"=="--yes" (
  set "ASSUME_YES=1"
  set /a "INIT_COUNT+=1"
  call :store_init_arg "--yes"
  shift
  goto parse_args
)
if /i "%CUR_ARG%"=="--bundle" (
  set "NEXT_ARG=%~2"
  if not defined NEXT_ARG (
    echo [clew] ERROR: --bundle requires a path argument. 1>&2
    set "RC=2"
    goto finish_no_stage
  )
  set "BUNDLE_PATH=%~2"
  shift
  shift
  goto parse_args
)
if /i "%CUR_ARG%"=="--sha256" (
  set "NEXT_ARG=%~2"
  if not defined NEXT_ARG (
    echo [clew] ERROR: --sha256 requires a 64-hex digest argument. 1>&2
    set "RC=2"
    goto finish_no_stage
  )
  set "EXPECTED_SHA=%~2"
  shift
  shift
  goto parse_args
)
if /i "%CUR_ARG%"=="--url" (
  set "NEXT_ARG=%~2"
  if not defined NEXT_ARG (
    echo [clew] ERROR: --url requires a base URL argument. 1>&2
    set "RC=2"
    goto finish_no_stage
  )
  set "RELEASE_BASE_URL=%~2"
  shift
  shift
  goto parse_args
)
if /i "%CUR_ARG%"=="--version" (
  set "NEXT_ARG=%~2"
  if not defined NEXT_ARG (
    echo [clew] ERROR: --version requires a release tag argument. 1>&2
    set "RC=2"
    goto finish_no_stage
  )
  set "RELEASE_TAG=%~2"
  shift
  shift
  goto parse_args
)
set /a "INIT_COUNT+=1"
set "INIT_ARG_%INIT_COUNT%=%~1"
shift
goto parse_args

:store_init_arg
set "INIT_ARG_%INIT_COUNT%=%~1"
exit /b 0

:show_help
echo Usage: install.cmd [--bundle PATH] [--sha256 HEX] [--url URL] [--version TAG] [--recover-only] [--yes] [init-options...]
exit /b 0

:args_done
if "%RECOVER_ONLY%"=="1" (
  set "RC=0"
  goto finish_no_stage
)

set "TMP_BASE=%TEMP%"
if not defined TMP_BASE set "TMP_BASE=%TMP%"
if not defined TMP_BASE set "TMP_BASE=%CLEW_HOME%\AppData\Local\Temp"
set "STAGE_DIR="
set "STAGE_TRY=0"
:mk_stage_retry
set /a STAGE_TRY+=1
set "CAND_STAGE=%TMP_BASE%\clew-install-%RANDOM%-%RANDOM%-%STAGE_TRY%"
mkdir "%CAND_STAGE%" >nul 2>nul
if not errorlevel 1 (
  set "STAGE_DIR=%CAND_STAGE%"
  goto mk_stage_done
)
if %STAGE_TRY% LSS 16 goto mk_stage_retry
echo [clew] ERROR: Failed to create temporary staging directory under "%TMP_BASE%". 1>&2
set "RC=1"
goto finish_no_stage
:mk_stage_done

if defined BUNDLE_PATH goto have_local_bundle

rem Download release bundle and .sha256 sidecar using Windows System32 curl.exe.
set "ASSET_ARCH=x86_64"
if /i "%PROCESSOR_ARCHITECTURE%"=="ARM64" set "ASSET_ARCH=aarch64"
set "ASSET_NAME=clew-windows-%ASSET_ARCH%.zip"
if defined RELEASE_TAG (
  set "DOWNLOAD_PREFIX=%RELEASE_BASE_URL%/download/%RELEASE_TAG%"
) else (
  set "DOWNLOAD_PREFIX=%RELEASE_BASE_URL%/latest/download"
)
set "BUNDLE_PATH=%STAGE_DIR%\%ASSET_NAME%"
echo [clew] Downloading %DOWNLOAD_PREFIX%/%ASSET_NAME% ...
"%SystemRoot%\System32\curl.exe" -fsSL -o "%BUNDLE_PATH%" "%DOWNLOAD_PREFIX%/%ASSET_NAME%"
if errorlevel 1 (
  echo [clew] ERROR: Failed to download release bundle from "%DOWNLOAD_PREFIX%/%ASSET_NAME%". 1>&2
  set "RC=1"
  goto cleanup_and_end
)
if not defined EXPECTED_SHA (
  "%SystemRoot%\System32\curl.exe" -fsSL -o "%BUNDLE_PATH%.sha256" "%DOWNLOAD_PREFIX%/%ASSET_NAME%.sha256"
  if errorlevel 1 (
    echo [clew] ERROR: Failed to download SHA-256 checksum from "%DOWNLOAD_PREFIX%/%ASSET_NAME%.sha256". 1>&2
    set "RC=1"
    goto cleanup_and_end
  )
)

:have_local_bundle
if not exist "%BUNDLE_PATH%" (
  echo [clew] ERROR: Bundle path does not exist: "%BUNDLE_PATH%". 1>&2
  set "RC=1"
  goto cleanup_and_end
)

if exist "%BUNDLE_PATH%\*" goto install_dir_bundle

rem Archive bundle (.zip or .tar.gz): verify SHA-256 BEFORE extracting or running any binary.
if not defined EXPECTED_SHA (
  if not exist "%BUNDLE_PATH%.sha256" (
    echo [clew] ERROR: Missing SHA-256 checksum file "%BUNDLE_PATH%.sha256" ^(or pass --sha256^). 1>&2
    set "RC=1"
    goto cleanup_and_end
  )
  for /f "usebackq tokens=1" %%A in ("%BUNDLE_PATH%.sha256") do (
    if not defined EXPECTED_SHA set "EXPECTED_SHA=%%A"
  )
)

set "V_FILE=%BUNDLE_PATH%"
set "V_SHA=%EXPECTED_SHA%"
call :verify_sha256_vars
if errorlevel 1 (
  echo [clew] ERROR: SHA-256 verification failed for bundle "%BUNDLE_PATH%". Aborting. 1>&2
  set "RC=1"
  goto cleanup_and_end
)

mkdir "%STAGE_DIR%\extracted" >nul 2>nul
"%SystemRoot%\System32\tar.exe" -xf "%BUNDLE_PATH%" -C "%STAGE_DIR%\extracted"
if errorlevel 1 (
  echo [clew] ERROR: Failed to extract bundle archive "%BUNDLE_PATH%". 1>&2
  set "RC=1"
  goto cleanup_and_end
)

set "STAGE_CLEW=%STAGE_DIR%\extracted\bin\clew.exe"
if not exist "%STAGE_CLEW%" (
  echo [clew] ERROR: Bundled clew.exe not found at "%STAGE_CLEW%". 1>&2
  set "RC=1"
  goto cleanup_and_end
)

if "%ASSUME_YES%"=="1" (
  "%STAGE_CLEW%" update --bundle "%STAGE_DIR%\extracted" --yes
) else (
  "%STAGE_CLEW%" update --bundle "%STAGE_DIR%\extracted"
)
set "RC=%ERRORLEVEL%"
if not "%RC%"=="0" goto cleanup_and_end
goto run_clew_init

:install_dir_bundle
if not exist "%BUNDLE_PATH%\manifest.json" (
  echo [clew] ERROR: Directory bundle is missing manifest.json: "%BUNDLE_PATH%". 1>&2
  set "RC=1"
  goto cleanup_and_end
)
if not defined EXPECTED_SHA if not exist "%BUNDLE_PATH%\SHA256SUMS" (
  echo [clew] ERROR: Directory bundle is missing SHA256SUMS: "%BUNDLE_PATH%". 1>&2
  set "RC=1"
  goto cleanup_and_end
)
if not exist "%BUNDLE_PATH%\bin\clew.exe" (
  echo [clew] ERROR: Directory bundle is missing bin\clew.exe: "%BUNDLE_PATH%". 1>&2
  set "RC=1"
  goto cleanup_and_end
)

set "EXP_MAN_SHA="
if defined EXPECTED_SHA (
  set "EXP_MAN_SHA=%EXPECTED_SHA%"
) else (
  for /f "usebackq tokens=1,2" %%A in ("%BUNDLE_PATH%\SHA256SUMS") do (
    if "%%B"=="manifest.json" set "EXP_MAN_SHA=%%A"
  )
)

set "V_FILE=%BUNDLE_PATH%\manifest.json"
set "V_SHA=%EXP_MAN_SHA%"
call :verify_sha256_vars
if errorlevel 1 (
  echo [clew] ERROR: SHA-256 verification failed for "%BUNDLE_PATH%\manifest.json". Aborting. 1>&2
  set "RC=1"
  goto cleanup_and_end
)

rem L-3: Read expected bin/clew.exe digest directly from the verified manifest.json (never unpinned SHA256SUMS).
call :extract_clew_sha_from_manifest
set "V_FILE=%BUNDLE_PATH%\bin\clew.exe"
set "V_SHA=%EXP_CLEW_SHA%"
call :verify_sha256_vars
if errorlevel 1 (
  echo [clew] ERROR: SHA-256 verification failed for "%BUNDLE_PATH%\bin\clew.exe". Aborting. 1>&2
  set "RC=1"
  goto cleanup_and_end
)

setlocal EnableDelayedExpansion
set "INIT_CMD="
for /l %%I in (1,1,%INIT_COUNT%) do (
  set "INIT_CMD=!INIT_CMD! "!INIT_ARG_%%I!""
)
if defined EXPECTED_SHA (
  if "!ASSUME_YES!"=="1" (
    "!BUNDLE_PATH!\bin\clew.exe" update --bundle "!BUNDLE_PATH!" --sha256 "!EXPECTED_SHA!" --with-init --yes --!INIT_CMD!
  ) else (
    "!BUNDLE_PATH!\bin\clew.exe" update --bundle "!BUNDLE_PATH!" --sha256 "!EXPECTED_SHA!" --with-init --!INIT_CMD!
  )
) else (
  if "!ASSUME_YES!"=="1" (
    "!BUNDLE_PATH!\bin\clew.exe" update --bundle "!BUNDLE_PATH!" --with-init --yes --!INIT_CMD!
  ) else (
    "!BUNDLE_PATH!\bin\clew.exe" update --bundle "!BUNDLE_PATH!" --with-init --!INIT_CMD!
  )
)
endlocal & set "RC=%ERRORLEVEL%"
goto cleanup_and_end

:run_clew_init
rmdir /s /q "%STAGE_DIR%" >nul 2>nul
set "STAGE_DIR="
setlocal EnableDelayedExpansion
set "INIT_CMD="
for /l %%I in (1,1,%INIT_COUNT%) do (
  set "INIT_CMD=!INIT_CMD! "!INIT_ARG_%%I!""
)
"!CLEW_BIN!\clew.exe" init!INIT_CMD!
endlocal & set "RC=%ERRORLEVEL%"
goto finish_no_stage

:cleanup_and_end
if defined STAGE_DIR if exist "%STAGE_DIR%" rmdir /s /q "%STAGE_DIR%" >nul 2>nul

:finish_no_stage
if "%HAD_ARGS%"=="0" if "%NO_PAUSE%"=="0" if not "%CLEW_NO_WINDOW%"=="1" pause
exit /b %RC%

:extract_clew_sha_from_manifest
set "EXP_CLEW_SHA="
setlocal EnableDelayedExpansion
set "FOUND_SHA="
set "MAN_LINE_TMP=!STAGE_DIR!\man_clew_line.txt"
"%SystemRoot%\System32\findstr.exe" /c:"bin/clew.exe" "!BUNDLE_PATH!\manifest.json" >"!MAN_LINE_TMP!" 2>nul
if exist "!MAN_LINE_TMP!" (
  for /f "usebackq tokens=1,2 delims=:," %%A in ("!MAN_LINE_TMP!") do (
    set "K_RAW=%%A"
    set "V_RAW=%%B"
    set "K_CLEAN=!K_RAW: =!"
    set "K_CLEAN=!K_CLEAN:	=!"
    set "K_CLEAN=!K_CLEAN:"=!"
    set "V_CLEAN=!V_RAW: =!"
    set "V_CLEAN=!V_CLEAN:	=!"
    set "V_CLEAN=!V_CLEAN:"=!"
    if "!K_CLEAN!"=="bin/clew.exe" if not defined FOUND_SHA set "FOUND_SHA=!V_CLEAN!"
  )
  del /f /q "!MAN_LINE_TMP!" >nul 2>nul
)
if not defined FOUND_SHA (
  set "CLEW_MAN_FILE=!BUNDLE_PATH!\manifest.json"
  set "MAN_PS_TMP=!STAGE_DIR!\man_clew_ps.txt"
  "%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "$m = Get-Content -Raw -LiteralPath $env:CLEW_MAN_FILE | ConvertFrom-Json; if ($m.files.'bin/clew.exe') { [Console]::Out.WriteLine($m.files.'bin/clew.exe') }" >"!MAN_PS_TMP!" 2>nul
  if exist "!MAN_PS_TMP!" (
    for /f "usebackq delims=" %%H in ("!MAN_PS_TMP!") do (
      if not defined FOUND_SHA set "FOUND_SHA=%%H"
    )
    del /f /q "!MAN_PS_TMP!" >nul 2>nul
  )
)
endlocal & set "EXP_CLEW_SHA=%FOUND_SHA%"
exit /b 0

:verify_sha256_vars
setlocal EnableDelayedExpansion
if not defined V_SHA (endlocal & exit /b 1)
if "!V_SHA:~63,1!"=="" (endlocal & exit /b 1)
if not "!V_SHA:~64,1!"=="" (endlocal & exit /b 1)

set "SHA_CHK=!STAGE_DIR!\expected_sha.txt"
(echo(!V_SHA!)>"!SHA_CHK!"
"%SystemRoot%\System32\findstr.exe" /r /i "^[0-9a-f][0-9a-f]*$" "!SHA_CHK!" >nul 2>nul
if errorlevel 1 (
  del /f /q "!SHA_CHK!" >nul 2>nul
  endlocal & exit /b 1
)
del /f /q "!SHA_CHK!" >nul 2>nul

set "ACTUAL_SHA="
set "CERT_OUT=!STAGE_DIR!\cert_sha256.txt"
"%SystemRoot%\System32\certutil.exe" -hashfile "!V_FILE!" SHA256 >"!CERT_OUT!" 2>nul
if errorlevel 1 (
  del /f /q "!CERT_OUT!" >nul 2>nul
  endlocal & exit /b 1
)
for /f "usebackq skip=1 delims=" %%H in ("!CERT_OUT!") do (
  if not defined ACTUAL_SHA set "ACTUAL_SHA=%%H"
)
del /f /q "!CERT_OUT!" >nul 2>nul
if not defined ACTUAL_SHA (endlocal & exit /b 1)
set "ACTUAL_SHA=!ACTUAL_SHA: =!"
if /i not "!ACTUAL_SHA!"=="!V_SHA!" (endlocal & exit /b 1)
endlocal & exit /b 0
