@echo off
cd /d "%~dp0"
echo Joining the 3 parts into sm64hd.zip ...
copy /b sm64hd.zip.000+sm64hd.zip.001+sm64hd.zip.002 sm64hd.zip
echo Unzipping ...
tar -xf sm64hd.zip
echo.
echo Done. Start the game with: sm64hd\sm64ex-hd.exe
pause
