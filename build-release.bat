@echo off
rem Builds the optimized single-file Museek.exe and prints its SHA-256 (needed if you host updates yourself).
cargo build --release
if errorlevel 1 goto :err
copy /Y target\release\museek.exe Museek.exe >nul
echo.
echo Built Museek.exe
certutil -hashfile Museek.exe SHA256
goto :eof
:err
echo.
echo Build failed - copy the error text and send it over.
exit /b 1
