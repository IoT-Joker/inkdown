@echo off
setlocal
pushd "%~dp0" || exit /b 1
if not defined CARGO_HOME if exist "E:\DevTools\Rust\cargo\bin\cargo.exe" set "CARGO_HOME=E:\DevTools\Rust\cargo"
if not defined RUSTUP_HOME if exist "E:\DevTools\Rust\rustup\toolchains" set "RUSTUP_HOME=E:\DevTools\Rust\rustup"
if defined CARGO_HOME set "PATH=%CARGO_HOME%\bin;%PATH%"
set "CARGO_TARGET_DIR=%CD%\target"
if not exist "target\tmp" mkdir "target\tmp"
set "TEMP=%CD%\target\tmp"
set "TMP=%TEMP%"
cargo build --locked --release || goto failed
if not exist "dist" mkdir "dist"
copy /y /b "target\release\inkdown.exe" "dist\Inkdown-Rust.exe" >nul || goto failed
echo Built: %CD%\dist\Inkdown-Rust.exe
popd
exit /b 0
:failed
popd
exit /b 1
